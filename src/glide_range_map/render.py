"""Draw circles over a chart, on a PDF at exact scale."""

import io
import math
from collections.abc import Sequence
from dataclasses import dataclass, field
from datetime import date
from pathlib import Path

import pikepdf
from reportlab.lib.colors import Color, HexColor, white
from reportlab.lib.units import mm
from reportlab.pdfbase.pdfmetrics import stringWidth
from reportlab.pdfgen.canvas import Canvas

from .charts import METRES_PER_POINT, ChartSheet
from .glide import Circle, GlideSettings, circle_outline, circles_for
from .sites import LandingSite, SiteKind

PAPER_SIZES = {"a4": (210 * mm, 297 * mm), "a3": (297 * mm, 420 * mm)}
PAGE_MARGIN = 8 * mm
LEGEND_HEIGHT = 27 * mm

# The chart already uses red, blue, green, orange and brown.
CIRCLE_COLOUR = HexColor("#B0009A")
RATIO_COLOURS = (HexColor("#7A0099"), HexColor("#00575C"), HexColor("#8A3B00"))
BLACK = HexColor("#111111")
HALO = Color(1, 1, 1, alpha=0.75)
LABEL_BACKGROUND = Color(1, 1, 1, alpha=0.9)

FONT = "Helvetica-Bold"
LABEL_SIZE = 7.5
LABEL_PADDING = 2
LABEL_BEARINGS = range(0, 360, 15)
LABELS_PER_CIRCLE = 3
LABEL_SPREAD_DEGREES = 90

TEXTS = {
    "fr": {
        "title": "Carte de finesse",
        "ratio": "finesse",
        "altitude": "Altitude minimale sur chaque cercle, en {unit} (QNH) :",
        "between": "Entre deux cercles, lire le cercle extérieur.",
        "margin": "Marge de {margin:g} m au-dessus du terrain. Cercles à {radii} km.",
        "warning": "Les cercles ignorent le relief, le vent et les espaces aériens. "
        "Ne remplace pas la carte officielle en vigueur.",
        "chart": "Fond : {credit}, {title}, en vigueur le {date:%d/%m/%Y}.",
        "sites": "Terrains : {sources}. Carte créée le {date:%d/%m/%Y}.",
    },
    "en": {
        "title": "Glide range map",
        "ratio": "glide ratio",
        "altitude": "Lowest altitude on each circle, in {unit} (QNH):",
        "between": "Between two circles, read the outer one.",
        "margin": "Margin of {margin:g} m above the field. Circles at {radii} km.",
        "warning": "Circles ignore terrain, wind and airspace. This map does not replace the current official chart.",
        "chart": "Chart: {credit}, {title}, in force from {date:%Y-%m-%d}.",
        "sites": "Sites: {sources}. Map created on {date:%Y-%m-%d}.",
    },
}


@dataclass(frozen=True)
class PageSettings:
    centre: LandingSite
    created: date
    paper: str = "a3"
    landscape: bool = True
    scale: int = 250_000
    language: str = "fr"

    def __post_init__(self) -> None:
        if self.paper not in PAPER_SIZES:
            msg = f"unknown paper size {self.paper!r}"
            raise ValueError(msg)
        if self.scale <= 0:
            msg = "the scale must be above zero"
            raise ValueError(msg)


class Layout:
    """Where things go on the page. All page positions are in points from the bottom left."""

    def __init__(self, page: PageSettings, sheet: ChartSheet) -> None:
        short, long = PAPER_SIZES[page.paper]
        self.page_size = (long, short) if page.landscape else (short, long)
        self.left = self.bottom_of_legend = PAGE_MARGIN
        self.bottom = PAGE_MARGIN + LEGEND_HEIGHT
        self.width = self.page_size[0] - 2 * PAGE_MARGIN
        self.height = self.page_size[1] - self.bottom - PAGE_MARGIN
        self.metres_per_point = page.scale * METRES_PER_POINT
        self._transformer = sheet.transformer()
        self._centre = self._transformer.transform(page.centre.lon, page.centre.lat)

    def from_projected(self, east: float, north: float) -> tuple[float, float]:
        return (
            self.left + self.width / 2 + (east - self._centre[0]) / self.metres_per_point,
            self.bottom + self.height / 2 + (north - self._centre[1]) / self.metres_per_point,
        )

    def from_geographic(self, lon: float, lat: float) -> tuple[float, float]:
        return self.from_projected(*self._transformer.transform(lon, lat))

    def contains(self, point: tuple[float, float], clearance: float = 0) -> bool:
        x, y = point
        return (
            self.left + clearance <= x <= self.left + self.width - clearance
            and self.bottom + clearance <= y <= self.bottom + self.height - clearance
        )

    def covered_by(self, sheet: ChartSheet) -> bool:
        west, south, east, north = sheet.bounds
        x0, y0 = self.from_projected(west, south)
        x1, y1 = self.from_projected(east, north)
        return (
            x0 <= self.left and y0 <= self.bottom and x1 >= self.left + self.width and y1 >= self.bottom + self.height
        )


