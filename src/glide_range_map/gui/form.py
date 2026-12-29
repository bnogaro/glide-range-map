"""What the page asks for, and how it becomes a map."""

import math
from dataclasses import asdict, dataclass, field, fields, replace
from datetime import UTC, datetime
from pathlib import Path
from typing import Self

from glide_range_map.airspace import ALLOWED, CLASSES, Airspace
from glide_range_map.charts import ChartSheet
from glide_range_map.glide import GlideSettings, Unit, spaced_radii
from glide_range_map.messages import Message
from glide_range_map.render import PAPER_SIZES, TEXTS, PageSettings, Place
from glide_range_map.sites import LandingSite, SiteFileError, SiteKind, add_sites, read_sites
from glide_range_map.terrain import CLEARANCE_M, Ground

from . import library

SCALES = (250_000, 500_000)
SPACINGS_KM = (2.5, 5, 10)
# Beyond this, a typing mistake would only make the computer draw thousands of circles.
LARGEST_KM = 200
# Restricted and prohibited areas can only be allowed one by one.
OFFERED_GROUPS = (*CLASSES, "RMZ", "TMZ", "ASRA", "GSEC", "Q")


@dataclass
class Form:
    """The settings of a map, as simple values that can be saved to a file."""

    language: str = "fr"
    chart: str = ""
    site_files: list[str] = field(default_factory=list)
    # An XCSoar map file, or nothing to ignore the terrain.
    terrain: str = ""
    clearance_m: float | None = CLEARANCE_M
    # An OpenAir file, or nothing to ignore the airspace.
    airspace: str = ""
    allowed: list[str] = field(default_factory=lambda: list(ALLOWED))
    allowed_zones: list[str] = field(default_factory=list)
    qnh_hpa: float | None = 1013
    # A site, by its key, or a point clicked on the map: longitude and latitude. Neither means the first site.
    centre_site: str = ""
    centre_point: list[float] = field(default_factory=list)
    paper: str = "a3"
    landscape: bool = True
    scale: int = 250_000
    # 0 means the radii are typed one by one.
    spacing_km: float = 5
    largest_km: float | None = 20
    radii: list[str] = field(default_factory=list)
    glide_ratios: list[float | None] = field(default_factory=lambda: [10, 20, None])
    margin_m: float | None = 300
    feet: bool = False
    overlap: bool = True
    whole_area: bool = False
    kinds: list[int] = field(default_factory=lambda: [kind.value for kind in SiteKind])
    # Either all sites but the hidden ones are drawn, or only the shown ones, wherever the map moves.
    all_sites: bool = True
    hidden: list[str] = field(default_factory=list)
    shown: list[str] = field(default_factory=list)
    # Typed for sites whose file gives no elevation.
    elevations_m: dict[str, float] = field(default_factory=dict)

    def save(self) -> dict[str, object]:
        return asdict(self)

    @classmethod
    def load(cls, data: object) -> Self:
        """Read saved settings. Anything unexpected is refused, rather than drawn into a wrong map."""
        form = cls()
        problem = Message("this is not a settings file")
        if not isinstance(data, dict) or not data.keys() <= {f.name for f in fields(cls)}:
            raise ValueError(problem)
        for name, value in data.items():
            emptied = value is None and name in {"largest_km", "margin_m", "clearance_m", "qnh_hpa"}
            if not (emptied or _same_type(value, getattr(form, name))):
                raise ValueError(problem)
            setattr(form, name, value)
        if not form._is_valid():
            raise ValueError(problem)
        return form

    def _is_valid(self) -> bool:
        numbers = [*self.centre_point, *self.glide_ratios, *self.elevations_m.values()]
        numbers += [self.margin_m, self.largest_km, self.clearance_m, self.qnh_hpa]
        return (
            self.language in TEXTS
            and self.paper in PAPER_SIZES
            and self.scale in SCALES
            and self.spacing_km in {0, *SPACINGS_KM}
            and len(self.centre_point) in {0, 2}
            and len(self.glide_ratios) == len(Form().glide_ratios)
            and all(n is None or (_is_number(n) and math.isfinite(n)) for n in numbers)
            and None not in {*self.centre_point, *self.elevations_m.values()}
            and all(kind in list(SiteKind) for kind in self.kinds)
            and all(group in OFFERED_GROUPS for group in self.allowed)
            and all(
                isinstance(text, str)
                for text in (*self.site_files, *self.radii, *self.hidden, *self.shown, *self.allowed_zones)
            )
        )

    def glide_settings(self) -> GlideSettings:
        typed = [_radius(text) for text in self.radii] if not self.spacing_km else []
        if max([self.largest_km or 0] if self.spacing_km else typed, default=0) > LARGEST_KM:
            raise ValueError(Message("a circle cannot be larger than {largest} km", largest=LARGEST_KM))
        radii = spaced_radii(self.spacing_km, self.largest_km or 0) if self.spacing_km else tuple(sorted(set(typed)))
        if self.margin_m is None:
            raise ValueError(Message("the margin is missing"))
        return GlideSettings(
            radii_km=radii,
            glide_ratios=tuple(dict.fromkeys(ratio for ratio in self.glide_ratios if ratio is not None)),
            margin_m=self.margin_m,
            unit=Unit.FEET if self.feet else Unit.METRES,
        )

    def ground(self) -> Ground | None:
        if not self.terrain:
            if self.airspace:
                raise ValueError(Message("the airspace needs the terrain too: add an XCSoar map (XCM)"))
            return None
        if self.clearance_m is None:
            raise ValueError(Message("the clearance above the ground is missing"))
        return Ground(_kept(self.terrain), self.clearance_m, self._airspace())

    def _airspace(self) -> Airspace | None:
        if not self.airspace:
            return None
        if self.qnh_hpa is None:
            raise ValueError(Message("the pressure is missing"))
        return Airspace(_kept(self.airspace), frozenset(self.allowed), frozenset(self.allowed_zones), self.qnh_hpa)

    def page_settings(self, centre: LandingSite | Place) -> PageSettings:
        return PageSettings(
            centre=centre,
            created=datetime.now(UTC).astimezone().date(),
            paper=self.paper,
            landscape=self.landscape,
            scale=self.scale,
            language=self.language,
            overlap=self.overlap,
            whole_area=self.whole_area and not self.overlap,
            ground=self.ground(),
        )

    def centre(self, sites: list[LandingSite], sheet: ChartSheet) -> LandingSite | Place:
        if self.centre_point:
            lon, lat = self.centre_point
            return Place(lon, lat)
        chosen = next((site for site in sites if key(site) == self.centre_site), None)
        # A file for all of France starts with a site far from the chart.
        return chosen or next((site for site in sites if sheet.shows(site.lon, site.lat)), sites[0])

    def drawn(self, site: LandingSite) -> bool:
        return site.kind in self.kinds and self.is_on(key(site))

    def is_on(self, site: str) -> bool:
        return site not in self.hidden if self.all_sites else site in self.shown

    def switch(self, site: str, *, on: bool) -> None:
        listed, listing = (self.hidden, not on) if self.all_sites else (self.shown, on)
        if listing and site not in listed:
            listed.append(site)
        elif not listing and site in listed:
            listed.remove(site)

    def switch_all(self, *, on: bool) -> None:
        self.all_sites, self.hidden, self.shown = on, [], []


