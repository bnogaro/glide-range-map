"""Draw circles over a chart, on a PDF at exact scale."""

import cmath
import io
import math
from collections.abc import Callable, Iterable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from datetime import date
from itertools import groupby, pairwise
from pathlib import Path
from typing import Self

import pikepdf
from pyproj import Proj
from pyproj.enums import TransformDirection
from reportlab.lib.colors import Color, HexColor, white
from reportlab.lib.units import mm
from reportlab.pdfbase.pdfmetrics import stringWidth
from reportlab.pdfgen.canvas import Canvas

from .airspace import GROUPS, Airspace
from .charts import METRES_PER_POINT, ChartSheet
from .glide import Circle, GlideSettings, Unit, circle_outline, circles_for, printed_altitude
from .messages import Message
from .sites import LandingSite, SiteKind
from .terrain import Ground, Reach
from .territories import Contender, Point, SharedLine, Territories, runs

PAPER_SIZES = {"a4": (210 * mm, 297 * mm), "a3": (297 * mm, 420 * mm)}
PAGE_MARGIN = 8 * mm
LEGEND_HEIGHT = 27 * mm
LEGEND_ROW = 3.6 * mm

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
# Terrain can leave crumbs of a circle that nobody could read.
SHORTEST_ARC_MM = 2

# Along a line shared by two sites, from the lowest altitude to the highest. Each is darker than the one before,
# so that the order also shows without colours.
LINE_COLOURS = tuple(HexColor(code) for code in ("#FFF3A0", "#FFC928", "#F98A1B", "#D14A12", "#8C2207", "#3F0D02"))
LINE_WIDTH = 2.3
SCALE_STEPS = (10, 20, 50, 100, 200, 300, 400, 500, 1000, 2000, 3000, 5000)
# Lines that meet do not end at the very same point, because each is measured in whole millimetres.
SAME_PLACE_MM = 3
# Two points closer than this say nearly the same, and crowd the map.
POINT_SPACING_MM = 12
# The end of a line is written only when it says more than the lowest point does.
LEAST_RISE_M = 30
POINT_RADIUS = 2.6
POINT_GAP = 5

# Circles are cut at one of their points, so these are close together: 0.35 mm for 20 km at 1:250 000.
POINTS_PER_DEGREE = 4
CIRCLE_POINTS = 360 * POINTS_PER_DEGREE

