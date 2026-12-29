"""Read the ground from an XCSoar map file, and find how far it lets a glider reach a site."""

import io
import math
import struct
import zipfile
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from PIL import Image

from .airspace import Airspace, Barrier, Glide, Grid, Surface
from .glide import GlideSettings, arrival_altitude_m
from .messages import Message
from .sites import WGS84, LandingSite

# As in XCSoar's Terrain/Height.hpp: these values are not heights.
UNKNOWN = -32768
WATER_BELOW = -30000
# JPEG 2000 markers.
START, SIZE, TILE_LENGTHS, TILE_PART, END = 0xFF4F, 0xFF51, 0xFF55, 0xFF90, 0xFFD9
# Above any ground: a glide over unknown ground must not look possible.
TOO_HIGH = 32767
METRES_PER_DEGREE = 111_000
RAY_STEP_KM = 2.5
CLEARANCE_M = 50


class TerrainError(ValueError):
    """The map file has no terrain that can be used."""


@dataclass(frozen=True)
class Box:
    west: float
    south: float
    east: float
    north: float


@dataclass(frozen=True)
class Terrain:
    """Heights on a grid of longitudes and latitudes."""

    heights_m: np.ndarray
    # Centre of the north-west cell, and size of the cells, in degrees.
    west: float
    north: float
    step_lon: float
    step_lat: float

    def highest_m(self, lons: np.ndarray, lats: np.ndarray) -> np.ndarray:
        """The highest of the four cells around each point, TOO_HIGH where the file does not say.

        Between cells the ground may be as high as any of them: the average would hide a ridge.
        """
        return self.around_m(lons, lats).high_m

    def around_m(self, lons: np.ndarray, lats: np.ndarray) -> Surface:
        """The lowest and highest of the four cells around each point."""
        rows, columns = self.heights_m.shape
        x, y = (lons - self.west) / self.step_lon, (self.north - lats) / self.step_lat
        left, top = np.floor(x).astype(int), np.floor(y).astype(int)
        inside = (left >= 0) & (top >= 0) & (left + 1 < columns) & (top + 1 < rows)
        left, top = np.where(inside, left, 0), np.where(inside, top, 0)
        around = [self.heights_m[top + down, left + right] for down in (0, 1) for right in (0, 1)]
        low, high = np.minimum.reduce(around), np.maximum.reduce(around)
        return Surface(np.where(inside, low, TOO_HIGH), np.where(inside, high, TOO_HIGH))

    @property
    def grid(self) -> Grid:
        rows, columns = self.heights_m.shape
        return Grid(self.west, self.north, self.step_lon, self.step_lat, rows, columns)


@dataclass(frozen=True)
class Reach:
    """How far the ground and airspace let a glider start from, in kilometres, at regular bearings from north."""

    limits_km: dict[float, Sequence[float]]
    # False when the terrain file leaves out some of the ground that was needed.
    known: bool
    # Blocked zones that a glide meets inside the smallest circle.
    zones: Sequence[str] = ()

    def limit_km(self, glide_ratio: float, bearing: float) -> float:
        """The shorter limit of the two bearings around this one."""
        limits = self.limits_km[glide_ratio]
        position = bearing % 360 * len(limits) / 360
        return min(limits[math.floor(position) % len(limits)], limits[math.ceil(position) % len(limits)])


