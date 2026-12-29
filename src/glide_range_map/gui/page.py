"""The page: settings on the left, the map as it will print on the right.

The settings are plain values bound to a Form. A timer notices when they change, and draws the map again once they
have stood still for a moment.
"""

from __future__ import annotations

import json
import operator
import re
import shutil
import tempfile
import time
from copy import deepcopy
from pathlib import Path
from typing import TYPE_CHECKING

from nicegui import run, ui

from glide_range_map.airspace import CLASSES, read_airspace
from glide_range_map.charts import UnknownChartError, identify_chart
from glide_range_map.messages import Message
from glide_range_map.render import PAPER_SIZES, TEXTS, Place
from glide_range_map.sites import LandingSite, SiteKind, read_sites
from glide_range_map.terrain import check_terrain

from . import library
from .form import LARGEST_KM, OFFERED_GROUPS, SCALES, SPACINGS_KM, Form, key, problem
from .placing import Placing
from .preview import Outcome, draw, known_chart
from .words import translate

if TYPE_CHECKING:
    from collections.abc import Callable

    from nicegui.events import MouseEventArguments, UploadEventArguments

WATCH_S = 0.25
SETTLE_S = 0.6
KIND_NAMES = {
    SiteKind.GLIDING_AIRFIELD: "Gliding airfields",
    SiteKind.GRASS_AIRFIELD: "Grass airfields",
    SiteKind.PAVED_AIRFIELD: "Paved airfields",
    SiteKind.OUTLANDING: "Outlanding fields",
}
GROUP_NAMES = {
    **dict.fromkeys(CLASSES, "Class {letter}"),
    "RMZ": "RMZ (radio)",
    "TMZ": "TMZ (transponder)",
    "ASRA": "Parachuting and aerobatics",
    "GSEC": "Glider sectors (club agreement)",
    "Q": "Danger areas (D)",
}


async def page() -> None:
    """One window. Everything it shows belongs to it, so two tabs do not disturb each other."""
    window = Window(await run.io_bound(_last_form))
    window.build()


def _zone_names(file: str) -> list[str]:
    try:
        return [zone.name for zone in read_airspace(library.file_path(file))]
    except (OSError, ValueError):  # the map says what is wrong with the file
        return []


def _last_form() -> Form:
    try:
        return Form.load(library.read_last() or {})
    except ValueError:  # written by another version
        return Form()


