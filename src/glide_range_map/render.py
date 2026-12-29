"""Draw circles over a chart, on a PDF at exact scale."""

import cmath
import io
import math
from collections.abc import Sequence
from dataclasses import dataclass, field
from datetime import date
from itertools import groupby, pairwise
from pathlib import Path

import pikepdf
from pyproj import Proj
from pyproj.enums import TransformDirection
from reportlab.lib.colors import Color, HexColor, white
from reportlab.lib.units import mm
from reportlab.pdfbase.pdfmetrics import stringWidth
from reportlab.pdfgen.canvas import Canvas

from .charts import METRES_PER_POINT, ChartSheet
from .glide import Circle, GlideSettings, circle_outline, circles_for, printed_altitude
from .messages import Message
from .sites import LandingSite, SiteKind
from .territories import Contender, Point, SharedLine, Territories, runs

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
MARK_RADIUS = 2.8
# Space between a site and its name.
NAME_GAP = 8

# Where labels are tried: around a whole circle, or outwards from the middle of an arc.
CIRCLE_LABEL_STEP_DEGREES = 15
ARC_LABEL_STEP_DEGREES = 5
# An arc shorter than this many labels may go without one.
SHORT_ARC_LABELS = 2
# Between the labels of a line shared by two sites.
LINE_LABEL_SPACING_MM = 50

# Circles are cut at one of their points, so these are close together: 0.35 mm for 20 km at 1:250 000.
POINTS_PER_DEGREE = 4
CIRCLE_POINTS = 360 * POINTS_PER_DEGREE

TEXTS = {
    "fr": {
        "title": "Carte de finesse",
        "ratio": "finesse",
        "altitude": "Altitude minimale sur chaque cercle, en {unit} (QNH) :",
        "between": "Entre deux cercles, lire le cercle extérieur.",
        "line": "Tirets : même altitude pour les deux terrains (finesse {ratio:g}).",
        "switch": "Altitude encadrée : à cet endroit, elle permet de rejoindre l'un ou l'autre. "
        "Entre deux, lire la plus haute ; au-delà, il faut plus haut.",
        "whole": "toute la zone",
        "beyond": "Au-delà du dernier cercle visible, il faut plus haut.",
        "margin": "Marge de {margin:g} m au-dessus du terrain. Cercles à {radii} km.",
        "warning": "Les cercles ignorent le relief, le vent et les espaces aériens. "
        "Ne remplace pas la carte officielle en vigueur.",
        "chart": "Fond : {credit}, {title}, en vigueur le {date:%d/%m/%Y}.",
        "placed": "Fond : {title}, positionné à la main. Vérifiez les cercles sur les terrains imprimés.",
        "sites": "Terrains : {sources}. Carte créée le {date:%d/%m/%Y}.",
    },
    "en": {
        "title": "Glide range map",
        "ratio": "glide ratio",
        "altitude": "Lowest altitude on each circle, in {unit} (QNH):",
        "between": "Between two circles, read the outer one.",
        "line": "Dashes: both fields need the same altitude (glide ratio {ratio:g}).",
        "switch": "Framed altitude: from there, it is enough to reach either field. "
        "Between two, read the higher; beyond them, more is needed.",
        "whole": "whole area",
        "beyond": "Beyond the last visible circle, more altitude is needed.",
        "margin": "Margin of {margin:g} m above the field. Circles at {radii} km.",
        "warning": "Circles ignore terrain, wind and airspace. This map does not replace the current official chart.",
        "chart": "Chart: {credit}, {title}, in force from {date:%Y-%m-%d}.",
        "placed": "Chart: {title}, placed by hand. Check the circles against the printed airfields.",
        "sites": "Sites: {sources}. Map created on {date:%Y-%m-%d}.",
    },
}


@dataclass(frozen=True)
class Place:
    """Any point of the map, with a name only when it is known by one."""

    lon: float
    lat: float
    name: str = ""