def find_reach(
    site: LandingSite,
    terrain: Terrain,
    settings: GlideSettings,
    clearance_m: float,
    bearings: int,
    barrier: Barrier | None = None,
) -> Reach | None:
    """Follow the glide outwards in each direction, until the ground comes too close or a blocked zone begins.

    None without an elevation.

    The glide to a site is the same line for all of its circles, so once it is blocked, it is for every circle beyond.
    """
    arrival_m = arrival_altitude_m(site, settings)
    if arrival_m is None or site.elevation_m is None:
        return None
    largest_km = max(settings.radii_km)
    # No cell can hide between two points.
    cell_m = METRES_PER_DEGREE * min(terrain.step_lat, terrain.step_lon * math.cos(math.radians(site.lat)))
    distances_km = np.linspace(0, largest_km, math.ceil(largest_km * 1000 / cell_m) + 1)
    lons, lats = _rays(site, distances_km, bearings)
    ground = terrain.around_m(lons, lats)
    altitudes_m = {ratio: arrival_m + 1000 * distances_km / ratio for ratio in settings.glide_ratios}
    zones: list[str] = []
    in_zone: dict[float, np.ndarray] = {}
    if barrier:
        near = int(np.searchsorted(distances_km, min(settings.radii_km))) + 1
        # Printed altitudes are rounded up, and the last part of the flight goes down to the field.
        rounding_m = settings.unit.step / settings.unit.convert(1)
        glides = {
            ratio: Glide(np.where(distances_km > 0, altitude_m, site.elevation_m), altitude_m + rounding_m)
            for ratio, altitude_m in altitudes_m.items()
        }
        in_zone, zones = barrier.meet(lons, lats, glides, ground, near)
    limits: dict[float, Sequence[float]] = {}
    for ratio, altitude_m in altitudes_m.items():
        blocked = ground.high_m + clearance_m > altitude_m
        if barrier:
            blocked |= in_zone[ratio]
        first = np.where(blocked.any(axis=1), blocked.argmax(axis=1), len(distances_km))
        # Up to the last point that is clear. Below zero when even the site is not.
        limits[ratio] = np.where(first > 0, distances_km[first - 1], -1.0).tolist()
    return Reach(limits, known=bool((ground.high_m < TOO_HIGH).all()), zones=zones)


def _rays(site: LandingSite, distances_km: np.ndarray, bearings: int) -> tuple[np.ndarray, np.ndarray]:
    """Longitudes and latitudes at each distance along each bearing."""
    # Exact every few kilometres, and straight in between: less than a metre off, and much faster.
    exact_km = np.linspace(0, distances_km[-1], math.ceil(distances_km[-1] / RAY_STEP_KM) + 1)
    azimuths, away_m = np.meshgrid(np.arange(bearings) * 360 / bearings, exact_km * 1000, indexing="ij")
    lons, lats, _ = WGS84.fwd(np.full_like(away_m, site.lon), np.full_like(away_m, site.lat), azimuths, away_m)
    position = distances_km / exact_km[1]
    before = np.minimum(position.astype(int), len(exact_km) - 2)
    share = position - before
    lons, lats = (values[:, before] * (1 - share) + values[:, before + 1] * share for values in (lons, lats))
    return lons, lats


def read_terrain(path: str | Path, box: Box | None = None) -> Terrain:
    """Read the terrain of an XCSoar map file (.xcm), or only the part of it around a box."""
    name = Path(path).name
    try:
        with zipfile.ZipFile(path) as archive:
            picture, world = archive.read("terrain.jp2"), archive.read("terrain.j2w").decode("ascii")
        step_lon, turn, other_turn, step_lat, west, north = (float(line) for line in world.split())
        if turn or other_turn or step_lon <= 0 or step_lat >= 0:
            raise ValueError  # noqa: TRY301  the same answer as for the other surprises
        whole = Terrain(np.empty((0, 0)), west, north, step_lon, -step_lat)
        return _decode(picture, whole, box)
    except (KeyError, ValueError, OSError, struct.error, zipfile.BadZipFile) as error:
        raise TerrainError(Message("{file}: no terrain found, choose an XCSoar map file (.xcm)", file=name)) from error


def check_terrain(path: str | Path) -> None:
    """Refuse a file without terrain, and decode next to nothing."""
    read_terrain(path, Box(0, 0, 0, 0))


