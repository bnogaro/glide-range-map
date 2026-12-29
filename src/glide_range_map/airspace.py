"""Read airspace in the OpenAir format, and find where a glide enters a part of it that is not allowed."""

import math
import re
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from enum import Enum
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from .messages import Message
from .sites import METRES_PER_FOOT, WGS84

METRES_PER_NAUTICAL_MILE = 1852
ARC_STEP_DEGREES = 2
# An outline is at least a triangle.
FEWEST_POINTS = 3

CONTROLLED = ("A", "B", "C", "D")
CLASSES = (*CONTROLLED, "E", "F", "G")
# What decides for these is their type: a restricted area stays one, whatever class it is given.
TYPES = {"RMZ": "RMZ", "TMZ": "TMZ", "ASRA": "ASRA", "GSEC": "GSEC", "Q": "Q", "R": "R", "P": "P"}
OTHER = "OTHER"
GROUPS = (*CLASSES, *TYPES, OTHER)
# Types that say nothing more than their class.
PLAIN_TYPES = {"", "CTR", "TMA", "CTA", "AWY"}
# Older files have no type, and write it in place of the class.
OLD_CLASSES = {"CTR": "D", "W": "GSEC", **TYPES}
# No clearance and no transponder needed.
ALLOWED = ("E", "G", "RMZ")

STANDARD_QNH = 1013.25
LOWEST_QNH, HIGHEST_QNH = 940, 1060

COORDINATE = re.compile(r"(\d+(?:[:.]\d+)*)\s*([NS])[\s,]*(\d+(?:[:.]\d+)*)\s*([EW])", re.IGNORECASE)
HEIGHT = re.compile(r"(\d+(?:\.\d+)?)\s*(FT|M|F)?\s*(AMSL|MSL|AGL|ASFC|SFC|GND)?", re.IGNORECASE)
LEVEL = re.compile(r"FL\s*(\d+)", re.IGNORECASE)


class AirspaceError(ValueError):
    """The airspace file cannot be used."""


class Base(Enum):
    SEA = "sea"
    GROUND = "ground"
    PRESSURE = "pressure"


@dataclass(frozen=True)
class Limit:
    """The bottom or top of a zone."""

    metres: float
    base: Base = Base.SEA

    def altitude_m(self, ground_m: np.ndarray, qnh_hpa: float) -> np.ndarray | float:
        """As read on an altimeter set to the QNH."""
        if self.base is Base.GROUND:
            return ground_m + self.metres
        if self.base is Base.PRESSURE:
            # Standard atmosphere: flight levels come down when the pressure is low.
            return self.metres + 44_330.8 * ((qnh_hpa / STANDARD_QNH) ** 0.190263 - 1)
        return self.metres


GROUND = Limit(-math.inf)
UNLIMITED = Limit(math.inf)


@dataclass(frozen=True)
class Zone:
    name: str
    group: str
    floor: Limit
    ceiling: Limit
    # Longitudes and latitudes.
    outline: Sequence[tuple[float, float]]


@dataclass
class _Draft:
    """A zone while its lines are read."""

    kind: str
    line_number: int
    type: str = ""
    name: str = ""
    floor: Limit | None = None
    ceiling: Limit | None = None
    centre: tuple[float, float] | None = None
    clockwise: bool = True
    outline: list[tuple[float, float]] = field(default_factory=list)

    def read(self, command: str, value: str) -> None:
        if command == "AY":
            self.type = value.upper()
        elif command == "AN":
            self.name = value
        elif command == "AL":
            self.floor = _limit(value)
        elif command == "AH":
            self.ceiling = _limit(value)
        elif command == "V":
            self._set_variable(value)
        elif command == "DP":
            self.outline += _coordinates(value, 1)
        elif command in {"DC", "DA", "DB"}:
            self._add_arc(command, value)
        # Anything else is a frequency, a colour or the like.

    def _set_variable(self, value: str) -> None:
        name, _, setting = value.partition("=")
        if name.strip().upper() == "X":
            (self.centre,) = _coordinates(setting, 1)
        elif name.strip().upper() == "D":
            self.clockwise = setting.strip() != "-"

    def _add_arc(self, command: str, value: str) -> None:
        if self.centre is None:
            raise ValueError
        if command == "DB":
            start, end = _coordinates(value, 2)
            (first, _, near), (last, _, far) = (WGS84.inv(*self.centre, *point) for point in (start, end))
        else:
            numbers = [float(number) for number in value.split(",")]
            near = far = numbers[0] * METRES_PER_NAUTICAL_MILE
            first, last = numbers[1:] if command == "DA" else (0, 360)
        turn = (last - first) % 360 if self.clockwise else -((first - last) % 360)
        turn = 360 if command == "DC" else turn
        count = max(1, math.ceil(abs(turn) / ARC_STEP_DEGREES))
        for step in range(count + 1):
            share = step / count
            lon, lat, _ = WGS84.fwd(*self.centre, first + turn * share, near + (far - near) * share)
            self.outline.append((lon, lat))

    def finish(self) -> Zone:
        if self.floor is None or self.ceiling is None or len(self.outline) < FEWEST_POINTS:
            raise ValueError
        return Zone(self.name or "?", _group(self.kind, self.type), self.floor, self.ceiling, self.outline)