def _kept(name: str) -> Path:
    """An added file. Never a map without it: circles that suddenly ignore it would look just as right."""
    path = library.file_path(name)
    if not path.exists():
        raise ValueError(Message("{file}: this file is missing, add it again", file=name))
    return path


def key(site: LandingSite) -> str:
    """Names a site in saved settings. The position is part of it, because names repeat."""
    return f"{site.name} ({site.lat:.4f}, {site.lon:.4f})"


def load_sites(names: list[str], elevations_m: dict[str, float]) -> tuple[list[LandingSite], list[Message]]:
    """Read and merge the site files. A file that cannot be used becomes a warning, and the others still count."""
    sites: list[LandingSite] = []
    warnings: list[Message] = []
    for name in names:
        try:
            loaded = read_sites(library.file_path(name))
        except FileNotFoundError:
            warnings.append(Message("{file}: this file is missing, add it again", file=name))
            continue
        except SiteFileError as error:
            warnings.append(problem(error))
            continue
        if not loaded.sites:
            warnings.append(Message("{file}: no landing site found", file=name))
        if loaded.skipped:
            count = len(loaded.skipped)
            warnings.append(Message("{file}: lines that could not be read: {count}", file=name, count=count))
        sites, differing = add_sites(sites, loaded.sites)
        warnings += differing
    # A typed elevation never replaces one that a file gives.
    return [
        replace(site, elevation_m=elevations_m.get(key(site))) if site.elevation_m is None else site for site in sites
    ], warnings


def problem(error: Exception) -> Message:
    """The reason an error gives, ready to be translated when it is one of ours."""
    reason = error.args[0] if error.args else ""
    return reason if isinstance(reason, Message) else Message("{reason}", reason=error)


def _radius(text: str) -> float:
    try:
        return float(text.replace(",", "."))
    except ValueError:
        raise ValueError(Message("every radius must be a number")) from None


def _is_number(value: object) -> bool:
    return isinstance(value, int | float) and not isinstance(value, bool)


def _same_type(value: object, default: object) -> bool:
    if _is_number(default):
        return _is_number(value)
    return type(value) is type(default)
