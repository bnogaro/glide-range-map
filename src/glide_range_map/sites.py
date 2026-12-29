"""Read landing sites from SeeYou CUP and CUPX files."""

import csv
import re
import zipfile
from collections.abc import Sequence
from dataclasses import dataclass, field, replace
from enum import IntEnum
from pathlib import Path

from pyproj import Geod

from .messages import Message

WGS84 = Geod(ellps="WGS84")
METRES_PER_FOOT = 0.3048
MINUTES_PER_DEGREE = 60
# Two files that differ by this much about the same field deserve a warning.
ELEVATION_WARNING_M = 20

# Column order used when a file has no header line.
_COLUMNS_2018 = ["name", "code", "country", "lat", "lon", "elev", "style", "rwdir", "rwlen", "freq", "desc"]
_COLUMNS_2022 = [*_COLUMNS_2018[:9], "rwwidth", *_COLUMNS_2018[9:], "userdata", "pics"]
_REQUIRED_COLUMNS = {"name", "lat", "lon", "elev", "style"}

_ANGLE = re.compile(r"(\d{1,3})(\d{2}\.\d+)([NSEW])")
_ELEVATION = re.compile(r"(-?\d+(?:\.\d+)?)\s*(m|ft)?", re.IGNORECASE)


class SiteFileError(ValueError):
    """The file as a whole cannot be read as a site file."""


class SiteKind(IntEnum):
    """Landable CUP waypoint styles."""

    GRASS_AIRFIELD = 2
    OUTLANDING = 3
    GLIDING_AIRFIELD = 4
    PAVED_AIRFIELD = 5


@dataclass(frozen=True)
class LandingSite:
    name: str
    code: str
    lat: float
    lon: float
    # None means unknown: such a site must not get circles.
    elevation_m: float | None
    kind: SiteKind
    description: str = ""
    source: str = ""
    # Height to arrive with above this site, when it is not the one used for all the others.
    margin_m: float | None = None


@dataclass(frozen=True)
class SkippedLine:
    line_number: int
    text: str
    reason: str


@dataclass
class SiteFile:
    sites: list[LandingSite] = field(default_factory=list)
    skipped: list[SkippedLine] = field(default_factory=list)
    # Valid points that are not places to land, such as castles or passes.
    not_landable: int = 0


@dataclass(frozen=True)
class Duplicate:
    """The same place described by two files."""

    first: LandingSite
    second: LandingSite
    distance_m: float

    @property
    def elevation_difference_m(self) -> float | None:
        if self.first.elevation_m is None or self.second.elevation_m is None:
            return None
        return abs(self.first.elevation_m - self.second.elevation_m)

    def merged(self) -> LandingSite:
        """Keep the first site, with the higher (safer) known elevation."""
        known = [e for e in (self.first.elevation_m, self.second.elevation_m) if e is not None]
        return replace(self.first, elevation_m=max(known, default=None))


def read_sites(path: str | Path) -> SiteFile:
    """Read the landing sites of a .cup or .cupx file."""
    path = Path(path)
    data = _points_from_cupx(path) if path.suffix.lower() == ".cupx" else path.read_bytes()
    return parse_cup(_decode(data), source=path.name)


def parse_cup(text: str, source: str = "") -> SiteFile:
    result = SiteFile()
    columns: list[str] | None = None

    # One record per line, as the format states. Reading line by line keeps a
    # stray quote from silently swallowing the sites that follow it.
    for number, line in enumerate(text.splitlines(), start=1):
        if not line.strip():
            continue
        if line.strip().lower().startswith("-----related tasks"):
            break
        row = [value.strip() for value in next(csv.reader([line]))]

        if columns is None:
            header = [value.lower() for value in row]
            if "lat" in header and "lon" in header:
                missing = _REQUIRED_COLUMNS - set(header)
                if missing:
                    msg = Message("{file}: missing columns {columns}", file=source, columns=", ".join(sorted(missing)))
                    raise SiteFileError(msg)
                columns = header
                continue
            columns = _COLUMNS_2018 if len(row) <= len(_COLUMNS_2018) else _COLUMNS_2022

        try:
            site = _parse_row(dict(zip(columns, row, strict=False)), source)
        except ValueError as error:
            result.skipped.append(SkippedLine(number, line, str(error)))
            continue
        if site is None:
            result.not_landable += 1
        else:
            result.sites.append(site)
    return result


