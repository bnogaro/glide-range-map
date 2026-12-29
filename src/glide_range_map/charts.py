"""Chart sheets that the software knows how to place on the map."""

import cmath
import hashlib
from dataclasses import dataclass
from datetime import date
from functools import cache
from pathlib import Path

from pyproj import Transformer

from .messages import Message

METRES_PER_POINT = 0.0254 / 72


class ChartError(ValueError):
    """The chart file cannot be used."""


class UnknownChartError(ChartError):
    """The chart may be fine, but nobody has said yet where it lies."""


@cache
def _transformer(crs: str) -> Transformer:
    return Transformer.from_crs("EPSG:4326", crs, always_xy=True)


@dataclass(frozen=True)
class ChartSheet:
    """A chart page and its position in a map projection, to exact scale."""

    title: str
    # None for a chart that the user placed: only its title is known.
    valid_from: date | None
    credit: str
    # Page of the PDF, counted from 0, and its size in points.
    page: int
    width_pt: float
    height_pt: float
    scale: float
    crs: str
    # Projected coordinates of the top left corner of the page, in metres.
    east: float
    north: float
    # Counterclockwise angle of the page, in radians. The charts we measured have north up.
    turn: float = 0

    @property
    def metres_per_point(self) -> float:
        """In projected metres, which web maps stretch."""
        return self.scale * METRES_PER_POINT

    @property
    def corners(self) -> tuple[tuple[float, float], ...]:
        """Projected position of the bottom left, bottom right, top right and top left corners."""
        w, h = self.width_pt, self.height_pt
        return tuple(self.to_projected(x, y) for x, y in ((0, h), (w, h), (w, 0), (0, 0)))

    def to_projected(self, x: float, y: float) -> tuple[float, float]:
        """Projected position of a point of the page, given from its top left corner with y downwards."""
        point = complex(self.east, self.north) + cmath.rect(self.metres_per_point, self.turn) * complex(x, -y)
        return point.real, point.imag

    def to_page(self, east: float, north: float) -> tuple[float, float]:
        point = complex(east - self.east, north - self.north) / cmath.rect(self.metres_per_point, self.turn)
        return point.real, -point.imag

    def holds(self, east: float, north: float) -> bool:
        x, y = self.to_page(east, north)
        return 0 <= x <= self.width_pt and 0 <= y <= self.height_pt

    def shows(self, lon: float, lat: float) -> bool:
        return self.holds(*self.transformer().transform(lon, lat))

    def transformer(self) -> Transformer:
        return _transformer(self.crs)


# The hash of a public file, not a secret.
TOULOUSE_2026_2 = "2f3a95f17c4a8ca51deb49e5c3fb6e1ce61b5f64e14a11e6610d85286efffa3e"  # pragma: allowlist secret

# A sheet is recognised by the SHA-256 of its file, so a new edition is refused
# until its position has been measured. Circles on a misplaced chart would look
# right and be wrong.
#
# Positions are measured on the printed graticule. Toulouse 2026-2: the 2 sets of
# lines fit Lambert-93 within 0.02 point (2 m on the ground).
KNOWN_SHEETS = {
    TOULOUSE_2026_2: ChartSheet(
        title="Toulouse Région Occitanie, 2nde édition 2026",
        valid_from=date(2026, 11, 26),
        credit="Service de l'Information Aéronautique (SIA)",
        page=2,
        width_pt=2863,
        height_pt=1871,
        scale=250_000,
        crs="EPSG:2154",
        east=452_750.12,
        north=6_379_263.27,
    ),
}


def file_digest(path: str | Path) -> str:
    with Path(path).open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def identify_chart(path: str | Path) -> ChartSheet:
    """Find which known sheet a PDF file is."""
    path = Path(path)
    try:
        return KNOWN_SHEETS[file_digest(path)]
    except KeyError:
        known = "; ".join(sheet.title for sheet in KNOWN_SHEETS.values())
        msg = Message(
            "{file}: this chart or edition has not been positioned yet (known: {known})", file=path.name, known=known
        )
        raise UnknownChartError(msg) from None