def _decode(picture: bytes, place: Terrain, box: Box | None) -> Terrain:
    """Decode the tiles of the picture that a box needs. All of France would take a minute and much memory."""
    data = picture[picture.index(struct.pack(">HH", START, SIZE)) :]
    # From the SIZ marker of ISO 15444-1, after its length and capabilities.
    width, height, left, top, tile_w, tile_h, tiles_left, tiles_top = struct.unpack(">8I", data[8:40])
    channels, depth = struct.unpack(">HB", data[40:43])
    signed_16_bits = 0x8F
    if (left, top, tiles_left, tiles_top, channels, depth) != (0, 0, 0, 0, 1, signed_16_bits):
        raise ValueError
    columns, rows = math.ceil(width / tile_w), math.ceil(height / tile_h)
    first_column, last_column, first_row, last_row = 0, columns - 1, 0, rows - 1
    if box:
        first_column = max(first_column, math.floor((box.west - place.west) / place.step_lon / tile_w))
        last_column = min(last_column, math.floor(((box.east - place.west) / place.step_lon + 1) / tile_w))
        first_row = max(first_row, math.floor((place.north - box.north) / place.step_lat / tile_h))
        last_row = min(last_row, math.floor(((place.north - box.south) / place.step_lat + 1) / tile_h))
    west = place.west + first_column * tile_w * place.step_lon
    north = place.north - first_row * tile_h * place.step_lat
    if first_column > last_column or first_row > last_row:
        return Terrain(np.full((2, 2), TOO_HIGH), west, north, place.step_lon, place.step_lat)
    corner = first_column * tile_w, first_row * tile_h
    size = struct.pack(
        ">8I",
        min(width, (last_column + 1) * tile_w),
        min(height, (last_row + 1) * tile_h),
        *corner,
        tile_w,
        tile_h,
        *corner,
    )
    kept = {
        row * columns + column: (row - first_row) * (last_column - first_column + 1) + column - first_column
        for row in range(first_row, last_row + 1)
        for column in range(first_column, last_column + 1)
    }
    with Image.open(io.BytesIO(_keep_tiles(data[:8] + size + data[40:], kept))) as image:
        # Pillow gives signed heights as unsigned ones, moved up by half of the range.
        heights = np.asarray(image).astype(np.int32) - 2**15
    heights = np.where(heights == UNKNOWN, TOO_HIGH, np.where(heights < WATER_BELOW, 0, heights))
    return Terrain(heights, west, north, place.step_lon, place.step_lat)


def _keep_tiles(data: bytes, kept: dict[int, int]) -> bytes:
    """A JPEG 2000 stream with some of its tiles only, under their new numbers. Tiles do not depend on each other."""
    parts = [data[:2]]
    position = 2
    while (marker := struct.unpack_from(">H", data, position)[0]) != TILE_PART:
        length = 2 + struct.unpack_from(">H", data, position + 2)[0]
        # The list of tile lengths is optional, and would now be wrong.
        if marker != TILE_LENGTHS:
            parts.append(data[position : position + length])
        position += length
    while position + 12 <= len(data) and struct.unpack_from(">H", data, position)[0] == TILE_PART:
        tile, length = struct.unpack_from(">HI", data, position + 4)
        # Zero means up to the end marker.
        end = position + length if length else len(data) - 2
        if tile in kept:
            parts += [data[position : position + 4], struct.pack(">H", kept[tile]), data[position + 6 : end]]
        position = end
    return b"".join([*parts, struct.pack(">H", END)])


@dataclass(frozen=True)
class Ground:
    """The terrain file to take into account, and how far a glide must stay above the ground."""

    path: Path
    clearance_m: float
    # Some of its limits are heights above the ground, so airspace needs the terrain.
    airspace: Airspace | None = None

    @property
    def name(self) -> str:
        return self.path.name

    def limits(self, sites: Sequence[LandingSite], settings: GlideSettings, bearings: int) -> dict[LandingSite, Reach]:
        """What the ground allows for each site with a known elevation."""
        if not 0 <= self.clearance_m <= settings.margin_m:
            raise ValueError(Message("the clearance above the ground must be between zero and the margin"))
        if not sites:
            return {}
        north_south = max(settings.radii_km) * 1000 / METRES_PER_DEGREE
        south, north = min(site.lat for site in sites), max(site.lat for site in sites)
        east_west = north_south / math.cos(math.radians(max(abs(south), abs(north)) + north_south))
        box = Box(
            min(site.lon for site in sites) - east_west,
            south - north_south,
            max(site.lon for site in sites) + east_west,
            north + north_south,
        )
        terrain = read_terrain(self.path, box)
        barrier = self.airspace.on(terrain.grid) if self.airspace else None
        reaches = {site: find_reach(site, terrain, settings, self.clearance_m, bearings, barrier) for site in sites}
        return {site: reach for site, reach in reaches.items() if reach}