@dataclass(frozen=True)
class Label:
    """Rows of coloured text on a white background, centred on a point."""

    rows: Sequence[Sequence[tuple[str, Color]]]
    x: float
    y: float
    angle: float = 0

    @property
    def width(self) -> float:
        return max(_row_width(row) for row in self.rows)

    @property
    def height(self) -> float:
        return LABEL_SIZE * len(self.rows)

    def discs(self) -> list[tuple[float, float, float]]:
        """Cover the label with a row of discs, to compare its position with others."""
        radius = self.height / 2 + LABEL_PADDING
        count = max(2, math.ceil(self.width / radius))
        cos, sin = math.cos(math.radians(self.angle)), math.sin(math.radians(self.angle))
        offsets = [self.width * (n / (count - 1) - 0.5) for n in range(count)]
        return [(self.x + offset * cos, self.y + offset * sin, radius) for offset in offsets]

    def draw(self, canvas: Canvas) -> None:
        canvas.saveState()
        canvas.translate(self.x, self.y)
        canvas.rotate(self.angle)
        canvas.setFillColor(LABEL_BACKGROUND)
        canvas.roundRect(
            -self.width / 2 - LABEL_PADDING,
            -self.height / 2 - LABEL_PADDING / 2,
            self.width + 2 * LABEL_PADDING,
            self.height + LABEL_PADDING,
            2,
            stroke=0,
            fill=1,
        )
        canvas.setFont(FONT, LABEL_SIZE)
        for number, row in enumerate(self.rows):
            x = -_row_width(row) / 2
            y = self.height / 2 - LABEL_SIZE * (number + 0.86)
            for text, colour in row:
                canvas.setFillColor(colour)
                canvas.drawString(x, y, text)
                x += stringWidth(text, FONT, LABEL_SIZE) + LABEL_SIZE
        canvas.restoreState()


def _row_width(row: Sequence[tuple[str, Color]]) -> float:
    return sum(stringWidth(text, FONT, LABEL_SIZE) for text, _ in row) + LABEL_SIZE * (len(row) - 1)


@dataclass
class LabelPlacer:
    """Keeps labels inside the map and off each other."""

    layout: Layout
    _taken: list[tuple[float, float, float]] = field(default_factory=list)

    def fits(self, label: Label) -> bool:
        discs = label.discs()
        return all(self.layout.contains((x, y), radius) for x, y, radius in discs) and not any(
            math.hypot(x - taken_x, y - taken_y) < radius + taken_radius
            for x, y, radius in discs
            for taken_x, taken_y, taken_radius in self._taken
        )

    def take(self, label: Label) -> None:
        self._taken += label.discs()


def render_map(
    chart: str | Path,
    sheet: ChartSheet,
    sites: Sequence[LandingSite],
    settings: GlideSettings,
    page: PageSettings,
    output: str | Path,
) -> list[str]:
    """Write the map, and return warnings for the user."""
    if len(settings.glide_ratios) > len(RATIO_COLOURS):
        msg = f"a map shows at most {len(RATIO_COLOURS)} glide ratios"
        raise ValueError(msg)

    layout = Layout(page, sheet)
    visible = [s for s in sites if layout.contains(layout.from_geographic(s.lon, s.lat))]
    warnings = []
    if not layout.covered_by(sheet):
        warnings.append("the chart does not cover the whole map: part of it is blank")
    warnings += [f"{s.name}: elevation unknown, no circles" for s in visible if s.elevation_m is None]

    drawing = io.BytesIO()
    canvas = Canvas(drawing, pagesize=layout.page_size)
    canvas.setTitle(f"{TEXTS[page.language]['title']} - {page.centre.name}")
    warnings += _draw_sites(canvas, layout, visible, settings)
    _draw_legend(canvas, layout, sheet, sites, settings, page)
    canvas.save()

    _place_over_chart(drawing, Path(chart), sheet, layout, Path(output))
    return warnings