def find_duplicates(
    first: Sequence[LandingSite],
    second: Sequence[LandingSite],
    max_distance_m: float = 1000,
) -> list[Duplicate]:
    """Pair each site with its closest match in the other file.

    Each site is used at most once, and the closest pairs are made first.
    """
    candidates = []
    for i, a in enumerate(first):
        for j, b in enumerate(second):
            # A degree of latitude is over 100 km: skip the slow calculation.
            if abs(a.lat - b.lat) * 100_000 > max_distance_m:
                continue
            distance = WGS84.inv(a.lon, a.lat, b.lon, b.lat)[2]
            if distance <= max_distance_m:
                candidates.append((distance, i, j))

    used_first: set[int] = set()
    used_second: set[int] = set()
    pairs = []
    for distance, i, j in sorted(candidates):
        if i not in used_first and j not in used_second:
            used_first.add(i)
            used_second.add(j)
            pairs.append(Duplicate(first[i], second[j], distance))
    return pairs


def add_sites(known: Sequence[LandingSite], new: Sequence[LandingSite]) -> tuple[list[LandingSite], list[Message]]:
    """Add the sites of another file, merging those already known. Also returns a warning per differing elevation."""
    duplicates = find_duplicates(known, new)
    warnings = [
        Message(
            "{site}: elevations differ by {difference:.0f} m, using the higher one",
            site=duplicate.first.name,
            difference=difference,
        )
        for duplicate in duplicates
        if (difference := duplicate.elevation_difference_m) is not None and difference >= ELEVATION_WARNING_M
    ]
    merged = {d.first: d.merged() for d in duplicates}
    already_known = {d.second for d in duplicates}
    sites = [merged.get(s, s) for s in known]
    return sites + [s for s in new if s not in already_known], warnings


def _points_from_cupx(path: Path) -> bytes:
    # A CUPX file is two ZIP archives in a row, pictures then points. A ZIP is
    # read from its end, so opening the file gives the points archive.
    try:
        with zipfile.ZipFile(path) as archive:
            for name in archive.namelist():
                if name.lower() == "points.cup":
                    return archive.read(name)
    except zipfile.BadZipFile as error:
        msg = Message("{file}: not a valid CUPX file", file=path.name)
        raise SiteFileError(msg) from error
    msg = Message("{file}: no POINTS.CUP inside", file=path.name)
    raise SiteFileError(msg)


def _decode(data: bytes) -> str:
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        return data.decode("cp1252", errors="replace")


def _parse_row(row: dict[str, str], source: str) -> LandingSite | None:
    lat = _parse_angle(row.get("lat", ""), "NS", 90, "latitude")
    lon = _parse_angle(row.get("lon", ""), "EW", 180, "longitude")
    try:
        kind = SiteKind(int(row.get("style", "")))
    except ValueError:
        return None
    if not row["name"]:
        msg = "no name"
        raise ValueError(msg)
    return LandingSite(
        name=row["name"],
        code=row.get("code", ""),
        lat=lat,
        lon=lon,
        elevation_m=_parse_elevation(row.get("elev", "")),
        kind=kind,
        description=row.get("desc", ""),
        source=source,
    )


def _parse_angle(text: str, letters: str, limit: int, label: str) -> float:
    match = _ANGLE.fullmatch(text.upper())
    if match and match[3] in letters:
        minutes = float(match[2])
        value = int(match[1]) + minutes / MINUTES_PER_DEGREE
        if minutes < MINUTES_PER_DEGREE and value <= limit:
            return -value if match[3] in "SW" else value
    msg = f"invalid {label} {text!r}"
    raise ValueError(msg)


def _parse_elevation(text: str) -> float | None:
    match = _ELEVATION.fullmatch(text)
    if not match:
        return None
    value = float(match[1])
    # Files write 0 when the elevation was never filled in, including for
    # fields far inland. Trusting it would print altitudes that are too low.
    if value == 0:
        return None
    return value * METRES_PER_FOOT if (match[2] or "").lower() == "ft" else value
