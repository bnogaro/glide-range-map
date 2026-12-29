"""Work out where a chart lies from points whose coordinates are known, such as its airfields."""

import cmath
import math
import re
from collections.abc import Sequence
from dataclasses import dataclass
from io import BytesIO
from pathlib import Path

import pikepdf
from pyproj import Proj

from .charts import METRES_PER_POINT, ChartError, ChartSheet
from .messages import Message

MM_PER_POINT = 25.4 / 72
# With fewer points, one wrong click could not be told from the others.
MIN_POINTS = 4
TOLERANCE_MM = 1
# How precisely a printed symbol can be clicked, at best.
CLICK_MM = 0.2
LAMBERT_93 = "EPSG:2154"
WEB_MERCATOR = "EPSG:3857"
# Lambert-93 fits French aeronautical charts within 10 m, so another projection must be clearly better.
CLEARLY_BETTER = 2


@dataclass(frozen=True)
class ControlPoint:
    """A place with known coordinates, and where it was found on the page: points from the top left corner."""

    name: str
    lon: float
    lat: float
    x: float
    y: float


@dataclass(frozen=True)
class Placement:
    crs: str
    # Turns and stretches the page into projected metres, and the projected position of its top left corner.
    stretch: complex
    corner: complex
    # How far each point is from where the others put it. None when there are too few others to tell.
    errors_mm: list[float | None]
    # Largest error to expect at a corner of the page.
    corner_error_mm: float

    @property
    def scale(self) -> float:
        return abs(self.stretch) / METRES_PER_POINT

    def printed_scale(self, points: Sequence[ControlPoint]) -> float:
        """The scale as printed on the chart, without the stretch of the projection."""
        lon, lat = (sum(values) / len(points) for values in ((p.lon for p in points), (p.lat for p in points)))
        return self.scale / Proj(self.crs).get_factors(lon, lat).meridional_scale

    def sheet(self, title: str, width_pt: float, height_pt: float) -> ChartSheet:
        return ChartSheet(
            title=title,
            valid_from=None,
            credit="",
            page=0,
            width_pt=width_pt,
            height_pt=height_pt,
            scale=self.scale,
            crs=self.crs,
            east=self.corner.real,
            north=self.corner.imag,
            turn=cmath.phase(self.stretch),
        )

    def problem(self) -> Message | None:
        """Why this placement cannot be trusted yet, or None when it can."""
        if len(self.errors_mm) < MIN_POINTS:
            return Message("points still needed: {count}", count=MIN_POINTS - len(self.errors_mm))
        if any(error is None or error > TOLERANCE_MM for error in self.errors_mm):
            return Message(
                "a point is more than {limit} mm from where the others put it: check them, or add more",
                limit=TOLERANCE_MM,
            )
        if self.corner_error_mm > TOLERANCE_MM:
            return Message("the points are too close together: add one near another corner of the chart")
        return None


def place(points: Sequence[ControlPoint], width_pt: float, height_pt: float) -> Placement | None:
    """The placement that fits the points best, or None when they are too few to tell anything."""
    if len({(p.x, p.y) for p in points}) < 2 or len({(p.lon, p.lat) for p in points}) < 2:  # noqa: PLR2004  a line
        return None
    lat = sum(p.lat for p in points) / len(points)
    lon = sum(p.lon for p in points) / len(points)
    # Made for these points: it fits any chart that covers a small area, in France or elsewhere.
    local = f"+proj=lcc +lat_1={lat - 0.5:.2f} +lat_2={lat + 0.5:.2f} +lat_0={lat:.2f} +lon_0={lon:.2f} +ellps=GRS80"
    usual, *others = (_fit(points, crs, width_pt, height_pt) for crs in (LAMBERT_93, local, WEB_MERCATOR))
    best = min(others, key=_misfit)
    if len(points) >= MIN_POINTS and _misfit(best) * CLEARLY_BETTER < _misfit(usual):
        return best
    return usual


def _misfit(placement: Placement) -> float:
    return math.hypot(*(error or 0 for error in placement.errors_mm))