def _draw_sites(canvas: Canvas, layout: Layout, sites: Sequence[LandingSite], settings: GlideSettings) -> list[str]:
    frame = canvas.beginPath()
    frame.rect(layout.left, layout.bottom, layout.width, layout.height)
    canvas.saveState()
    canvas.clipPath(frame, stroke=0)

    circles = [(site, circle) for site in sites for circle in circles_for(site, settings)]
    for colour, width in ((HALO, 3.2), (CIRCLE_COLOUR, 1.3)):
        canvas.setStrokeColor(colour)
        canvas.setLineWidth(width)
        for site, circle in circles:
            _draw_ring(canvas, layout, site, circle)

    placer = LabelPlacer(layout)
    for site in sites:
        _draw_site_mark(canvas, layout, placer, site, settings)
    # Small circles have the fewest places for a label, so they choose first.
    unlabelled = [
        f"{site.name}: no room for the altitudes on the {circle.radius_km:g} km circle"
        for site, circle in sorted(circles, key=lambda pair: pair[1].radius_km)
        if not _draw_circle_labels(canvas, layout, placer, site, circle)
    ]
    canvas.restoreState()
    canvas.setStrokeColor(BLACK)
    canvas.setLineWidth(0.8)
    canvas.rect(layout.left, layout.bottom, layout.width, layout.height)
    return unlabelled


def _draw_ring(canvas: Canvas, layout: Layout, site: LandingSite, circle: Circle) -> None:
    points = [layout.from_geographic(lon, lat) for lon, lat in circle_outline(site, circle.radius_km)]
    path = canvas.beginPath()
    path.moveTo(*points[0])
    for point in points[1:]:
        path.lineTo(*point)
    path.close()
    canvas.drawPath(path)


def _draw_site_mark(
    canvas: Canvas, layout: Layout, placer: LabelPlacer, site: LandingSite, settings: GlideSettings
) -> None:
    x, y = layout.from_geographic(site.lon, site.lat)
    canvas.setStrokeColor(white)
    canvas.setFillColor(CIRCLE_COLOUR)
    canvas.setLineWidth(0.8)
    if site.kind is SiteKind.OUTLANDING:
        canvas.rect(x - 2.4, y - 2.4, 4.8, 4.8, fill=1)
    else:
        canvas.circle(x, y, 2.8, fill=1)

    elevation = "?" if site.elevation_m is None else f"{settings.unit.convert(site.elevation_m):.0f}"
    row = [(f"{site.name}  {elevation} {settings.unit.symbol}", BLACK)]
    label = Label([row], x + 8 + _row_width(row) / 2, y)
    label.draw(canvas)
    placer.take(label)


def _draw_circle_labels(canvas: Canvas, layout: Layout, placer: LabelPlacer, site: LandingSite, circle: Circle) -> bool:
    """Write the altitudes at a few places along the circle, if there is room."""
    parts = [
        (f"{ratio:g}: {altitude}", colour)
        for (ratio, altitude), colour in zip(circle.altitudes.items(), RATIO_COLOURS, strict=False)
    ]
    outline = circle_outline(site, circle.radius_km, points=360)
    centre = layout.from_geographic(site.lon, site.lat)

    used: list[int] = []
    for bearing in LABEL_BEARINGS:
        if any(min(abs(bearing - other), 360 - abs(bearing - other)) < LABEL_SPREAD_DEGREES for other in used):
            continue
        x, y = layout.from_geographic(*outline[bearing])
        # Along the circle, and never upside down.
        angle = math.degrees(math.atan2(y - centre[1], x - centre[0])) - 90
        angle = (angle + 90) % 180 - 90
        radius = math.hypot(x - centre[0], y - centre[1])
        # A label longer than the radius would leave the circle at both ends:
        # put the altitudes above each other instead.
        label = Label([parts], x, y, angle)
        if label.width > radius:
            label = Label([[part] for part in parts], x, y, angle)
        if label.width > radius or not placer.fits(label):
            continue
        label.draw(canvas)
        placer.take(label)
        used.append(bearing)
        if len(used) == LABELS_PER_CIRCLE:
            break
    return bool(used)


