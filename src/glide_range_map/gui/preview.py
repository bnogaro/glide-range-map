"""Draw the map of a form, as the PDF to print and as a picture of that same PDF to show."""

import math
import threading
from dataclasses import dataclass
from functools import lru_cache
from io import BytesIO
from pathlib import Path

import pypdfium2
from PIL.Image import Image

from glide_range_map.charts import ChartSheet, UnknownChartError, identify_chart
from glide_range_map.messages import Message
from glide_range_map.placement import extract_page
from glide_range_map.render import Layout, Place, render_map
from glide_range_map.sites import LandingSite

from . import library
from .form import Form, load_sites

# Pixels per point: the chart's small print stays readable when zoomed in.
PICTURE_SCALE = 2
# Pixels: more would need several hundred megabytes of memory.
LARGEST_PICTURE = 40_000_000
# PDFium cannot work for two threads at once.
_PDFIUM = threading.Lock()


@dataclass(frozen=True)
class Drawing:
    pdf: Path
    picture: Path
    layout: Layout
    centre: LandingSite | Place
    # Every site in the frame, also those that are switched off.
    in_frame: list[LandingSite]

    def point_at(self, image_x: float, image_y: float) -> tuple[float, float] | None:
        """Longitude and latitude of a pixel of the picture, or None outside the map."""
        x, y = image_x / PICTURE_SCALE, self.layout.page_size[1] - image_y / PICTURE_SCALE
        return self.layout.to_geographic(x, y) if self.layout.contains((x, y)) else None


@dataclass(frozen=True)
class Outcome:
    sites: list[LandingSite]
    warnings: list[Message]
    # None when a chart or sites are still missing.
    drawing: Drawing | None = None


def draw(form: Form, folder: Path, number: int) -> Outcome:
    """Draw the map into the folder. Each one has its own number, so that the browser never shows an older picture."""
    sites, warnings = load_sites(form.site_files, form.elevations_m)
    if not form.chart or not sites:
        return Outcome(sites, warnings)
    try:
        sheet = known_chart(form.chart)
    except FileNotFoundError:
        missing = Message("{file}: this file is missing, add it again", file=form.chart)
        return Outcome(sites, [*warnings, missing])

    settings = form.glide_settings()
    centre = form.centre(sites, sheet)
    page = form.page_settings(centre)
    layout = Layout(page, sheet)
    in_frame = [site for site in sites if layout.contains(layout.from_geographic(site.lon, site.lat))]
    # A file for all of France has remarks about sites that this map does not show.
    names = {site.name for site in in_frame}
    warnings = [warning for warning in warnings if warning.values.get("site", "") in {"", *names}]
    pdf, picture = folder / f"map-{number}.pdf", folder / f"map-{number}.jpg"
    drawn = [site for site in sites if form.drawn(site)]
    warnings = warnings + render_map(library.file_path(form.chart), sheet, drawn, settings, page, pdf)
    with _PDFIUM, pypdfium2.PdfDocument(pdf) as document:
        document[0].render(scale=PICTURE_SCALE).to_pil().save(picture, quality=88)
    return Outcome(sites, warnings, Drawing(pdf, picture, layout, centre, in_frame))


def known_chart(name: str) -> ChartSheet:
    path = library.file_path(name)
    status = path.stat()
    return _identify(path, status.st_mtime_ns, status.st_size)


@lru_cache(maxsize=8)
def _identify(path: Path, _modified: int, _size: int) -> ChartSheet:
    """Reading the whole chart takes a second, so do it only when the file changes."""
    try:
        return identify_chart(path)
    except UnknownChartError:
        placed = library.read_placed(path)
        if placed is None:
            raise
        return placed


def render_page(path: Path, number: int) -> Image:
    """A page of a chart, large enough to find the middle of a printed symbol."""
    # Drawn as it will be kept: with the margins that a printer cuts off, each click would be a little off.
    content = BytesIO()
    extract_page(path, number, content)
    with _PDFIUM, pypdfium2.PdfDocument(content) as document:
        page = document[0]
        width, height = page.get_size()
        return page.render(scale=min(PICTURE_SCALE, math.sqrt(LARGEST_PICTURE / (width * height)))).to_pil()