@dataclass(frozen=True)
class PageSettings:
    centre: LandingSite | Place
    created: date
    paper: str = "a3"
    landscape: bool = True
    scale: int = 250_000
    language: str = "fr"
    # Whether every site keeps its full circles, or only the ground where it needs the least altitude.
    overlap: bool = True
    # Without overlap, whether to write beside each name the altitude good for all of that site's ground.
    whole_area: bool = False

    def __post_init__(self) -> None:
        if self.paper not in PAPER_SIZES:
            msg = Message("unknown paper size {paper!r}", paper=self.paper)
            raise ValueError(msg)
        if self.scale <= 0:
            msg = Message("the scale must be above zero")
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
        # A projection stretches distances, web maps by 1.4 in France: without this, the scale would be wrong.
        stretch = Proj(sheet.crs).get_factors(page.centre.lon, page.centre.lat).meridional_scale
        self.projected_per_point = self.metres_per_point * stretch

    def from_projected(self, east: float, north: float) -> tuple[float, float]:
        return (
            self.left + self.width / 2 + (east - self._centre[0]) / self.projected_per_point,
            self.bottom + self.height / 2 + (north - self._centre[1]) / self.projected_per_point,
        )

    def from_geographic(self, lon: float, lat: float) -> tuple[float, float]:
        return self.from_projected(*self._transformer.transform(lon, lat))

    def to_projected(self, x: float, y: float) -> tuple[float, float]:
        return (
            self._centre[0] + (x - self.left - self.width / 2) * self.projected_per_point,
            self._centre[1] + (y - self.bottom - self.height / 2) * self.projected_per_point,
        )

    def to_geographic(self, x: float, y: float) -> tuple[float, float]:
        """Longitude and latitude of a point of the page."""
        lon, lat = self._transformer.transform(*self.to_projected(x, y), direction=TransformDirection.INVERSE)
        return lon, lat

    def contains(self, point: tuple[float, float], clearance: float = 0) -> bool:
        x, y = point
        return (
            self.left + clearance <= x <= self.left + self.width - clearance
            and self.bottom + clearance <= y <= self.bottom + self.height - clearance
        )

    def covered_by(self, sheet: ChartSheet) -> bool:
        corners = ((x, y) for x in (0, self.width) for y in (0, self.height))
        return all(sheet.holds(*self.to_projected(self.left + x, self.bottom + y)) for x, y in corners)