def _group(kind: str, kind_type: str) -> str:
    if kind_type in TYPES:
        return TYPES[kind_type]
    if kind in OLD_CLASSES:
        return OLD_CLASSES[kind]
    # An unknown type may forbid what its class allows.
    return kind if kind in CLASSES and kind_type in PLAIN_TYPES else OTHER


def _limit(text: str) -> Limit:
    text = text.strip()
    if text.upper() in {"GND", "SFC", "0"}:
        return GROUND
    if text.upper().startswith("UNL"):
        return UNLIMITED
    if level := LEVEL.fullmatch(text):
        return Limit(int(level[1]) * 100 * METRES_PER_FOOT, Base.PRESSURE)
    if not (height := HEIGHT.fullmatch(text)):
        raise ValueError
    metres = float(height[1]) * (1 if (height[2] or "").upper() == "M" else METRES_PER_FOOT)
    above_ground = (height[3] or "").upper() in {"AGL", "ASFC", "SFC", "GND"}
    return Limit(metres, Base.GROUND if above_ground else Base.SEA)


def _coordinates(text: str, count: int) -> list[tuple[float, float]]:
    found = COORDINATE.findall(text)
    if len(found) != count:
        raise ValueError
    return [
        (_degrees(lon) * (-1 if east.upper() == "W" else 1), _degrees(lat) * (-1 if north.upper() == "S" else 1))
        for lat, north, lon, east in found
    ]


def _degrees(text: str) -> float:
    return sum(float(part) / 60**power for power, part in enumerate(text.split(":")))


def read_airspace(path: str | Path) -> list[Zone]:
    """Read every zone. One that cannot be read is an error: a map without it would look just as right."""
    name = Path(path).name
    data = Path(path).read_bytes()
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = data.decode("cp1252", errors="replace")
    zones: list[Zone] = []
    draft: _Draft | None = None
    number = 0
    try:
        for number, line in enumerate(text.splitlines(), start=1):
            command, _, value = line.strip().replace("\t", " ").partition(" ")
            command = command.upper()
            if command == "AC":
                if draft:
                    zones.append(draft.finish())
                draft = _Draft(value.strip().upper(), number)
            elif draft and command and not command.startswith("*"):
                # A name may hold a star. Anywhere else, it starts a comment.
                draft.read(command, (value if command == "AN" else value.partition("*")[0]).strip())
        if draft:
            zones.append(draft.finish())
    except ValueError as error:
        raise AirspaceError(
            Message("{file}: the zone before line {number} cannot be read", file=name, number=number)
        ) from error
    if not zones:
        raise AirspaceError(Message("{file}: no airspace found, choose a file in the OpenAir format", file=name))
    return zones


@dataclass(frozen=True)
class Grid:
    """Cells of a terrain file, which zones are drawn on too."""

    west: float
    north: float
    step_lon: float
    step_lat: float
    rows: int
    columns: int

    def cells(self, lons: np.ndarray, lats: np.ndarray) -> np.ndarray:
        """The number of the cell at each point. Outside, the nearest one: no terrain is known there anyway."""
        columns = np.clip(np.rint((lons - self.west) / self.step_lon).astype(int), 0, self.columns - 1)
        rows = np.clip(np.rint((self.north - lats) / self.step_lat).astype(int), 0, self.rows - 1)
        return rows * self.columns + columns

    def _points(self, outline: Sequence[tuple[float, float]]) -> list[tuple[float, float]]:
        return [((lon - self.west) / self.step_lon, (self.north - lat) / self.step_lat) for lon, lat in outline]

    def is_near(self, outline: Sequence[tuple[float, float]]) -> bool:
        xs, ys = zip(*self._points(outline), strict=True)
        return max(xs) >= -1 and max(ys) >= -1 and min(xs) <= self.columns and min(ys) <= self.rows

    def draw(self, outline: Sequence[tuple[float, float]], *, widened: bool) -> np.ndarray:
        """The cells inside an outline, widened by about one cell or not."""
        points = self._points(outline)
        picture = Image.new("L", (self.columns, self.rows))
        pen = ImageDraw.Draw(picture)
        pen.polygon(points, fill=1)
        if widened:
            pen.line([*points, points[0]], fill=1, width=3)
        return np.asarray(picture).astype(bool).ravel()

    def around(self, cells: np.ndarray) -> list[np.ndarray]:
        """Each cell and its eight neighbours."""
        moves = [down * self.columns + right for down in (-1, 0, 1) for right in (-1, 0, 1)]
        return [np.clip(cells + move, 0, self.rows * self.columns - 1) for move in moves]