TEXTS = {
    "fr": {
        "title": "Carte de finesse",
        "ratio": "finesse",
        "altitude": "Altitude minimale sur chaque cercle, en {unit} (QNH) :",
        "between": "Entre deux cercles, lire le cercle extérieur.",
        "line": "Pour changer de terrain, altitude en {unit} sur la ligne (finesse {ratio:g}), jusqu'à :",
        "switch": "Ligne colorée : à cet endroit, l'altitude de la couleur permet de rejoindre l'un ou l'autre "
        "des deux terrains. Points noirs : l'altitude à ce point précis, au plus bas et aux bouts de la ligne.",
        "whole": "toute la zone",
        "beyond": "Au-delà du dernier cercle visible, il faut plus haut.",
        "margin": "Marge de {margin:g} m au-dessus du terrain. Cercles à {radii} km.",
        "warning": "Les cercles ignorent le relief, le vent et les espaces aériens. "
        "Ne remplace pas la carte officielle en vigueur.",
        "warning with ground": "Les cercles ignorent le vent et les espaces aériens. "
        "Ne remplace pas la carte officielle en vigueur.",
        "ground": "Cercles coupés où un vol droit à cette altitude passerait à moins de {clearance:g} m du sol "
        "({file}). Pointillés : seulement pour les finesses écrites. Plus haut, un autre chemin peut exister.",
        "warning with airspace": "Les cercles ignorent le vent, et les espaces aériens au-dessus de leur altitude. "
        "Ne remplace pas la carte officielle en vigueur.",
        "airspace": "Cercles coupés aussi où ce vol entrerait dans un espace aérien autre que {allowed} "
        "({file}, QNH {qnh:g} hPa). Toutes les zones sont comptées actives.",
        "chart": "Fond : {credit}, {title}, en vigueur le {date:%d/%m/%Y}.",
        "placed": "Fond : {title}, positionné à la main. Vérifiez les cercles sur les terrains imprimés.",
        "sites": "Terrains : {sources}. Carte créée le {date:%d/%m/%Y}.",
    },
    "en": {
        "title": "Glide range map",
        "ratio": "glide ratio",
        "altitude": "Lowest altitude on each circle, in {unit} (QNH):",
        "between": "Between two circles, read the outer one.",
        "line": "To change field, altitude in {unit} on the line (glide ratio {ratio:g}), up to:",
        "switch": "Coloured line: from there, the altitude of the colour is enough to reach either field. "
        "Black dots: the altitude at that very dot, at the lowest point and the ends of the line.",
        "whole": "whole area",
        "beyond": "Beyond the last visible circle, more altitude is needed.",
        "margin": "Margin of {margin:g} m above the field. Circles at {radii} km.",
        "warning": "Circles ignore terrain, wind and airspace. This map does not replace the current official chart.",
        "warning with ground": "Circles ignore wind and airspace. "
        "This map does not replace the current official chart.",
        "ground": "Circles are cut where a straight glide from that altitude would pass within {clearance:g} m "
        "of the ground ({file}). Dotted: only for the glide ratios written. "
        "Another way may exist from higher up.",
        "warning with airspace": "Circles ignore wind, and the airspace above their altitude. "
        "This map does not replace the current official chart.",
        "airspace": "Circles are also cut where that glide would enter airspace other than {allowed} "
        "({file}, QNH {qnh:g} hPa). Every zone counts as active.",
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
    # Cuts the circles where the terrain blocks the glide.
    ground: Ground | None = None

    def __post_init__(self) -> None:
        if self.paper not in PAPER_SIZES:
            msg = Message("unknown paper size {paper!r}", paper=self.paper)
            raise ValueError(msg)
        if self.scale <= 0:
            msg = Message("the scale must be above zero")
            raise ValueError(msg)

    @property
    def airspace(self) -> Airspace | None:
        return self.ground.airspace if self.ground else None

    @property
    def writes_whole_area(self) -> bool:
        # One altitude for a whole area could be inside blocked airspace in a part of it.
        return self.whole_area and self.airspace is None


class Layout:
    """Where things go on the page. All page positions are in points from the bottom left."""

    def __init__(self, page: PageSettings, sheet: ChartSheet) -> None:
        short, long = PAPER_SIZES[page.paper]
        self.page_size = (long, short) if page.landscape else (short, long)
        self.left = self.bottom_of_legend = PAGE_MARGIN
        # The colours of the lines take one more row, and with them there is none left for the terrain.
        more_rows = (0 if page.overlap else 1 + (page.ground is not None)) + (page.airspace is not None)
        self.bottom = PAGE_MARGIN + LEGEND_HEIGHT + more_rows * LEGEND_ROW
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

    def hides(self, point: tuple[float, float]) -> bool:
        """Whether a level label covers a point."""
        return (
            abs(point[0] - self.x) <= self.width / 2 + LABEL_PADDING
            and abs(point[1] - self.y) <= self.height / 2 + LABEL_PADDING
        )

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
    limits = page.ground.limits(visible, settings, CIRCLE_POINTS) if page.ground else {}
    warnings += [
        Message("{site}: the terrain file does not cover all of its circles, so they are cut there", site=site.name)
        for site, limit in limits.items()
        if not limit.known
    ]
    contenders = {site: _contender(layout, site, limits.get(site)) for site in visible}
    territories = None if page.overlap else _share_ground(contenders.values(), settings)
    stretches = [] if territories is None else shared_stretches(layout, territories, settings)
    colours = LineColours.covering([altitude for stretch in stretches for altitude in stretch.altitudes], settings.unit)
    warnings += _draw_sites(canvas, layout, contenders, settings, page, territories, stretches, colours)
    _draw_legend(canvas, layout, sheet, sites, settings, page, colours)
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
    # Whether the ground blocks some of the glide ratios here, so that only the others are written.
    partial: bool = False

    @property
    def radius(self) -> float:
        return math.dist(self.points[0], self.centre)

    def is_whole(self, arc: Sequence[int]) -> bool:
        return len(arc) == len(self.points)

    def shows_in(self, layout: Layout) -> bool:
        return any(layout.contains(self.points[index]) for arc in self.arcs for index in arc)


@dataclass(frozen=True)
class Stretch:
    """A part of a shared line that shows on the map, as one point per millimetre of paper."""

    line: SharedLine
    points: Sequence[Point]
    # At the glide ratio of the line, with the margin, in metres.
    altitudes: Sequence[float]


@dataclass(frozen=True)
class LineColours:
    """One colour for each band of altitudes. A band is named by its top, which is enough in all of it."""

    tops: Sequence[int]

    @classmethod
    def covering(cls, altitudes_m: Sequence[float], unit: Unit) -> Self:
        if not altitudes_m:
            return cls(())
        lowest, highest = (printed_altitude(altitude, unit) for altitude in (min(altitudes_m), max(altitudes_m)))
        for step in SCALE_STEPS:
            first, last = math.ceil(lowest / step), math.ceil(highest / step)
            if last - first < len(LINE_COLOURS):
                break
        return cls([step * number for number in range(first, last + 1)])

    def shown(self) -> list[tuple[int, Color]]:
        # A short scale uses colours far apart.
        last = max(len(self.tops) - 1, 1)
        return [
            (top, LINE_COLOURS[round(number * (len(LINE_COLOURS) - 1) / last)]) for number, top in enumerate(self.tops)
        ]

    def colour_of(self, altitude: int) -> Color:
        return next(colour for top, colour in self.shown() if altitude <= top)


@dataclass(frozen=True)
class MarkedPoint:
    """A place on shared lines where the altitudes are written."""

    x: float
    y: float
    altitudes_m: dict[float, float]


def _draw_sites(  # noqa: PLR0913, PLR0917  what is on the map has no common owner
    canvas: Canvas,
    layout: Layout,
    contenders: Mapping[LandingSite, Contender | None],
    settings: GlideSettings,
    page: PageSettings,
    territories: Territories | None,
    stretches: Sequence[Stretch],
    colours: LineColours,
) -> list[Message]:
    frame = canvas.beginPath()
    frame.rect(layout.left, layout.bottom, layout.width, layout.height)
    canvas.saveState()
    canvas.clipPath(frame, stroke=0)

    rings = [
        ring
        for site, contender in contenders.items()
        for circle in circles_for(site, settings)
        for ring in _rings(
            layout, site, circle, contender.ground if contender else None, _owner(layout, territories, contender)
        )
    ]
    for colour, width in ((HALO, 3.2), (CIRCLE_COLOUR, 1.3)):
        canvas.setLineWidth(width)
        canvas.setStrokeColor(colour)
        for ring in rings:
            canvas.setDash([1.5, 2.5] if ring.partial else [])
            for arc in ring.arcs:
                _draw_line(canvas, [ring.points[index] for index in arc], closed=ring.is_whole(arc))
    canvas.setDash([])
    _draw_shared_lines(canvas, layout, stretches, colours, settings.unit)

    placer = LabelPlacer(layout)
    warnings = _draw_marks_and_names(canvas, placer, rings, contenders, territories, settings, page)
    marked = marked_points(layout, stretches, settings)
    # A circle has many places for its label, and these points only one.
    for point in marked:
        placer.take_mark(point.x, point.y)
    # Small circles have the fewest places for a label, so they choose first.
    warnings += [
        Message(
            "{site}: no room for the altitudes on the {radius:g} km circle",
            site=ring.site.name,
            radius=ring.circle.radius_km,
        )
        for ring in sorted(rings, key=lambda ring: ring.circle.radius_km)
        if not _draw_circle_labels(canvas, layout, placer, ring, settings)
    ]
    # Last, because the circles are needed on every map.
    _draw_marked_points(canvas, placer, marked, stretches, settings)
    canvas.restoreState()
    canvas.setStrokeColor(BLACK)
    canvas.setLineWidth(0.8)
    canvas.rect(layout.left, layout.bottom, layout.width, layout.height)
    return warnings


def _draw_marks_and_names(  # noqa: PLR0913, PLR0917  what is on the map has no common owner
    canvas: Canvas,
    placer: LabelPlacer,
    rings: Sequence[Ring],
    contenders: Mapping[LandingSite, Contender | None],
    territories: Territories | None,
    settings: GlideSettings,
    page: PageSettings,
) -> list[Message]:
    layout = placer.layout
    for site in contenders:
        _draw_site_mark(canvas, layout, site)
        placer.take_mark(*layout.from_geographic(site.lon, site.lat))
    warnings: list[Message] = []
    for site, contender in contenders.items():
        whole_area: list[Sequence[tuple[str, Color]]] = []
        own = [ring for ring in rings if ring.site == site]
        if contender is not None and contender.ground is not None and not own:
            warnings.append(_no_circles(site, contender.ground))
        elif territories is not None and contender is not None:
            extent = territories.extent_km(contender, lambda point: layout.contains(_from_plane(layout, point)))
            if extent is None:
                warnings.append(
                    Message("{site}: no circles, because sites nearby need less altitude everywhere", site=site.name)
                )
            elif page.writes_whole_area:
                around = next(circle for circle in circles_for(site, settings) if circle.radius_km >= extent)
                if not any(ring.circle.radius_km == around.radius_km and ring.shows_in(layout) for ring in own):
                    whole_area = [
                        _whole_area(around, settings, page.language, lowest_only=contender.ground is not None)
                    ]
        if not _draw_site_name(canvas, layout, placer, site, [_name_row(site, settings), *whole_area]):
            warnings.append(Message("{site}: no room for its name, which may cover another label", site=site.name))
    return warnings


def _no_circles(site: LandingSite, ground: Reach) -> Message:
    if ground.zones:
        # Named, so that the pilot can allow the ones that are open to them.
        zones = ", ".join(ground.zones)
        return Message("{site}: no circles. Blocked airspace close to it: {zones}", site=site.name, zones=zones)
    return Message("{site}: no circles, because of the terrain or of sites nearby that need less", site=site.name)


def _share_ground(contenders: Iterable[Contender | None], settings: GlideSettings) -> Territories:
    # The lowest glide ratio is the cautious one, and a line can only be right for one of them.
    lowest, *others = sorted(settings.glide_ratios)
    return Territories([one for one in contenders if one], lowest, max(settings.radii_km), others)


def _contender(layout: Layout, site: LandingSite, ground: Reach | None) -> Contender | None:
    if site.elevation_m is None:
        return None
    x, y = layout.from_geographic(site.lon, site.lat)
    # True north is up only in the middle of a projection.
    north_x, north_y = layout.from_geographic(site.lon, site.lat + 0.01)
    north = math.degrees(math.atan2(north_y - y, north_x - x))
    return Contender(*_to_plane(layout, (x, y)), site.elevation_m, ground, north)


def _owner(
    layout: Layout, territories: Territories | None, contender: Contender | None
) -> Callable[[tuple[float, float]], bool]:
    """Tells which points of the page belong to a site."""
    if territories is None or contender is None:
        return lambda _: True
    return lambda point: territories.owns(contender, _to_plane(layout, point))


def _to_plane(layout: Layout, point: tuple[float, float]) -> tuple[float, float]:
    """Page points to kilometres."""
    return point[0] * layout.metres_per_point / 1000, point[1] * layout.metres_per_point / 1000


def _from_plane(layout: Layout, point: tuple[float, float]) -> tuple[float, float]:
    return point[0] * 1000 / layout.metres_per_point, point[1] * 1000 / layout.metres_per_point


def _rings(
    layout: Layout,
    site: LandingSite,
    circle: Circle,
    ground: Reach | None,
    owns: Callable[[tuple[float, float]], bool],
) -> list[Ring]:
    """A circle, in several parts where the ground does not allow the same glide ratios everywhere."""
    outline = circle_outline(site, circle.radius_km, CIRCLE_POINTS)[:-1]
    points = [layout.from_geographic(lon, lat) for lon, lat in outline]
    centre = layout.from_geographic(site.lon, site.lat)
    owned = [owns(point) for point in points]
    if ground is None:
        return [Ring(site, circle, centre, points, runs(owned))]
    clear = [
        tuple(ratio for ratio in circle.altitudes if ground.limits_km[ratio][index] >= circle.radius_km - 1e-6)
        for index in range(len(points))
    ]
    shortest = SHORTEST_ARC_MM * mm * len(points) / (math.tau * math.dist(points[0], centre))
    rings = []
    for ratios in sorted(set(clear), key=len, reverse=True):
        arcs = runs([one == ratios and own for one, own in zip(clear, owned, strict=True)])
        arcs = [arc for arc in arcs if len(arc) >= shortest]
        if ratios and arcs:
            part = Circle(circle.radius_km, {ratio: circle.altitudes[ratio] for ratio in ratios})
            rings.append(Ring(site, part, centre, points, arcs, partial=len(ratios) < len(circle.altitudes)))
    return rings


def _whole_area(
    around: Circle, settings: GlideSettings, language: str, *, lowest_only: bool
) -> Sequence[tuple[str, Color]]:
    """Row of altitudes good for all of a site's ground, when the circle around that ground is not on the map.

    Without them, the last circle drawn would be read for the ground outside it, which is too low.
    The ground is shared at the lowest glide ratio: terrain can block the others in some of it.
    """
    lowest = min(around.altitudes)
    circle = Circle(around.radius_km, {lowest: around.altitudes[lowest]}) if lowest_only else around
    return [(f"{TEXTS[language]['whole']}:", BLACK), *_altitudes(circle, settings)]


def _altitudes(circle: Circle, settings: GlideSettings) -> list[tuple[str, Color]]:
    # Each glide ratio keeps its colour where terrain blocks another one.
    colours = dict(zip(settings.glide_ratios, RATIO_COLOURS, strict=False))
    return [(f"{ratio:g}: {altitude}", colours[ratio]) for ratio, altitude in circle.altitudes.items()]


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
    labels = _labels_beside(Label(rows, x, y), NAME_GAP)
    free = next((label for label in labels if placer.fits(label, own_mark=(x, y))), None)
    label = free or labels[0]
    label.draw(canvas)
    placer.take(label)
    return free is not None


def _labels_beside(label: Label, gap: float) -> list[Label]:
    """The label moved to each side of its point, best first."""
    aside, above = gap + label.width / 2, gap + label.height / 2
    places: list[tuple[float, float]] = [(aside, 0), (-aside, 0), (0, above), (0, -above)]
    places += [(side, level) for level in (above, -above) for side in (aside, -aside)]
    return [replace(label, x=label.x + right, y=label.y + up) for right, up in places]


def _draw_circle_labels(
    canvas: Canvas, layout: Layout, placer: LabelPlacer, ring: Ring, settings: GlideSettings
) -> bool:
    """Write the altitudes once on the circle. False when a circle that needs them has no room."""
    parts = _altitudes(ring.circle, settings)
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


def shared_stretches(layout: Layout, territories: Territories, settings: GlideSettings) -> list[Stretch]:
    return [
        Stretch(line, path, [settings.margin_m + line.needed_m(point, territories.glide_ratio) for point in path])
        for line in territories.lines()
        for path in paths_on_map(layout, line)
        if len(path) > 1
    ]


def _draw_shared_lines(
    canvas: Canvas, layout: Layout, stretches: Sequence[Stretch], colours: LineColours, unit: Unit
) -> None:
    """Colour each line by the altitude needed along it, on a dark edge that keeps it apart from the chart."""
    paths = [[_from_plane(layout, point) for point in stretch.points] for stretch in stretches]
    canvas.setLineJoin(1)
    for colour, width in ((HALO, LINE_WIDTH + 3), (BLACK, LINE_WIDTH + 1.2)):
        canvas.setStrokeColor(colour)
        canvas.setLineWidth(width)
        for path in paths:
            _draw_line(canvas, path)
    canvas.setLineWidth(LINE_WIDTH)
    for stretch, path in zip(stretches, paths, strict=True):
        # Each piece has the colour of its higher end.
        pieces = [colours.colour_of(printed_altitude(max(ends), unit)) for ends in pairwise(stretch.altitudes)]
        for colour, group in groupby(range(len(pieces)), key=pieces.__getitem__):
            piece = list(group)
            canvas.setStrokeColor(colour)
            _draw_line(canvas, path[piece[0] : piece[-1] + 2])
    canvas.setLineJoin(0)


def marked_points(layout: Layout, stretches: Sequence[Stretch], settings: GlideSettings) -> list[MarkedPoint]:
    """The lowest point of each line, and its ends, where it is highest. Lines that meet share one point."""
    millimetre = mm * layout.metres_per_point / 1000
    lowest: list[tuple[Stretch, int]] = []
    ends: list[tuple[Stretch, int]] = []
    for stretch in stretches:
        last = len(stretch.points) - 1
        low = stretch.altitudes.index(min(stretch.altitudes))
        # A line that only rises has its lowest point at the place where it meets others: that one is an end.
        if POINT_SPACING_MM <= low <= last - POINT_SPACING_MM:
            lowest.append((stretch, low))
            ends += [
                (stretch, end) for end in (0, last) if stretch.altitudes[end] - stretch.altitudes[low] >= LEAST_RISE_M
            ]
        else:
            ends += [(stretch, 0), (stretch, last)]
    ends.sort(key=lambda spot: spot[0].altitudes[spot[1]], reverse=True)
    groups: list[list[tuple[Stretch, int]]] = []
    for stretch, index in lowest + ends:
        place = stretch.points[index]
        apart = [math.dist(group[0][0].points[group[0][1]], place) / millimetre for group in groups]
        nearest = min(range(len(groups)), key=apart.__getitem__, default=None)
        if nearest is None or apart[nearest] >= POINT_SPACING_MM:
            groups.append([(stretch, index)])
        elif apart[nearest] <= SAME_PLACE_MM:
            groups[nearest].append((stretch, index))
    return [_marked_point(layout, group, settings) for group in groups]


def _marked_point(layout: Layout, group: Sequence[tuple[Stretch, int]], settings: GlideSettings) -> MarkedPoint:
    """One point for lines that meet, with altitudes good for all their sites and from all their ends."""
    places = [stretch.points[index] for stretch, index in group]
    return MarkedPoint(
        *_from_plane(layout, places[0]),
        {
            ratio: settings.margin_m
            + max(stretch.line.needed_m(place, ratio) for stretch, _ in group for place in places)
            for ratio in settings.glide_ratios
            # The line itself is only where the ground allows the lowest one.
            if ratio == min(settings.glide_ratios)
            or all(stretch.line.is_clear(place, ratio) for stretch, _ in group for place in places)
        },
    )


def _draw_marked_points(
    canvas: Canvas,
    placer: LabelPlacer,
    points: Sequence[MarkedPoint],
    stretches: Sequence[Stretch],
    settings: GlideSettings,
) -> None:
    layout = placer.layout
    along = [_from_plane(layout, point) for stretch in stretches for point in stretch.points]
    for point in points:
        rows = [
            [(f"{ratio:g}: {printed_altitude(altitude, settings.unit)}", colour)]
            for ratio, colour in zip(settings.glide_ratios, RATIO_COLOURS, strict=False)
            if (altitude := point.altitudes_m.get(ratio)) is not None
        ]
        label = Label(rows, point.x, point.y, framed=True)
        free = [place for place in _labels_beside(label, POINT_GAP) if placer.fits(place, own_mark=(point.x, point.y))]
        # Without its altitudes, the dot would mean nothing.
        if not free:
            continue
        best = min(free, key=lambda place: sum(place.hides(other) for other in along))
        best.draw(canvas)
        placer.take(best)
        canvas.setStrokeColor(white)
        canvas.setFillColor(BLACK)
        canvas.setLineWidth(0.8)
        canvas.circle(point.x, point.y, POINT_RADIUS, fill=1)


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


def _title(page: PageSettings) -> str:
    return " - ".join(filter(None, (TEXTS[page.language]["title"], page.centre.name)))


def _draw_legend(  # noqa: PLR0913, PLR0917  the legend explains everything on the map
    canvas: Canvas,
    layout: Layout,
    sheet: ChartSheet,
    sites: Sequence[LandingSite],
    settings: GlideSettings,
    page: PageSettings,
    colours: LineColours,
) -> None:
    ground, airspace = page.ground, page.airspace
    texts = TEXTS[page.language]
    left, top = layout.left, layout.bottom - 5 * mm
    line = LEGEND_ROW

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
    shared = ""
    if not page.overlap:
        # Ground can be left outside the last circle that shows, and its altitude is too low there.
        if not page.writes_whole_area:
            reading.append(texts["beyond"])
        shared = texts["switch"]
        title = texts["line"].format(unit=settings.unit.symbol, ratio=min(settings.glide_ratios))
        _draw_line_colours(canvas, left, top - 2 * line, title, colours)
    chart = texts["chart" if sheet.valid_from else "placed"].format(
        credit=sheet.credit, title=sheet.title, date=sheet.valid_from
    )
    sources = ", ".join(sorted({site.source for site in sites if site.source}))
    for number, (font, text) in enumerate(
        (
            ("Helvetica", " ".join(reading)),
            *([("Helvetica", shared)] if shared else []),
            *(
                [("Helvetica", texts["ground"].format(clearance=ground.clearance_m, file=ground.name))]
                if ground
                else []
            ),
            *([("Helvetica", _airspace_text(airspace, texts["airspace"]))] if airspace else []),
            (FONT, texts["warning with airspace" if airspace else "warning with ground" if ground else "warning"]),
            ("Helvetica", chart),
            ("Helvetica", texts["sites"].format(sources=sources, date=page.created)),
        ),
        start=2 if page.overlap else 3,
    ):
        size = 8 * min(1, layout.width / stringWidth(text, font, 8))
        canvas.setFont(font, size)
        canvas.drawString(left, top - number * line, text)


def _airspace_text(airspace: Airspace, text: str) -> str:
    allowed = [*(group for group in GROUPS if group in airspace.allowed), *sorted(airspace.allowed_zones)]
    return text.format(allowed=", ".join(allowed) or "-", file=airspace.name, qnh=airspace.qnh_hpa)


def _draw_line_colours(canvas: Canvas, x: float, y: float, title: str, colours: LineColours) -> None:
    canvas.setFont(FONT, 8)
    canvas.drawString(x, y, title)
    x += stringWidth(title, FONT, 8) + 6
    canvas.setStrokeColor(BLACK)
    canvas.setLineWidth(0.6)
    for top, colour in colours.shown():
        canvas.setFillColor(colour)
        canvas.rect(x, y - 0.5, 16, LINE_WIDTH * 2.4, fill=1)
        canvas.setFillColor(BLACK)
        text = str(top)
        canvas.drawString(x + 19, y, text)
        x += 19 + stringWidth(text, FONT, 8) + 8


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