@dataclass(frozen=True)
class Label:
    """Rows of coloured text on a white background, centred on a point."""

    rows: Sequence[Sequence[tuple[str, Color]]]
    x: float
    y: float
    angle: float = 0
    framed: bool = False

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
        canvas.setStrokeColor(BLACK)
        canvas.setLineWidth(0.8)
        canvas.roundRect(
            -self.width / 2 - LABEL_PADDING,
            -self.height / 2 - LABEL_PADDING / 2,
            self.width + 2 * LABEL_PADDING,
            self.height + LABEL_PADDING,
            2,
            stroke=int(self.framed),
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

    def fits(self, label: Label, own_mark: tuple[float, float] | None = None) -> bool:
        discs = label.discs()
        return all(self.layout.contains((x, y), radius) for x, y, radius in discs) and not any(
            math.hypot(x - taken_x, y - taken_y) < radius + taken_radius
            for x, y, radius in discs
            for taken_x, taken_y, taken_radius in self._taken
            if (taken_x, taken_y) != own_mark
        )

    def take(self, label: Label) -> None:
        self._taken += label.discs()

    def take_mark(self, x: float, y: float) -> None:
        self._taken.append((x, y, MARK_RADIUS))


def render_map(
    chart: str | Path,
    sheet: ChartSheet,
    sites: Sequence[LandingSite],
    settings: GlideSettings,
    page: PageSettings,
    output: str | Path,
) -> list[Message]:
    """Write the map, and return warnings for the user."""
    if len(settings.glide_ratios) > len(RATIO_COLOURS):
        msg = Message("a map shows at most {count} glide ratios", count=len(RATIO_COLOURS))
        raise ValueError(msg)

    layout = Layout(page, sheet)
    visible = [s for s in sites if layout.contains(layout.from_geographic(s.lon, s.lat))]
    warnings: list[Message] = []
    if not layout.covered_by(sheet):
        warnings.append(Message("the chart does not cover the whole map: part of it is blank"))
    unknown = [site for site in visible if site.elevation_m is None]
    warnings += [Message("{site}: elevation unknown, no circles", site=site.name) for site in unknown]

    drawing = io.BytesIO()
    canvas = Canvas(drawing, pagesize=layout.page_size)
    canvas.setTitle(_title(page))
    warnings += _draw_sites(canvas, layout, visible, settings, page)
    _draw_legend(canvas, layout, sheet, sites, settings, page)
    canvas.save()

    _place_over_chart(drawing, Path(chart), sheet, layout, Path(output))
    return warnings


@dataclass(frozen=True)
class Ring:
    """A circle on the page, with the arcs of it that are drawn."""

    site: LandingSite
    circle: Circle
    centre: tuple[float, float]
    points: Sequence[tuple[float, float]]
    arcs: Sequence[Sequence[int]]

    @property
    def radius(self) -> float:
        return math.dist(self.points[0], self.centre)

    def is_whole(self, arc: Sequence[int]) -> bool:
        return len(arc) == len(self.points)

    def shows_in(self, layout: Layout) -> bool:
        return any(layout.contains(self.points[index]) for arc in self.arcs for index in arc)


def _draw_sites(
    canvas: Canvas, layout: Layout, sites: Sequence[LandingSite], settings: GlideSettings, page: PageSettings
) -> list[Message]:
    frame = canvas.beginPath()
    frame.rect(layout.left, layout.bottom, layout.width, layout.height)
    canvas.saveState()
    canvas.clipPath(frame, stroke=0)

    territories = None if page.overlap else _share_ground(layout, sites, settings)
    lines = [] if territories is None else list(territories.lines())
    rings = [_ring(layout, site, circle, territories) for site in sites for circle in circles_for(site, settings)]
    for colour, line_colour, width in ((HALO, HALO, 3.2), (CIRCLE_COLOUR, BLACK, 1.3)):
        canvas.setLineWidth(width)
        canvas.setStrokeColor(colour)
        for ring in rings:
            for arc in ring.arcs:
                _draw_line(canvas, [ring.points[index] for index in arc], closed=ring.is_whole(arc))
        canvas.setStrokeColor(line_colour)
        canvas.setDash([] if line_colour is HALO else [5, 3])
        for line in lines:
            _draw_line(canvas, [_from_plane(layout, point) for point in line.points])
        canvas.setDash([])

    placer = LabelPlacer(layout)
    warnings = _draw_marks_and_names(canvas, placer, rings, sites, territories, settings, page)
    # Small circles have the fewest places for a label, so they choose first.
    warnings += [
        Message(
            "{site}: no room for the altitudes on the {radius:g} km circle",
            site=ring.site.name,
            radius=ring.circle.radius_km,
        )
        for ring in sorted(rings, key=lambda ring: ring.circle.radius_km)
        if not _draw_circle_labels(canvas, layout, placer, ring)
    ]
    # Last, because the circles are needed on every map.
    for line in lines:
        _draw_line_labels(canvas, placer, line, settings)
    canvas.restoreState()
    canvas.setStrokeColor(BLACK)
    canvas.setLineWidth(0.8)
    canvas.rect(layout.left, layout.bottom, layout.width, layout.height)
    return warnings


def _draw_marks_and_names(  # noqa: PLR0913, PLR0917  what is on the map has no common owner
    canvas: Canvas,
    placer: LabelPlacer,
    rings: Sequence[Ring],
    sites: Sequence[LandingSite],
    territories: Territories | None,
    settings: GlideSettings,
    page: PageSettings,
) -> list[Message]:
    layout = placer.layout
    for site in sites:
        _draw_site_mark(canvas, layout, site)
        placer.take_mark(*layout.from_geographic(site.lon, site.lat))
    warnings: list[Message] = []
    for site in sites:
        whole_area: list[Sequence[tuple[str, Color]]] = []
        contender = _contender(layout, site)
        if territories is not None and contender is not None:
            extent = territories.extent_km(contender, lambda point: layout.contains(_from_plane(layout, point)))
            if extent is None:
                warnings.append(
                    Message("{site}: no circles, because sites nearby need less altitude everywhere", site=site.name)
                )
            elif page.whole_area:
                own = [ring for ring in rings if ring.site == site]
                whole_area = _whole_area(layout, own, extent, page.language)
        if not _draw_site_name(canvas, layout, placer, site, [_name_row(site, settings), *whole_area]):
            warnings.append(Message("{site}: no room for its name, which may cover another label", site=site.name))
    return warnings


def _share_ground(layout: Layout, sites: Sequence[LandingSite], settings: GlideSettings) -> Territories:
    # The lowest glide ratio is the cautious one, and a line can only be right for one of them.
    contenders = [contender for site in sites if (contender := _contender(layout, site))]
    return Territories(contenders, min(settings.glide_ratios), max(settings.radii_km))


def _contender(layout: Layout, site: LandingSite) -> Contender | None:
    if site.elevation_m is None:
        return None
    return Contender(*_to_plane(layout, layout.from_geographic(site.lon, site.lat)), site.elevation_m)


def _to_plane(layout: Layout, point: tuple[float, float]) -> tuple[float, float]:
    """Page points to kilometres."""
    return point[0] * layout.metres_per_point / 1000, point[1] * layout.metres_per_point / 1000


def _from_plane(layout: Layout, point: tuple[float, float]) -> tuple[float, float]:
    return point[0] * 1000 / layout.metres_per_point, point[1] * 1000 / layout.metres_per_point


def _ring(layout: Layout, site: LandingSite, circle: Circle, territories: Territories | None) -> Ring:
    outline = circle_outline(site, circle.radius_km, CIRCLE_POINTS)[:-1]
    points = [layout.from_geographic(lon, lat) for lon, lat in outline]
    contender = _contender(layout, site)
    if territories is None or contender is None:
        arcs = [list(range(len(points)))]
    else:
        arcs = runs([territories.owns(contender, _to_plane(layout, point)) for point in points])
    return Ring(site, circle, layout.from_geographic(site.lon, site.lat), points, arcs)


def _whole_area(
    layout: Layout, rings: Sequence[Ring], extent_km: float, language: str
) -> list[Sequence[tuple[str, Color]]]:
    """Row of altitudes good for all of a site's ground, when the circle around that ground is not on the map.

    Without them, the last circle drawn would be read for the ground outside it, which is too low.
    """
    around = next(ring for ring in rings if ring.circle.radius_km >= extent_km)
    if around.shows_in(layout):
        return []
    return [[(f"{TEXTS[language]['whole']}:", BLACK), *_altitudes(around.circle)]]


def _altitudes(circle: Circle) -> list[tuple[str, Color]]:
    return [
        (f"{ratio:g}: {altitude}", colour)
        for (ratio, altitude), colour in zip(circle.altitudes.items(), RATIO_COLOURS, strict=False)
    ]


def _draw_line(canvas: Canvas, points: Sequence[tuple[float, float]], *, closed: bool = False) -> None:
    path = canvas.beginPath()
    path.moveTo(*points[0])
    for point in points[1:]:
        path.lineTo(*point)
    if closed:
        path.close()
    canvas.drawPath(path)


def _draw_site_mark(canvas: Canvas, layout: Layout, site: LandingSite) -> None:
    x, y = layout.from_geographic(site.lon, site.lat)
    canvas.setStrokeColor(white)
    canvas.setFillColor(CIRCLE_COLOUR)
    canvas.setLineWidth(0.8)
    if site.kind is SiteKind.OUTLANDING:
        canvas.rect(x - 2.4, y - 2.4, 4.8, 4.8, fill=1)
    else:
        canvas.circle(x, y, MARK_RADIUS, fill=1)


def _name_row(site: LandingSite, settings: GlideSettings) -> Sequence[tuple[str, Color]]:
    elevation = "?" if site.elevation_m is None else f"{settings.unit.convert(site.elevation_m):.0f}"
    return [(f"{site.name}  {elevation} {settings.unit.symbol}", BLACK)]


def _draw_site_name(
    canvas: Canvas, layout: Layout, placer: LabelPlacer, site: LandingSite, rows: Sequence[Sequence[tuple[str, Color]]]
) -> bool:
    """Write the name beside its site, where it hides no other name. False when there is no such place."""
    x, y = layout.from_geographic(site.lon, site.lat)
    size = Label(rows, x, y)
    aside = NAME_GAP + size.width / 2
    above = NAME_GAP + size.height / 2
    places: list[tuple[float, float]] = [(aside, 0), (-aside, 0), (0, above), (0, -above)]
    places += [(side, level) for level in (above, -above) for side in (aside, -aside)]
    labels = [Label(rows, x + right, y + up) for right, up in places]
    free = next((label for label in labels if placer.fits(label, own_mark=(x, y))), None)
    label = free or labels[0]
    label.draw(canvas)
    placer.take(label)
    return free is not None


def _draw_circle_labels(canvas: Canvas, layout: Layout, placer: LabelPlacer, ring: Ring) -> bool:
    """Write the altitudes once on the circle. False when a circle that needs them has no room."""
    parts = _altitudes(ring.circle)
    # A label longer than the radius would leave the circle at both ends:
    # put the altitudes above each other instead.
    rows = [parts] if _row_width(parts) <= ring.radius else [[part] for part in parts]
    width = max(_row_width(row) for row in rows)

    def points_shown(arc: Sequence[int]) -> int:
        return sum(layout.contains(ring.points[index]) for index in arc)

    # The longest arc is the easiest to find.
    arcs = sorted(ring.arcs, key=points_shown, reverse=True)
    if width <= ring.radius:
        half_label = math.ceil(math.degrees(math.asin(width / 2 / ring.radius)) * POINTS_PER_DEGREE)
        for arc in arcs:
            for position in _label_positions(ring, arc, half_label):
                label = _label_on(ring, arc[position], rows)
                if placer.fits(label):
                    label.draw(canvas)
                    placer.take(label)
                    return True
    longest = points_shown(arcs[0]) if arcs else 0
    length = longest * math.tau * ring.radius / len(ring.points)
    needed = longest and (ring.is_whole(arcs[0]) or length > SHORT_ARC_LABELS * width)
    return not needed


def _label_positions(ring: Ring, arc: Sequence[int], half_label: int) -> Sequence[int]:
    """Positions along an arc where a label can go, best first."""
    if ring.is_whole(arc):
        return range(0, len(arc), CIRCLE_LABEL_STEP_DEGREES * POINTS_PER_DEGREE)
    middle = len(arc) // 2
    step = ARC_LABEL_STEP_DEGREES * POINTS_PER_DEGREE
    room = range(half_label, len(arc) - half_label)
    offsets = range(0, middle + 1, step)
    return [p for offset in offsets for p in dict.fromkeys((middle - offset, middle + offset)) if p in room]


def _label_on(ring: Ring, index: int, rows: Sequence[Sequence[tuple[str, Color]]]) -> Label:
    x, y = ring.points[index]
    # Along the circle, and never upside down.
    angle = math.degrees(math.atan2(y - ring.centre[1], x - ring.centre[0])) - 90
    return Label(rows, x, y, (angle + 90) % 180 - 90)


def _draw_line_labels(canvas: Canvas, placer: LabelPlacer, line: SharedLine, settings: GlideSettings) -> None:
    """Write along a line the altitude to be at there to reach either of its two sites.

    It is lowest between the sites and grows on both sides, so one label is not enough for a long line.
    """
    layout = placer.layout
    for path in paths_on_map(layout, line):
        needed = [line.needed_m(point, min(settings.glide_ratios)) for point in path]
        lowest = needed.index(min(needed))
        # From the lowest point outwards.
        spots = sorted(range(len(path)), key=lambda index: abs(index - lowest))
        written: list[int] = []
        for spot in spots:
            if any(abs(spot - other) < LINE_LABEL_SPACING_MM for other in written):
                continue
            label = line_label(layout, line, path, spot, settings)
            if label and placer.fits(label):
                label.draw(canvas)
                placer.take(label)
                written.append(spot)


def paths_on_map(layout: Layout, line: SharedLine) -> list[list[Point]]:
    """The stretches of a line that the map shows, as one point per millimetre of paper."""
    step_km = mm * layout.metres_per_point / 1000
    path: list[Point] = [line.points[0]]
    for start, end in pairwise(line.points):
        count = math.ceil(math.dist(start, end) / step_km)
        path += [
            (start[0] + (end[0] - start[0]) * n / count, start[1] + (end[1] - start[1]) * n / count)
            for n in range(1, count + 1)
        ]
    # The first of these points are closer together than 1 mm where the line bends.
    even = [path[0]]
    for point in path:
        if math.dist(even[-1], point) >= step_km * (1 - 1e-6):
            even.append(point)
    shown = [layout.contains(_from_plane(layout, point)) for point in even]
    stretches = [list(group) for on, group in groupby(range(len(even)), key=shown.__getitem__) if on]
    return [[even[index] for index in stretch] for stretch in stretches]


def line_label(
    layout: Layout, line: SharedLine, path: Sequence[Point], spot: int, settings: GlideSettings
) -> Label | None:
    """The label centred on a spot, or None where the line is too short to hold it."""

    def row(points: Sequence[Point]) -> list[tuple[str, Color]]:
        return [
            (f"{ratio:g}: {printed_altitude(settings.margin_m + highest, settings.unit)}", colour)
            for ratio, colour in zip(settings.glide_ratios, RATIO_COLOURS, strict=False)
            for highest in [max(line.needed_m(point, ratio) for point in points)]
        ]

    half = math.ceil(_row_width(row([path[spot]])) / 2 / mm)
    if spot < half or spot + half >= len(path):
        return None
    # Good for all of the line that the label hides, not only for its middle.
    covered = path[spot - half : spot + half + 1]
    x, y = _from_plane(layout, path[spot])
    (x0, y0), (x1, y1) = (_from_plane(layout, point) for point in (covered[0], covered[-1]))
    angle = math.degrees(math.atan2(y1 - y0, x1 - x0))
    return Label([row(covered)], x, y, (angle + 90) % 180 - 90, framed=True)


def _title(page: PageSettings) -> str:
    return " - ".join(filter(None, (TEXTS[page.language]["title"], page.centre.name)))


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
    line = 3.6 * mm

    canvas.setFillColor(BLACK)
    canvas.setFont(FONT, 11)
    canvas.drawString(left, top, _title(page))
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
    reading = [margin, texts["between"]]
    shared: list[str] = []
    if not page.overlap:
        # Ground can be left outside the last circle that shows, and its altitude is too low there.
        if not page.whole_area:
            reading.append(texts["beyond"])
        shared = [texts["line"].format(ratio=min(settings.glide_ratios)), texts["switch"]]
    chart = texts["chart" if sheet.valid_from else "placed"].format(
        credit=sheet.credit, title=sheet.title, date=sheet.valid_from
    )
    sources = ", ".join(sorted({site.source for site in sites if site.source}))
    for number, (font, text) in enumerate(
        (
            ("Helvetica", " ".join(reading)),
            *([("Helvetica", " ".join(shared))] if shared else []),
            (FONT, texts["warning"]),
            ("Helvetica", chart),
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
    zoom = cmath.rect(sheet.metres_per_point / layout.projected_per_point, sheet.turn)
    x, y = layout.from_projected(*sheet.corners[0])
    content = (
        f"q {layout.left:.4f} {layout.bottom:.4f} {layout.width:.4f} {layout.height:.4f} re W n "
        f"{zoom.real:.8f} {zoom.imag:.8f} {-zoom.imag:.8f} {zoom.real:.8f} {x:.4f} {y:.4f} cm /Chart Do Q\n"
    )
    with pikepdf.open(drawing) as result, pikepdf.open(chart) as source:
        form = result.copy_foreign(source.pages[sheet.page].as_form_xobject())
        page = result.pages[0]
        page.add_resource(form, pikepdf.Name.XObject, pikepdf.Name.Chart)
        page.contents_add(content.encode(), prepend=True)
        result.save(output)