def _draw_legend(
    canvas: Canvas,
    layout: Layout,
    sheet: ChartSheet,
    sites: Sequence[LandingSite],
    settings: GlideSettings,
    page: PageSettings,
) -> None:
    texts = TEXTS[page.language]
    left, top = layout.left, layout.bottom - 5 * mm
    line = 4 * mm

    canvas.setFillColor(BLACK)
    canvas.setFont(FONT, 11)
    canvas.drawString(left, top, f"{texts['title']} - {page.centre.name}")
    _draw_scale_bar(canvas, layout, page.scale, top)

    canvas.setFont(FONT, 8)
    x = left
    altitude = texts["altitude"].format(unit=settings.unit.symbol)
    canvas.drawString(x, top - line, altitude)
    x += stringWidth(altitude, FONT, 8) + 6
    for ratio, colour in zip(settings.glide_ratios, RATIO_COLOURS, strict=False):
        text = f"{ratio:g} = {texts['ratio']} {ratio:g}"
        canvas.setFillColor(colour)
        canvas.drawString(x, top - line, text)
        x += stringWidth(text, FONT, 8) + 10

    canvas.setFillColor(BLACK)
    radii = ", ".join(f"{radius:g}" for radius in sorted(settings.radii_km))
    margin = texts["margin"].format(margin=settings.margin_m, radii=radii)
    sources = ", ".join(sorted({site.source for site in sites if site.source}))
    for number, (font, text) in enumerate(
        (
            ("Helvetica", f"{margin} {texts['between']}"),
            (FONT, texts["warning"]),
            ("Helvetica", texts["chart"].format(credit=sheet.credit, title=sheet.title, date=sheet.valid_from)),
            ("Helvetica", texts["sites"].format(sources=sources, date=page.created)),
        ),
        start=2,
    ):
        size = 8 * min(1, layout.width / stringWidth(text, font, 8))
        canvas.setFont(font, size)
        canvas.drawString(left, top - number * line, text)


def _draw_scale_bar(canvas: Canvas, layout: Layout, scale: int, y: float) -> None:
    kilometre = 1000 / layout.metres_per_point
    right = layout.left + layout.width
    for start in range(0, 10, 2):
        canvas.setLineWidth(0.6)
        canvas.setStrokeColor(BLACK)
        canvas.setFillColor(white if start % 4 else BLACK)
        canvas.rect(right - (10 - start) * kilometre, y, 2 * kilometre, 1.5 * mm, fill=1)
    canvas.setFillColor(BLACK)
    canvas.setFont(FONT, 8)
    canvas.drawRightString(right, y - 3.5 * mm, f"10 km   1:{scale:,}".replace(",", " "))


def _place_over_chart(drawing: io.BytesIO, chart: Path, sheet: ChartSheet, layout: Layout, output: Path) -> None:
    """Put the chart under the drawing. It stays vector, so it prints as sharp as the original."""
    zoom = sheet.metres_per_point / layout.metres_per_point
    x, y = layout.from_projected(*sheet.bounds[:2])
    content = (
        f"q {layout.left:.4f} {layout.bottom:.4f} {layout.width:.4f} {layout.height:.4f} re W n "
        f"{zoom:.8f} 0 0 {zoom:.8f} {x:.4f} {y:.4f} cm /Chart Do Q\n"
    )
    with pikepdf.open(drawing) as result, pikepdf.open(chart) as source:
        form = result.copy_foreign(source.pages[sheet.page].as_form_xobject())
        page = result.pages[0]
        page.add_resource(form, pikepdf.Name.XObject, pikepdf.Name.Chart)
        page.contents_add(content.encode(), prepend=True)
        result.save(output)