@dataclass(frozen=True)
class Glide:
    """The lowest and highest altitude of a glider at each distance from its site, on its way there."""

    low_m: np.ndarray
    high_m: np.ndarray


@dataclass(frozen=True)
class Surface:
    """Lowest and highest ground around each point."""

    low_m: np.ndarray
    high_m: np.ndarray


@dataclass(frozen=True)
class Barrier:
    grid: Grid
    # With the cells of each zone, widened to be on the safe side.
    blocking: Sequence[tuple[Zone, np.ndarray]]
    # Glider sectors that the pilot may use: they replace the controlled airspace around them. Not widened.
    opening: Sequence[tuple[Zone, np.ndarray]]
    qnh_hpa: float

    def meet(
        self, lons: np.ndarray, lats: np.ndarray, glides: Mapping[float, Glide], ground: Surface, near: int
    ) -> tuple[dict[float, np.ndarray], list[str]]:
        """Where each glide is in a blocked zone, and the names of those that block it near the site.

        Points go by bearing, then by distance from the site. The first few of these are near.
        """
        at = self.grid.cells(lons, lats)
        inside = {ratio: np.zeros(at.shape, dtype=bool) for ratio in glides}
        names: list[str] = []
        for zone, cells in self.blocking:
            there = cells[at]
            if not there.any():
                continue
            # Unsure of the ground between cells, so take whichever makes the zone larger.
            floor = zone.floor.altitude_m(ground.low_m, self.qnh_hpa)
            ceiling = zone.ceiling.altitude_m(ground.high_m, self.qnh_hpa)
            for ratio, glide in glides.items():
                hit = there & (glide.high_m >= floor) & (glide.low_m <= ceiling)
                if self.opening and zone.group in CONTROLLED and hit.any():
                    hit &= self._closed(zone, at, glide, ground)
                inside[ratio] |= hit
                if hit[:, :near].any() and zone.name not in names:
                    names.append(zone.name)
        return inside, names

    def _closed(self, zone: Zone, at: np.ndarray, glide: Glide, ground: Surface) -> np.ndarray:
        """Where the zone goes on outside the sectors that are open at the altitude of the glide, or right beside.

        Widening the zone first and then taking the sectors out would close a sector that reaches its edge.
        """
        drawn = self.grid.draw(zone.outline, widened=False)
        sectors = []
        for sector, cells in self.opening:
            floor = sector.floor.altitude_m(ground.high_m, self.qnh_hpa)
            ceiling = sector.ceiling.altitude_m(ground.low_m, self.qnh_hpa)
            sectors.append((cells, (glide.low_m >= floor) & (glide.high_m <= ceiling)))
        closed = np.zeros(at.shape, dtype=bool)
        for beside in self.grid.around(at):
            is_open = np.zeros(at.shape, dtype=bool)
            for cells, fits in sectors:
                is_open |= cells[beside] & fits
            closed |= drawn[beside] & ~is_open
        return closed


@dataclass(frozen=True)
class Airspace:
    """The airspace file to take into account, and what is allowed in it."""

    path: Path
    allowed: frozenset[str] = frozenset(ALLOWED)
    # Names of zones allowed one by one.
    allowed_zones: frozenset[str] = frozenset()
    qnh_hpa: float = 1013

    @property
    def name(self) -> str:
        return self.path.name

    def on(self, grid: Grid) -> Barrier:
        """What can block a glide in the part of the world that a grid covers."""
        if not LOWEST_QNH <= self.qnh_hpa <= HIGHEST_QNH:
            msg = Message(
                "the pressure must be between {lowest} and {highest} hPa", lowest=LOWEST_QNH, highest=HIGHEST_QNH
            )
            raise ValueError(msg)
        blocking, opening = [], []
        for zone in read_airspace(self.path):
            allowed = zone.group in self.allowed or zone.name in self.allowed_zones
            if (allowed and zone.group != "GSEC") or not grid.is_near(zone.outline):
                continue
            cells = grid.draw(zone.outline, widened=not allowed)
            (opening if allowed else blocking).append((zone, cells))
        return Barrier(grid, blocking, opening, self.qnh_hpa)
