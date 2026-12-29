"""Chart sheets that the software knows how to place on the map."""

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


@cache
def _transformer(crs: str) -> Transformer:
    return Transformer.from_crs("EPSG:4326", crs, always_xy=True)


@dataclass(frozen=True)
class ChartSheet:
    """A chart page and its position in a map projection, north up and to exact scale."""

    title: str
    valid_from: date
    credit: str
    # Page of the PDF, counted from 0, and its size in points.
    page: int
    width_pt: float
    height_pt: float
    scale: int
    crs: str
    # Projected coordinates of the top left corner of the page, in metres.
    east: float
    north: float

    @property
    def metres_per_point(self) -> float:
        return self.scale * METRES_PER_POINT

    @property
    def bounds(self) -> tuple[float, float, float, float]:
        """West, south, east and north edges, in projected metres."""
        return (
            self.east,
            self.north - self.height_pt * self.metres_per_point,
            self.east + self.width_pt * self.metres_per_point,
            self.north,
        )

    def shows(self, lon: float, lat: float) -> bool:
        west, south, east, north = self.bounds
        x, y = self.transformer().transform(lon, lat)
        return west <= x <= east and south <= y <= north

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


def identify_chart(path: str | Path) -> ChartSheet:
    """Find which known sheet a PDF file is."""
    path = Path(path)
    with path.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    try:
        return KNOWN_SHEETS[digest]
    except KeyError:
        known = "; ".join(sheet.title for sheet in KNOWN_SHEETS.values())
        msg = Message(
            "{file}: this chart or edition has not been positioned yet (known: {known})", file=path.name, known=known
        )
        raise ChartError(msg) from None