class Window:
    def __init__(self, form: Form) -> None:
        self.form = form
        self.outcome = Outcome([], [])
        self.error: Message | None = None
        self.placing: Placing | None = None
        self.busy = False
        self.drawings = 0
        # The settings last looked at and since when, and those the map was drawn with.
        self.seen, self.since, self.drawn = "", 0.0, ""
        self.zoom = 1
        # Removed with the window, or when the program ends.
        temporary = tempfile.TemporaryDirectory(prefix="glide-range-map-", ignore_cleanup_errors=True)
        self.folder = Path(temporary.name)
        ui.context.client.on_delete(temporary.cleanup)

    def say(self, text: str, **values: object) -> str:
        return translate(text, self.form.language, **values)

    def build(self) -> None:
        # Files leave the upload box at once and are listed under it, so its own list would stay empty.
        ui.add_css(".q-uploader__list, .q-uploader__subtitle { display: none }")
        self.content()
        ui.timer(WATCH_S, self.watch)

    @ui.refreshable_method
    def content(self) -> None:
        """All that depends on the language, or on another form being opened."""
        ui.page_title(self.say("Glide range map"))
        with ui.row().classes("w-full items-center"):
            ui.label(self.say("Glide range map")).classes("text-xl font-bold")
            ui.space()
            languages = ui.toggle(list(TEXTS), value=self.form.language, on_change=lambda e: self.speak(e.value))
            languages.props("dense").mark("language")
        with ui.element("div").classes("w-full grid grid-cols-1 lg:grid-cols-[24rem_1fr] items-start gap-4"):
            with ui.column().classes("w-full min-w-0 gap-3"):
                self._files_card()
                self._map_card()
                self._circles_card()
                self.airspace_card()
                with self._card("Sites"):
                    self.sites_list()
            with ui.column().classes("w-full min-w-0 gap-2 lg:sticky lg:top-2"):
                self.right()

    def speak(self, language: str) -> None:
        self.form.language = language
        self.content.refresh()

    def _card(self, title: str) -> ui.card:
        card = ui.card().classes("w-full gap-2")
        with card:
            ui.label(self.say(title)).classes("font-bold")
        return card

    # Files

    def _files_card(self) -> None:
        with self._card("Files"):
            self._upload("Choose the chart (PDF)", ".pdf", self.add_chart, "chart")
            self._upload("Add site files (CUP or CUPX)", ".cup,.cupx", self.add_sites, "sites", multiple=True)
            self._upload("Add the terrain (XCSoar map, XCM)", ".xcm", self.add_terrain, "terrain")
            self._upload("Add the airspace (OpenAir, TXT)", ".txt,.air", self.add_airspace, "airspace")
            self.files_list()
            with ui.row().classes("w-full"):
                ui.button(self.say("Save the settings"), icon="save", on_click=self.save_settings).props(
                    "flat dense no-caps"
                ).mark("save")
            self._upload("Open settings", ".json", self.open_settings, "settings")

    @ui.refreshable_method
    def files_list(self) -> None:
        """Apart from the upload boxes: rebuilding those would lose the files still on their way."""
        if self.form.chart:
            ui.label(self.say("Chart: {name}", name=self.form.chart)).classes("text-sm break-all").mark("chart-name")
        for name in self.form.site_files:
            self._file_row(name, name, self.remove_sites)
        if self.form.terrain:
            self._file_row(self.form.terrain, self.say("Terrain: {name}", name=self.form.terrain), self.remove_terrain)
        if self.form.airspace:
            text = self.say("Airspace: {name}", name=self.form.airspace)
            self._file_row(self.form.airspace, text, self.remove_airspace)

    def _file_row(self, name: str, text: str, remove_file: Callable[[str], None]) -> None:
        with ui.row().classes("w-full items-center no-wrap"):
            ui.label(text).classes("text-sm break-all grow")
            remove = ui.button(icon="close", on_click=lambda: remove_file(name))
            remove.props("flat dense round size=sm").props["aria-label"] = self.say("Remove {name}", name=name)
            remove.mark(f"remove-{name}")

    def _upload(
        self, label: str, accept: str, handler: Callable[..., object], marker: str, *, multiple: bool = False
    ) -> None:
        upload = ui.upload(label=self.say(label), auto_upload=True, multiple=multiple, on_upload=handler)
        upload.on("uploaded", upload.reset)
        upload.props(f'accept="{accept}" flat bordered').classes("w-full").mark(marker)

    async def add_chart(self, e: UploadEventArguments) -> None:
        arrived = await self._arrive(e)
        try:
            await run.io_bound(identify_chart, arrived)
        except UnknownChartError:
            await self.start_placing(arrived)
            return
        self.use_chart(await self._store(arrived))

    async def start_placing(self, chart: Path) -> None:
        try:
            self.placing = await run.io_bound(
                Placing, chart, self.folder, lambda: self.outcome.sites, self.say, self.use_chart
            )
        except ValueError as error:
            ui.notify(self.say(problem(error)), type="negative", multi_line=True)
            return
        self.right.refresh()

    def use_chart(self, name: str | None) -> None:
        """Draw on this chart from now on, or go on with the one before when there is no name."""
        self.placing = None
        if name:
            self.form.chart = name
            self.drawn = ""  # the same name may hold another chart
            sheet = known_chart(name)
            chosen = next((site for site in self.outcome.sites if key(site) == self.form.centre_site), None)
            point = self.form.centre_point or ([chosen.lon, chosen.lat] if chosen else [])
            if point and not sheet.shows(*point):
                self.form.centre_site, self.form.centre_point = "", []
            self.files_list.refresh()
        self.right.refresh()

    async def add_sites(self, e: UploadEventArguments) -> None:
        name = await self._keep(e, _read_landing_sites)
        if name:
            if name not in self.form.site_files:
                self.form.site_files.append(name)
            self.drawn = ""  # the same name may hold newer sites
            self.files_list.refresh()

    async def add_terrain(self, e: UploadEventArguments) -> None:
        name = await self._keep(e, check_terrain)
        if name:
            self.form.terrain = name
            self.drawn = ""  # the same name may hold another terrain
            self.files_list.refresh()

    def remove_terrain(self, _: str) -> None:
        self.form.terrain = ""
        self.files_list.refresh()

    async def add_airspace(self, e: UploadEventArguments) -> None:
        name = await self._keep(e, read_airspace)
        if name:
            self.form.airspace = name
            self.drawn = ""  # the same name may hold newer zones
            self.files_list.refresh()
            self.airspace_card.refresh()

    def remove_airspace(self, _: str) -> None:
        self.form.airspace = ""
        self.files_list.refresh()
        self.airspace_card.refresh()

    async def _keep(self, e: UploadEventArguments, check: Callable[[Path], object]) -> str | None:
        """Keep an added file for next time, once it has proved usable."""
        arrived = await self._arrive(e)
        try:
            await run.io_bound(check, arrived)
        except ValueError as error:
            ui.notify(self.say(problem(error)), type="negative", multi_line=True)
            return None
        return await self._store(arrived)

    async def _arrive(self, e: UploadEventArguments) -> Path:
        arrived = self.folder / "added" / library.file_path(e.file.name).name
        await e.file.save(arrived)
        return arrived

    @staticmethod
    async def _store(arrived: Path) -> str:
        target = library.file_path(arrived.name)
        target.parent.mkdir(parents=True, exist_ok=True)
        await run.io_bound(shutil.move, arrived, target)
        return target.name

    def remove_sites(self, name: str) -> None:
        self.form.site_files.remove(name)
        self.files_list.refresh()

    def save_settings(self) -> None:
        content = json.dumps(self.form.save(), ensure_ascii=False, indent=2).encode()
        ui.download.content(content, "glide-range-map.json", "application/json")

    async def open_settings(self, e: UploadEventArguments) -> None:
        try:
            form = Form.load(json.loads(await e.file.read()))
        except ValueError as error:
            reason = problem(error)
            # What the JSON reader says is of no use here.
            if reason.template == "{reason}":
                reason = Message("this is not a settings file")
            ui.notify(self.say(reason), type="negative")
            return
        self.form = form
        self.content.refresh()

    # Settings

    def _map_card(self) -> None:
        form = self.form
        with self._card("Map"):
            self.centre_select()
            ui.label(self.say("Or click on the map to centre it there.")).classes("text-xs text-grey-7")
            with ui.row().classes("w-full items-center"):
                papers = {name: name.upper() for name in PAPER_SIZES}
                ui.toggle(papers).bind_value(form, "paper").mark("paper")
                ways = {True: self.say("Landscape"), False: self.say("Portrait")}
                ui.toggle(ways).props("no-caps").bind_value(form, "landscape").mark("landscape")
            scales = {scale: f"1:{scale:,}".replace(",", " ") for scale in SCALES}
            ui.select(scales, label=self.say("Scale")).classes("w-full").bind_value(form, "scale").mark("scale")

    @ui.refreshable_method
    def centre_select(self) -> None:
        names = {key(site): site.name for site in self.outcome.sites}
        centre = self.outcome.drawing.centre if self.outcome.drawing else None
        chosen = key(centre) if isinstance(centre, LandingSite) else self.form.centre_site
        ui.select(
            names,
            label=self.say("Centre on a site"),
            value=chosen if chosen in names else None,
            with_input=True,
            on_change=lambda e: self.centre_on(e.value),
        ).classes("w-full").mark("centre")

    def centre_on(self, site: str | None) -> None:
        if site:
            self.form.centre_site, self.form.centre_point = site, []

    def clicked(self, e: MouseEventArguments) -> None:
        drawing = self.outcome.drawing
        point = drawing.point_at(e.image_x, e.image_y) if drawing else None
        if point:
            self.form.centre_site, self.form.centre_point = "", list(point)

    def _circles_card(self) -> None:
        form = self.form
        with self._card("Circles"):
            spacings = {km: f"{self.say('Every')} {self.decimal(km)} km" for km in SPACINGS_KM}
            ui.select({**spacings, 0: self.say("Chosen radii")}).classes("w-full").bind_value(form, "spacing_km").mark(
                "spacing"
            )
            largest = ui.number(self.say("Largest circle (km)"), min=1, max=LARGEST_KM).classes("w-full")
            largest.bind_value(form, "largest_km").bind_visibility_from(form, "spacing_km").mark("largest")
            radii = ui.input_chips(self.say("Radii in km, Enter after each"), new_value_mode="add-unique")
            radii.classes("w-full").bind_value(form, "radii").mark("radii")
            radii.bind_visibility_from(form, "spacing_km", backward=lambda spacing: not spacing)
            with ui.row().classes("w-full no-wrap"):
                for index in range(len(form.glide_ratios)):
                    ratio = ui.number(
                        self.say("Glide ratio {number}", number=index + 1),
                        value=form.glide_ratios[index],
                        min=1,
                        on_change=lambda e, index=index: operator.setitem(form.glide_ratios, index, e.value),
                    )
                    ratio.props("clearable").classes("grow min-w-0").mark(f"ratio-{index + 1}")
            margin = ui.number(self.say("Margin above the field (m)"), min=0, step=50).classes("w-full")
            margin.bind_value(form, "margin_m").mark("margin")
            clearance = ui.number(self.say("Clearance above the terrain (m)"), min=0, step=10).classes("w-full")
            clearance.bind_value(form, "clearance_m").bind_visibility_from(form, "terrain").mark("clearance")
            units = {False: self.say("Metres"), True: self.say("Feet")}
            ui.toggle(units).props("no-caps").bind_value(form, "feet").mark("feet")
            ui.label(self.say("Circles of neighbouring sites")).classes("text-sm")
            modes = {True: self.say("Overlap"), False: self.say("Stop at equal altitude")}
            ui.toggle(modes).props("no-caps").bind_value(form, "overlap").mark("overlap")
            whole = ui.switch(self.say("Altitude for the whole area")).bind_value(form, "whole_area").mark("whole-area")
            whole.bind_visibility_from(form, "overlap", backward=lambda overlap: not overlap)
            # One altitude for a whole area could be inside blocked airspace in a part of it.
            whole.bind_enabled_from(form, "airspace", backward=lambda airspace: not airspace)

    @ui.refreshable_method
    def airspace_card(self) -> None:
        """What a glider may fly in, once there is an airspace file."""
        form = self.form
        if not form.airspace:
            return
        with self._card("Airspace"):
            ui.label(self.say("Circles stop where the glide would enter anything else than:")).classes("text-sm")
            with ui.row().classes("w-full gap-x-4 gap-y-1"):
                for group in OFFERED_GROUPS:
                    ui.checkbox(
                        self.say(GROUP_NAMES[group], letter=group),
                        value=group in form.allowed,
                        on_change=lambda e, group=group: _switch(form.allowed, group, on=e.value),
                    ).props("dense").mark(f"allow-{group}")
            # A zone allowed for another file stays listed, so that it can be taken off.
            names = sorted({*_zone_names(form.airspace), *form.allowed_zones})
            zones = ui.select(
                names, label=self.say("Zones allowed one by one"), with_input=True, multiple=True
            ).bind_value(form, "allowed_zones")
            zones.props("use-chips").classes("w-full").mark("allowed-zones")
            pressure = ui.number(self.say("Pressure (QNH, hPa), for flight levels"), step=1).classes("w-full")
            pressure.bind_value(form, "qnh_hpa").mark("qnh")

    def decimal(self, number: float) -> str:
        return f"{number:g}".replace(".", "," if self.form.language == "fr" else ".")

    @ui.refreshable_method
    def sites_list(self) -> None:
        """The sites in the frame, each with a switch."""
        form = self.form
        with ui.column().classes("w-full gap-0"):
            for kind, name in KIND_NAMES.items():
                ui.checkbox(
                    self.say(name),
                    value=kind.value in form.kinds,
                    on_change=lambda e, kind=kind.value: _switch(form.kinds, kind, on=e.value),
                ).props("dense").mark(f"kind-{kind.value}")
        if self.outcome.drawing is None:
            return
        sites = self.outcome.drawing.in_frame
        count = ui.label().classes("text-sm")
        count.bind_text_from(
            form,
            "hidden",
            backward=lambda _: self.say(
                "{shown} of {total} sites on the map are drawn",
                shown=sum(form.drawn(site) for site in sites),
                total=len(sites),
            ),
        )
        with ui.row().classes("items-center gap-1"):
            for label, on in (("Select all", True), ("Select none", False)):
                every = ui.button(self.say(label), on_click=lambda on=on: self.switch_all(on=on))
                every.props("outline dense no-caps size=sm").classes("px-2").mark("select-all" if on else "select-none")
        with ui.scroll_area().classes("w-full h-64 border"), ui.column().classes("w-full gap-1"):
            for site in sorted(sites, key=lambda site: site.name):
                self._site_row(site)

    def _site_row(self, site: LandingSite) -> None:
        form, name = self.form, key(site)
        with ui.row().classes("w-full items-center no-wrap gap-2"):
            box = ui.checkbox(
                site.name,
                value=form.is_on(name),
                on_change=lambda e: form.switch(name, on=e.value),
            )
            box.props("dense").classes("grow").mark(f"site-{site.name}")
            box.bind_enabled_from(form, "kinds", backward=lambda kinds: site.kind in kinds)
            if site.elevation_m is None or name in form.elevations_m:
                ui.number(
                    self.say("Elevation (m)"),
                    value=form.elevations_m.get(name),
                    on_change=lambda e: self.set_elevation(name, e.value),
                ).props("dense").classes("w-28").mark(f"elevation-{site.name}")

    def switch_all(self, *, on: bool) -> None:
        self.form.switch_all(on=on)
        self.sites_list.refresh()

    def set_elevation(self, site: str, elevation_m: float | None) -> None:
        if elevation_m is None:
            self.form.elevations_m.pop(site, None)
        else:
            self.form.elevations_m[site] = elevation_m

    # The map

    @ui.refreshable_method
    def right(self) -> None:
        if self.placing:
            self.placing.build()
        else:
            self._result()

    def _result(self) -> None:
        with ui.row().classes("w-full items-center"):
            download = ui.button(self.say("Download the PDF"), icon="picture_as_pdf", on_click=self.download)
            download.props("unelevated no-caps").bind_enabled_from(self, "seen", backward=lambda _: self.is_ready())
            download.mark("download")
            ui.label(self.say("Print it at 100%, without fitting it to the page.")).classes("text-sm")
            ui.space()
            with ui.row().classes("items-center gap-2").bind_visibility_from(self, "busy"):
                ui.spinner()
                ui.label(self.say("Drawing the map…")).classes("text-sm")
            ui.toggle({1: "x1", 2: "x2", 3: "x3"}).props("dense no-caps").bind_value(self, "zoom").mark("zoom")
        self.messages()
        self.picture()

    @ui.refreshable_method
    def messages(self) -> None:
        if self.error:
            ui.label(self.say(self.error)).classes("text-negative").mark("error")
        for warning in self.outcome.warnings:
            ui.label(self.say(warning)).classes("text-sm text-orange-900").mark("warning")
        if self.outcome.drawing is None and not self.error:
            ui.label(self.say("Add a chart and a site file to see the map.")).classes("text-grey-7").mark("empty")

    @ui.refreshable_method
    def picture(self) -> None:
        if self.outcome.drawing is None:
            return
        frame = ui.element("div").classes("w-full max-h-[85vh] overflow-auto border")
        # A map that no longer matches the settings must not look current.
        frame.bind_visibility_from(self, "error", backward=lambda error: error is None)
        with frame:
            image = ui.interactive_image(self.outcome.drawing.picture, on_mouse=self.clicked, cross=True)
        image.style(f"width: {self.zoom * 100}%; max-width: none").mark("picture")
        ui.timer(WATCH_S, lambda: image.style(f"width: {self.zoom * 100}%"))

    def is_ready(self) -> bool:
        return self.outcome.drawing is not None and self.error is None and self.seen == self.drawn and not self.busy

    async def watch(self) -> None:
        """Draw the map again once changed settings have stood still for a moment."""
        now, settings = time.monotonic(), json.dumps(self.form.save(), sort_keys=True)
        if settings != self.seen:
            self.seen, self.since = settings, now
        elif settings != self.drawn and now - self.since >= SETTLE_S:
            await self.redraw(settings)

    async def redraw(self, settings: str) -> None:
        self.busy = True
        self.drawings += 1
        before = self.outcome
        form = deepcopy(self.form)
        try:
            self.outcome = await run.io_bound(draw, form, self.folder, self.drawings)
            self.error = None
            await run.io_bound(library.write_last, form.save())
        except ValueError as error:
            self.error = problem(error)
        finally:
            self.busy = False
        self.drawn = settings
        if self.outcome is not before:
            self.show(before)
        self.messages.refresh()

    def show(self, before: Outcome) -> None:
        """Rebuild only what changed, so that typing is not interrupted."""
        if _centres(before) != _centres(self.outcome):
            self.centre_select.refresh()
        if _rows(before) != _rows(self.outcome):
            self.sites_list.refresh()
        if self.placing and before.sites != self.outcome.sites:
            self.placing.choice.refresh()
        self.picture.refresh()
        if before.drawing:
            before.drawing.pdf.unlink(missing_ok=True)
            before.drawing.picture.unlink(missing_ok=True)

    def download(self) -> None:
        drawing = self.outcome.drawing
        if drawing is None or not self.is_ready():
            return
        centre = re.sub(r"[^\w-]+", "-", drawing.centre.name).strip("-")
        name = "_".join(filter(None, ("carte", centre)))
        ui.download.file(drawing.pdf, f"{name}_{self.form.paper.upper()}_{self.form.scale}.pdf", "application/pdf")


def _centres(outcome: Outcome) -> tuple[list[LandingSite], LandingSite | Place | None]:
    return outcome.sites, outcome.drawing.centre if outcome.drawing else None


def _rows(outcome: Outcome) -> list[str] | None:
    return None if outcome.drawing is None else [key(site) for site in outcome.drawing.in_frame]


def _read_landing_sites(path: Path) -> None:
    if path.suffix.lower() not in {".cup", ".cupx"}:
        raise ValueError(Message("{file}: not a CUP or CUPX file", file=path.name))
    if not read_sites(path).sites:
        raise ValueError(Message("{file}: no landing site found", file=path.name))


def _switch[T](values: list[T], value: T, *, on: bool) -> None:
    if on and value not in values:
        values.append(value)
    elif not on and value in values:
        values.remove(value)
