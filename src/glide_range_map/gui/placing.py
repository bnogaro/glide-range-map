"""The steps to place an unknown chart: find a few airfields on it, and click on each of them."""

from __future__ import annotations

from functools import partial
from typing import TYPE_CHECKING

from nicegui import run, ui
from PIL.Image import Resampling, Transform

from glide_range_map.messages import Message
from glide_range_map.placement import (
    MIN_POINTS,
    TOLERANCE_MM,
    ControlPoint,
    Placement,
    extract_page,
    page_sizes,
    parse_degrees,
    place,
)

from . import library
from .form import key, problem
from .preview import render_page

if TYPE_CHECKING:
    from collections.abc import Callable
    from pathlib import Path

    from nicegui.events import MouseEventArguments
    from PIL.Image import Image

    from glide_range_map.sites import LandingSite

# The overview is for finding an airfield, the detail for clicking exactly on it.
OVERVIEW_PIXELS = 3000
DETAIL_POINTS = 120
DETAIL_PIXELS = 720


class Placing:
    """One chart being placed. `done` is called with the name of the kept chart, or None when cancelled."""

    def __init__(
        self,
        source: Path,
        folder: Path,
        sites: Callable[[], list[LandingSite]],
        say: Callable[..., str],
        done: Callable[[str | None], None],
    ) -> None:
        self.source, self.folder, self.sites, self.say, self.done = source, folder, sites, say, done
        self.sizes = page_sizes(source)
        # Usually the largest page. On a two-sided chart, the first side is the cover and the key.
        self.page = max(range(len(self.sizes)), key=lambda n: (round(self.sizes[n][0] * self.sizes[n][1]), n))
        self.title = source.stem.replace("_", " ")
        self.points: list[ControlPoint] = []
        self.picture: Image | None = None
        self.overview: Path | None = None
        self.pictures = 0
        self.zoom = 1
        # What the next click is: its name, longitude and latitude.
        self.target: tuple[str, float, float] | None = None
        self.latitude = self.longitude = ""
        self.saving = False

    @property
    def size(self) -> tuple[float, float]:
        return self.sizes[self.page]

    @property
    def placement(self) -> Placement | None:
        return place(self.points, *self.size)

    def build(self) -> None:
        with ui.row().classes("w-full items-center"):
            ui.label(self.say("Place the chart")).classes("text-lg font-bold")
            ui.space()
            ui.button(self.say("Cancel"), on_click=lambda: self.done(None)).props("flat no-caps").mark("place-cancel")
        ui.label(
            self.say(
                "This chart is new here. Show at least {count} places on it, far from each other.", count=MIN_POINTS
            )
        ).classes("text-sm")
        ui.label(self.say("Choose a site, click near it on the chart, then click exactly on its symbol.")).classes(
            "text-sm"
        )
        with ui.row().classes("w-full items-center"):
            ui.input(self.say("Name of the chart, with its edition")).classes("grow").bind_value(self, "title").mark(
                "place-title"
            )
            if len(self.sizes) > 1:
                pages = {n: self.say("Page {number}", number=n + 1) for n in range(len(self.sizes))}
                ui.select(pages, value=self.page, on_change=lambda e: self.turn_to(e.value)).mark("place-page")
        self.choice()
        self.progress()
        self.chart()
        if self.overview is None:
            ui.timer(0, self.load, once=True)

    async def turn_to(self, page: int) -> None:
        self.page, self.points, self.target, self.overview = page, [], None, None
        self.refresh()
        self.chart.refresh()
        await self.load()

    async def load(self) -> None:
        page = self.page
        picture = await run.io_bound(render_page, self.source, page)
        if page != self.page:  # another one was chosen meanwhile
            return
        self.picture = picture
        small = picture.copy()
        small.thumbnail((OVERVIEW_PIXELS, OVERVIEW_PIXELS))
        self.overview = self._keep(small)
        self.chart.refresh()

    def _keep(self, picture: Image) -> Path:
        # A new name each time, so that the browser never shows an older picture.
        self.pictures += 1
        path = self.folder / f"place-{self.pictures}.jpg"
        picture.convert("RGB").save(path, quality=88)
        return path

    def refresh(self) -> None:
        self.choice.refresh()
        self.progress.refresh()

    # What to click next

    @ui.refreshable_method
    def choice(self) -> None:
        names = {key(site): site.name for site in self._candidates()}
        if not self.sites():
            ui.label(self.say("Add a site file to choose places by name.")).classes("text-orange-900")
        with ui.row().classes("w-full items-end"):
            ui.select(
                names,
                label=self.say("Site to find on the chart"),
                with_input=True,
                on_change=lambda e: self.aim_at_site(e.value),
            ).classes("grow min-w-48").mark("place-site")
            ui.label(self.say("or a point of the grid:")).classes("text-sm")
            for name, label in (("latitude", "Latitude"), ("longitude", "Longitude")):
                ui.input(self.say(label), placeholder="43°30'").classes("w-24").bind_value(self, name).mark(name)
            ui.button(self.say("Use this point"), on_click=self.aim_at_position).props("outline no-caps").mark(
                "place-grid"
            )
        if self.target:
            ui.label(self.say("Now click near {name} on the chart.", name=self.target[0])).classes("text-primary").mark(
                "place-now"
            )

    def _candidates(self) -> list[LandingSite]:
        """Sites not clicked yet. Once the chart is roughly placed, only those on it."""
        used = {(p.lon, p.lat) for p in self.points}
        sites = [site for site in self.sites() if (site.lon, site.lat) not in used]
        placement = self.placement
        if placement:
            sheet = placement.sheet("", *self.size)
            sites = [site for site in sites if sheet.shows(site.lon, site.lat)]
        return sorted(sites, key=lambda site: site.name)

    def aim_at_site(self, chosen: str | None) -> None:
        site = next((site for site in self.sites() if key(site) == chosen), None)
        if site:
            self.aim(site.name, site.lon, site.lat)

    def aim_at_position(self) -> None:
        try:
            lat, lon = parse_degrees(self.latitude, 90), parse_degrees(self.longitude, 180)
        except ValueError as error:
            ui.notify(self.say(problem(error)), type="negative")
            return
        self.aim(f"{self.latitude} {self.longitude}", lon, lat)

    def aim(self, name: str, lon: float, lat: float) -> None:
        self.target = (name, lon, lat)
        self.choice.refresh()
        placement = self.placement
        if placement is None:
            return
        # Two points are enough to know roughly where the next one is.
        sheet = placement.sheet("", *self.size)
        if sheet.shows(lon, lat):
            self.zoom_in(*sheet.to_page(*sheet.transformer().transform(lon, lat)))
        else:
            ui.notify(self.say("{name} should be outside this chart", name=name), type="warning")

    # The chart

    @ui.refreshable_method
    def chart(self) -> None:
        if self.overview is None or self.picture is None:
            with ui.row().classes("items-center"):
                ui.spinner()
                ui.label(self.say("Reading the chart…"))
            return
        ui.toggle({1: "x1", 2: "x2", 3: "x3"}, on_change=self.chart.refresh, value=self.zoom).props("dense no-caps")
        with ui.element("div").classes("w-full max-h-[75vh] overflow-auto border"):
            image = ui.interactive_image(self.overview, on_mouse=self.clicked, cross=True)
        image.style(f"width: {self.zoom * 100}%; max-width: none").mark("place-chart")
        self.marks(image)

    def marks(self, image: ui.interactive_image) -> None:
        per_point = self.overview_scale
        image.content = "".join(
            f'<circle cx="{p.x * per_point:.1f}" cy="{p.y * per_point:.1f}" r="14" fill="none" stroke="#B0009A" '
            'stroke-width="5"/>'
            for p in self.points
        )

    @property
    def overview_scale(self) -> float:
        """Pixels of the overview per point of the page."""
        width, height = self.size
        return min(OVERVIEW_PIXELS, max(self.picture.size) if self.picture else 1) / max(width, height)

    def clicked(self, e: MouseEventArguments) -> None:
        if self.target is None:
            ui.notify(self.say("Choose a site first"), type="warning")
            return
        self.zoom_in(e.image_x / self.overview_scale, e.image_y / self.overview_scale)

    def zoom_in(self, x: float, y: float) -> None:
        """Show the surroundings of a point of the page, much larger, to click exactly on the symbol."""
        if self.picture is None or self.target is None:
            return
        left, top = x - DETAIL_POINTS / 2, y - DETAIL_POINTS / 2
        scale = self.picture.width / self.size[0]
        box = [value * scale for value in (left, top, left + DETAIL_POINTS, top + DETAIL_POINTS)]
        detail = self.picture.transform((DETAIL_PIXELS, DETAIL_PIXELS), Transform.EXTENT, box, Resampling.BICUBIC)
        with ui.dialog(value=True) as dialog, ui.card().classes("max-w-none"):
            ui.label(self.say("Click exactly on the middle of the symbol of {name}.", name=self.target[0]))
            ui.interactive_image(
                self._keep(detail), on_mouse=partial(self.found, dialog, left, top), cross="#B0009A"
            ).style(f"width: min({DETAIL_PIXELS}px, 80vh)").mark("place-detail")
            ui.button(self.say("It is not here"), on_click=dialog.close).props("flat no-caps").mark("place-not-here")
        dialog.on("hide", dialog.delete)

    def found(self, dialog: ui.dialog, left: float, top: float, e: MouseEventArguments) -> None:
        if self.target is None:  # a double click
            return
        per_pixel = DETAIL_POINTS / DETAIL_PIXELS
        self.points.append(ControlPoint(*self.target, left + e.image_x * per_pixel, top + e.image_y * per_pixel))
        self.target = None
        dialog.close()
        self.refresh()
        self.chart.refresh()

    # How good it is

    @ui.refreshable_method
    def progress(self) -> None:
        placement = self.placement
        errors = placement.errors_mm if placement else [None] * len(self.points)
        for point, error in zip(self.points, errors, strict=True):
            with ui.row().classes("items-center gap-2"):
                ui.label(point.name).classes("text-sm")
                if error is not None:
                    wrong = error > TOLERANCE_MM
                    ui.label(self.say("{error} mm off", error=f"{error:.1f}")).classes(
                        "text-sm " + ("text-negative" if wrong else "text-positive")
                    )
                remove = ui.button(icon="close", on_click=lambda point=point: self.forget(point))
                remove.props("flat dense round size=sm").props["aria-label"] = self.say(
                    "Remove {name}", name=point.name
                )
                remove.mark(f"place-remove-{point.name}")
        if placement:
            scale = f"{placement.printed_scale(self.points):,.0f}".replace(",", " ")
            ui.label(self.say("Scale found: 1:{scale}. Compare it with the one printed on the chart.", scale=scale))
        trouble = (
            placement.problem()
            if placement
            else Message("points still needed: {count}", count=MIN_POINTS - len(self.points))
        )
        if trouble:
            ui.label(self.say(trouble)).classes("text-orange-900").mark("place-problem")
        else:
            use = ui.button(self.say("Use this chart"), icon="check", on_click=self.finish)
            use.props("unelevated no-caps").mark("place-use")
            use.bind_enabled_from(self, "saving", backward=lambda saving: not saving)

    def forget(self, point: ControlPoint) -> None:
        self.points.remove(point)
        self.refresh()
        self.chart.refresh()

    async def finish(self) -> None:
        placement = self.placement
        if placement is None or placement.problem():
            return
        self.saving = True
        name = f"{self.source.stem}.pdf"
        sheet = placement.sheet(self.title.strip() or self.source.stem, *self.size)
        try:
            await run.io_bound(extract_page, self.source, self.page, self.folder / "page.pdf")
            await run.io_bound(library.keep_placed, self.folder / "page.pdf", name, sheet, self.points)
        finally:
            self.saving = False
        self.done(name)