def _fit(points: Sequence[ControlPoint], crs: str, width_pt: float, height_pt: float) -> Placement:
    """Least squares. Charts keep angles, so the page can only be moved, turned and stretched evenly."""
    transformer = ChartSheet("", None, "", 0, width_pt, height_pt, 1, crs, 0, 0).transformer()
    on_page = [complex(p.x, -p.y) for p in points]
    on_ground = [complex(*transformer.transform(p.lon, p.lat)) for p in points]
    count = len(points)
    middle, ground_middle = sum(on_page) / count, sum(on_ground) / count
    spread = sum(abs(z - middle) ** 2 for z in on_page)
    products = ((z - middle).conjugate() * (w - ground_middle) for z, w in zip(on_page, on_ground, strict=True))
    stretch = sum(products) / spread
    corner = ground_middle - stretch * middle

    def pull(z: complex) -> float:
        """Share of a point's own error that the fit hides: large for a point far from the others."""
        return 1 / count + abs(z - middle) ** 2 / spread

    misses = [abs(corner + stretch * z - w) / abs(stretch) for z, w in zip(on_page, on_ground, strict=True)]
    errors = [
        miss * MM_PER_POINT / (1 - pull(z)) if count > 2 and pull(z) < 1 - 1e-9 else None  # noqa: PLR2004  2 always fit
        for miss, z in zip(misses, on_page, strict=True)
    ]
    typical = math.sqrt(sum(miss**2 for miss in misses) / (count - 2)) * MM_PER_POINT if count > 2 else 0  # noqa: PLR2004
    page_corners = (complex(x, -y) for x in (0, width_pt) for y in (0, height_pt))
    reach = math.sqrt(max(pull(z) for z in page_corners))
    return Placement(crs, stretch, corner, errors, max(typical, CLICK_MM) * reach)


def page_sizes(path: str | Path) -> list[tuple[float, float]]:
    """Width and height in points of each page, as it is read."""
    try:
        with pikepdf.open(path) as pdf:
            return [_size(page) for page in pdf.pages]
    except pikepdf.PasswordError as error:
        raise ChartError(Message("{file}: this PDF is protected by a password", file=Path(path).name)) from error
    except pikepdf.PdfError as error:
        raise ChartError(Message("{file}: not a PDF file", file=Path(path).name)) from error


def extract_page(path: str | Path, number: int, output: str | Path | BytesIO) -> None:
    """Write one page on its own, upright and with its corner at 0, so that everyone measures it the same way."""
    with pikepdf.open(path) as source, pikepdf.new() as result:
        page = source.pages[number]
        size = _size(page)
        result.add_blank_page(page_size=size)
        pikepdf.Page(result.pages[0]).add_overlay(page, pikepdf.Rectangle(0, 0, *size))
        result.save(output)


def _size(page: pikepdf.Page) -> tuple[float, float]:
    # The same box as add_overlay takes.
    x0, y0, x1, y1 = (float(value) for value in page.trimbox)
    unit = float(page.obj.get("/UserUnit", 1))
    size = abs(x1 - x0) * unit, abs(y1 - y0) * unit
    quarter_turns = int(page.obj.get("/Rotate", 0)) // 90
    return size[::-1] if quarter_turns % 2 else size


_DEGREES = re.compile(
    r"""\s*(?P<sign>[-+]|[NSEWO](?=\s*\d))?\s*(?P<degrees>\d+(?:[.,]\d+)?)
    (?:\s*[°\s]\s*(?P<minutes>\d+(?:[.,]\d+)?)\s*['′’]?)?
    (?:\s*(?P<seconds>\d+(?:[.,]\d+)?)\s*(?:"|″|'')?)?\s*°?\s*(?P<side>[NSEWO])?\s*""",  # noqa: RUF001  as typed
    re.VERBOSE | re.IGNORECASE,
)


def parse_degrees(text: str, limit: int) -> float:
    """Read 43.5, 43°30', 43 30 15 N or 2°15'O. West and south are negative, and O is the French west."""
    match = _DEGREES.fullmatch(text)
    if match:
        parts = (match[name] or "0" for name in ("degrees", "minutes", "seconds"))
        degrees, minutes, seconds = (float(part.replace(",", ".")) for part in parts)
        value = degrees + minutes / 60 + seconds / 3600
        side = (match["side"] or match["sign"] or "").upper()
        if max(minutes, seconds) < 60 and value <= limit:  # noqa: PLR2004  as on a clock
            return -value if side in {"-", "S", "W", "O"} else value
    raise ValueError(Message("{text}: not a position, write for example 43°30' or 43.5", text=text))
