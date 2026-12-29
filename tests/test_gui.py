"""The page, through NiceGUI's User fixture: a simulated user, no browser (see nicegui/llms.md, "Testing")."""

import asyncio
import hashlib
import json
import re
import sys
from collections.abc import AsyncIterator, Callable
from pathlib import Path
from typing import Any

import numpy as np
import pikepdf
import pytest

pytest.importorskip("nicegui", reason="the interface is an optional extra: uv sync --extra gui")

from airspace_files import AROUND, write_airspace, zone
from nicegui import ui
from nicegui.elements.upload_files import SmallFileUpload
from nicegui.testing.user import User
from nicegui.testing.user_simulation import user_simulation
from reportlab.pdfgen.canvas import Canvas
from terrain_files import write_xcm

import glide_range_map.gui
import glide_range_map.gui.app
from glide_range_map.charts import KNOWN_SHEETS, UnknownChartError
from glide_range_map.glide import Unit
from glide_range_map.gui import library
from glide_range_map.gui.form import Form, key, load_sites
from glide_range_map.gui.page import page
from glide_range_map.gui.placing import DETAIL_PIXELS, OVERVIEW_PIXELS
from glide_range_map.gui.preview import PICTURE_SCALE, draw, known_chart
from glide_range_map.gui.words import FRENCH, translate
from glide_range_map.messages import Message
from glide_range_map.sites import read_sites

SOURCES = Path(glide_range_map.gui.__file__).parents[1]
CUP = """name,code,country,lat,lon,elev,style,rwdir,rwlen,freq,desc
Far away,FAR,FR,4951.000N,00105.000E,100m,2,,,,
Montagne Noire,LFMG,FR,4324.383N,00159.350E,447m,4,,,,
Revel,LFIR,FR,4328.883N,00158.800E,196m,5,,,,
No height,NOH,FR,4320.000N,00200.000E,0m,3,,,,
"""


@pytest.fixture(autouse=True)
def folder(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> Path:
    """Files and settings go to a folder of the test's own, never the user's."""
    kept = tmp_path / "kept"
    monkeypatch.setattr(library, "folder", lambda: kept)
    return kept


@pytest.fixture
def chart(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> bytes:
    """A blank stand-in for the Toulouse chart."""
    path = tmp_path / "chart.pdf"
    sheet = next(iter(KNOWN_SHEETS.values()))
    canvas = Canvas(str(path), pagesize=(sheet.width_pt, sheet.height_pt))
    for _ in range(sheet.page + 1):
        canvas.showPage()
    canvas.save()
    monkeypatch.setitem(KNOWN_SHEETS, hashlib.sha256(path.read_bytes()).hexdigest(), sheet)
    return path.read_bytes()


@pytest.fixture
def ready(chart: bytes, folder: Path) -> Form:
    """A form whose files are already kept."""
    (folder / "files").mkdir(parents=True)
    (folder / "files" / "chart.pdf").write_bytes(chart)
    (folder / "files" / "sites.cup").write_text(CUP, encoding="utf-8")
    return Form(language="en", chart="chart.pdf", site_files=["sites.cup"])


@pytest.fixture
async def user() -> AsyncIterator[User]:
    async with user_simulation(root=page) as simulated:
        yield simulated


async def upload(user: User, marker: str, name: str, content: bytes) -> None:
    for element in user.find(marker=marker).elements:
        assert isinstance(element, ui.upload)
        await element.handle_uploads([SmallFileUpload(name, "", content)])


def element(user: User, marker: str) -> Any:  # noqa: ANN401  the tests reach for what each kind of element has
    (found,) = user.find(marker=marker).elements
    return found


async def until(holds: Callable[[], object]) -> None:
    """Wait for the map to be drawn, which takes the settling time and a thread."""
    for _ in range(100):
        if holds():
            return
        await asyncio.sleep(0.1)
    pytest.fail("nothing happened in 10 seconds")


def saved() -> Form:
    return Form.load(library.read_last())


async def test_from_empty_page_to_downloaded_map(user: User, chart: bytes) -> None:
    await user.open("/")
    await user.should_see("Ajoutez une carte et un fichier de terrains pour voir le résultat.")
    assert not element(user, "download").enabled
    await upload(user, "chart", "chart.pdf", chart)
    await user.should_see("Carte : chart.pdf", retries=30)
    await upload(user, "sites", "sites.cup", CUP.encode())
    await user.should_see(marker="picture", retries=100)
    await until(lambda: element(user, "download").enabled)

    user.find(marker="download").click()
    response = await user.download.next(timeout=5)
    assert response.content.startswith(b"%PDF")


async def test_the_next_start_finds_the_last_map(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see("Chart: chart.pdf")
    await user.should_see(marker="picture", retries=100)
    await user.should_see("3 of 3 sites on the map are drawn")
    await user.should_see("No height: elevation unknown, no circles")


async def test_changed_settings_draw_the_map_again(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await until(lambda: element(user, "download").enabled)
    element(user, "ratio-1").value = 15
    element(user, "margin").value = 500
    element(user, "overlap").value = False
    element(user, "site-Revel").value = False
    element(user, "kind-3").value = False
    element(user, "elevation-No height").value = 210
    element(user, "centre").value = next(k for k in element(user, "centre").options if k.startswith("Revel"))
    await until(lambda: saved().margin_m == 500)
    form = saved()
    assert form.glide_ratios == [15, 20, None]
    assert not form.overlap
    assert [name.split(" (")[0] for name in form.hidden] == ["Revel"]
    assert form.kinds == [2, 4, 5]
    assert list(form.elevations_m.values()) == [210]
    assert form.centre_site.startswith("Revel")
    await user.should_see("1 of 3 sites on the map are drawn", retries=30)

    element(user, "site-Revel").value = True
    element(user, "elevation-No height").value = None
    await until(lambda: not saved().hidden)
    assert not saved().elevations_m


async def test_one_site_takes_two_clicks(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see("3 of 3 sites on the map are drawn", retries=100)
    user.find(marker="select-none").click()
    await user.should_see("0 of 3 sites on the map are drawn")
    assert not element(user, "site-Revel").value
    element(user, "site-Revel").value = True
    await user.should_see("1 of 3 sites on the map are drawn")
    await until(lambda: [name.split(" (")[0] for name in saved().shown] == ["Revel"])
    user.find(marker="select-all").click()
    await user.should_see("3 of 3 sites on the map are drawn")
    assert element(user, "site-Revel").value


def test_after_none_sites_elsewhere_stay_off_too(ready: Form, tmp_path: Path) -> None:
    ready.switch_all(on=False)
    ready.centre_site = next(key(s) for s in load_sites(ready.site_files, {})[0] if s.name == "Far away")
    outcome = draw(ready, tmp_path, 1)
    assert outcome.drawing is not None
    assert [site.name for site in outcome.drawing.in_frame] == ["Far away"]
    assert not any(ready.drawn(site) for site in outcome.sites)


async def test_a_wrong_setting_blocks_the_download(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await until(lambda: element(user, "download").enabled)
    element(user, "margin").value = None
    await until(lambda: not element(user, "download").enabled)
    await user.should_see("the margin is missing", retries=50)
    assert not element(user, "download").enabled
    element(user, "margin").value = 300
    await until(lambda: element(user, "download").enabled)
    await user.should_not_see("the margin is missing")


async def test_terrain_can_be_added_and_removed(user: User, ready: Form, tmp_path: Path) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see(marker="picture", retries=100)
    await upload(user, "terrain", "map.xcm", b"hello")
    await user.should_see("map.xcm: no terrain found", retries=30)
    ground = write_xcm(tmp_path / "ground.xcm", np.full((240, 320), 2000), 1.6, 43.7)
    await upload(user, "terrain", "ground.xcm", ground.read_bytes())
    await user.should_see("Terrain: ground.xcm", retries=30)
    await user.should_see("no circles, because of the terrain", retries=100)
    element(user, "clearance").value = 500
    await user.should_see("must be between zero and the margin", retries=50)
    assert not element(user, "download").enabled
    element(user, "clearance").value = None
    await user.should_see("the clearance above the ground is missing", retries=50)
    user.find(marker="remove-ground.xcm").click()
    await until(lambda: element(user, "download").enabled)
    assert not saved().terrain
    await user.should_not_see("no circles, because of the terrain")


def test_a_missing_terrain_file_is_never_ignored(ready: Form, tmp_path: Path) -> None:
    ready.terrain = "gone.xcm"
    with pytest.raises(ValueError, match=r"gone.xcm: this file is missing"):
        draw(ready, tmp_path, 1)


async def test_airspace_can_be_added_set_and_removed(user: User, ready: Form, tmp_path: Path) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see(marker="picture", retries=100)
    await user.should_not_see(marker="qnh")
    await upload(user, "airspace", "zones.txt", b"hello")
    await user.should_see("zones.txt: no airspace found", retries=30)
    zones = write_airspace(tmp_path / "zones.txt", zone("CTR 1", outline=AROUND), zone("P 2", kind="P"))
    await upload(user, "airspace", "zones.txt", zones.read_bytes())
    await user.should_see("the airspace needs the terrain too", retries=50)
    ground = write_xcm(tmp_path / "ground.xcm", np.full((240, 320), 100), 1.6, 43.7)
    await upload(user, "terrain", "ground.xcm", ground.read_bytes())
    await user.should_see("Blocked airspace close to it: CTR 1", retries=100)
    assert element(user, "allowed-zones").options == ["CTR 1", "P 2"]

    element(user, "allowed-zones").value = ["CTR 1"]
    await user.should_not_see("Blocked airspace close to it", retries=100)
    element(user, "allowed-zones").value = []
    await user.should_see("Blocked airspace close to it: CTR 1", retries=100)
    element(user, "allow-D").value = True
    await user.should_not_see("Blocked airspace close to it", retries=100)
    assert saved().allowed == ["E", "G", "RMZ", "D"]

    element(user, "qnh").value = None
    await user.should_see("the pressure is missing", retries=50)
    element(user, "qnh").value = 29
    await user.should_see("the pressure must be between 940 and 1060 hPa", retries=50)
    user.find(marker="remove-zones.txt").click()
    await until(lambda: element(user, "download").enabled)
    assert not saved().airspace
    await user.should_not_see(marker="qnh")


async def test_a_zone_allowed_for_another_file_can_be_taken_off(user: User, ready: Form) -> None:
    ready.airspace, ready.allowed_zones = "gone.txt", ["OLD"]
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see(marker="allowed-zones")
    assert element(user, "allowed-zones").options == ["OLD"]


def test_a_missing_airspace_file_is_never_ignored(ready: Form, tmp_path: Path) -> None:
    write_xcm(library.file_path("ground.xcm"), np.full((240, 320), 100), 1.6, 43.7)
    ready.terrain, ready.airspace = "ground.xcm", "gone.txt"
    with pytest.raises(ValueError, match=r"gone.txt: this file is missing"):
        draw(ready, tmp_path, 1)


def test_settings_cannot_allow_unknown_airspace() -> None:
    with pytest.raises(ValueError, match="settings"):
        Form.load({**Form().save(), "allowed": ["E", "P"]})


async def test_a_click_on_the_map_centres_it_there(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see(marker="picture", retries=100)
    for x, y in ((1, 1), (700, 700)):  # the first is in the paper's margin
        user.find(marker="picture").trigger("mouse", {"mouse_event_type": "click", "image_x": x, "image_y": y})
    await until(lambda: saved().centre_point)
    lon, lat = saved().centre_point
    assert 1.5 < lon < 1.98917
    assert 43.40638 < lat < 43.7


async def test_language(user: User) -> None:
    await user.open("/")
    await user.should_see("Télécharger le PDF")
    element(user, "language").value = "en"
    await user.should_see("Download the PDF")
    await until(lambda: library.read_last() is not None)
    assert saved().language == "en"


async def test_refused_files(user: User) -> None:
    await user.open("/")
    await upload(user, "chart", "other.pdf", b"hello")
    await user.should_see("ce n'est pas un fichier PDF", retries=30)
    await upload(user, "sites", "notes.txt", b"hello")
    await user.should_see("ce n'est pas un fichier CUP ou CUPX", retries=30)
    await upload(user, "sites", "empty.cup", CUP.splitlines()[0].encode())
    await user.should_see("aucun terrain trouvé", retries=30)
    await upload(user, "settings", "settings.json", b"not json")
    await user.should_see("ce n'est pas un fichier de réglages", retries=30)
    assert not element(user, "download").enabled
    await until(lambda: library.read_last() is not None)
    assert saved() == Form()


async def test_settings_can_be_saved_and_opened(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    user.find(marker="save").click()
    data = (await user.download.next(timeout=5)).json()
    data["margin_m"] = 450
    await upload(user, "settings", "settings.json", json.dumps(data).encode())
    await until(lambda: element(user, "margin").value == 450)


async def test_site_files_can_be_removed(user: User, ready: Form) -> None:
    library.write_last(ready.save())
    await user.open("/")
    await user.should_see(marker="picture", retries=100)
    user.find(marker="remove-sites.cup").click()
    await user.should_see("Add a chart and a site file to see the map.", retries=50)


def test_the_picture_and_the_map_agree(ready: Form, tmp_path: Path) -> None:
    drawing = draw(ready, tmp_path, 1).drawing
    assert drawing is not None
    layout = drawing.layout
    middle = (layout.left + layout.width / 2, layout.page_size[1] - layout.bottom - layout.height / 2)
    centre = drawing.point_at(*(value * PICTURE_SCALE for value in middle))
    assert centre == pytest.approx((1.98917, 43.40638), abs=1e-4)
    with pikepdf.open(drawing.pdf) as pdf:
        assert len(pdf.pages) == 1


def test_only_sites_on_the_map_get_warnings(ready: Form, folder: Path, tmp_path: Path) -> None:
    other = CUP.replace("100m", "150m").replace("196m", "236m")
    (folder / "files" / "other.cup").write_text(other, encoding="utf-8")
    ready.site_files.append("other.cup")
    warnings = [str(warning) for warning in draw(ready, tmp_path, 1).warnings]
    assert "Revel: elevations differ by 40 m, using the higher one" in warnings
    assert not any("Far away" in warning for warning in warnings)


def test_missing_files_are_named(ready: Form, tmp_path: Path) -> None:
    ready.site_files.append("gone.cup")
    ready.chart = "gone.pdf"
    outcome = draw(ready, tmp_path, 1)
    assert outcome.drawing is None
    assert [w.values["file"] for w in outcome.warnings] == ["gone.cup", "gone.pdf"]


def test_kept_files_with_problems_become_warnings(folder: Path) -> None:
    files = folder / "files"
    files.mkdir(parents=True)
    (files / "a.cupx").write_bytes(b"not a zip")
    (files / "b.cup").write_text(CUP.splitlines()[0], encoding="utf-8")
    (files / "c.cup").write_text(CUP + "Nowhere,NOW,FR,,,1m,2,,,,\n", encoding="utf-8")
    sites, warnings = load_sites(["a.cupx", "b.cup", "c.cup"], {})
    assert len(sites) == 4
    assert [str(w) for w in warnings] == [
        "a.cupx: not a valid CUPX file",
        "b.cup: no landing site found",
        "c.cup: lines that could not be read: 1",
    ]


def test_a_typed_elevation_never_replaces_one_from_the_file(ready: Form, folder: Path) -> None:
    sites = read_sites(folder / "files" / "sites.cup").sites
    typed = {key(site): 50.0 for site in sites}
    heights = {site.name: site.elevation_m for site in load_sites(ready.site_files, typed)[0]}
    assert heights["Montagne Noire"] == 447
    assert heights["No height"] == 50


@pytest.mark.parametrize(
    ("changes", "radii"),
    [
        ({"spacing_km": 2.5, "largest_km": 5}, (2.5, 5)),
        ({"spacing_km": 0, "radii": ["12", "7,5", "12"]}, (7.5, 12)),
    ],
)
def test_radii(changes: dict[str, Any], radii: tuple[float, ...]) -> None:
    assert Form(**changes).glide_settings().radii_km == radii


def test_glide_settings() -> None:
    settings = Form(glide_ratios=[None, 20, 20], feet=True).glide_settings()
    assert settings.glide_ratios == (20,)
    assert settings.unit is Unit.FEET


@pytest.mark.parametrize(
    "changes",
    [
        {"margin_m": None},
        {"glide_ratios": [None, None, None]},
        {"largest_km": None},
        {"largest_km": 100_000},
        {"spacing_km": 0, "radii": []},
        {"spacing_km": 0, "radii": ["ten"]},
        {"spacing_km": 0, "radii": ["9000"]},
    ],
)
def test_settings_that_cannot_be_drawn(changes: dict[str, Any]) -> None:
    with pytest.raises(ValueError, match=r".") as error:
        Form(**changes).glide_settings()
    assert isinstance(error.value.args[0], Message)


def test_saved_settings_come_back_the_same(ready: Form) -> None:
    ready.centre_point = [1.5, 43.5]
    ready.margin_m = None
    assert Form.load(json.loads(json.dumps(ready.save()))) == ready


@pytest.mark.parametrize(
    "data",
    [
        [],
        {"unknown": 1},
        {"paper": "a0"},
        {"scale": 1},
        {"landscape": 1},
        {"margin_m": True},
        {"margin_m": float("nan")},
        {"centre_point": [1]},
        {"centre_point": ["1", "2"]},
        {"glide_ratios": [10]},
        {"elevations_m": {"a": None}},
        {"kinds": [99]},
        {"kinds": [[]]},
        {"radii": [5]},
    ],
)
def test_other_files_are_not_settings(data: object) -> None:
    with pytest.raises(ValueError, match="not a settings file"):
        Form.load(data)


@pytest.mark.parametrize("content", ["not json", "[]"])
def test_a_broken_last_map_is_ignored(folder: Path, content: str) -> None:
    folder.mkdir()
    (folder / "last.json").write_text(content, encoding="utf-8")
    assert library.read_last() is None


async def test_the_last_map_of_another_version_is_ignored(user: User) -> None:
    library.write_last({"unknown": 1})
    await user.open("/")
    await user.should_see("Carte de finesse")


@pytest.mark.parametrize("name", ["../../evil.cup", "..\\..\\evil.cup", "/etc/evil.cup", "evil.cup"])
def test_kept_files_never_leave_their_folder(name: str, folder: Path) -> None:
    assert library.file_path(name) == folder / "files" / "evil.cup"


def test_everything_shown_is_in_french() -> None:
    said = set()
    for path in SOURCES.rglob("*.py"):
        code = path.read_text(encoding="utf-8")
        said |= set(re.findall(r'\b(?:say|Message|_card|_upload)\(\s*"([^"]+)"', code))
    said -= {"{reason}"}
    # Said by the command line only, or by code that the page cannot reach.
    said -= {
        "unknown paper size {paper!r}",
        "the scale must be above zero",
        "a map shows at most {count} glide ratios",
    }
    assert said <= set(FRENCH)
    for english, french in FRENCH.items():
        assert sorted(re.findall(r"\{\w+", english)) == sorted(re.findall(r"\{\w+", french))


def test_a_message_inside_a_message_is_translated_too() -> None:
    message = Message("at least one {label} is needed", label=Message("glide ratio"))
    assert translate(message, "fr") == "il faut au moins une valeur : finesse"
    assert translate(message, "en") == "at least one glide ratio is needed"


def test_the_page_is_for_this_computer_only(monkeypatch: pytest.MonkeyPatch) -> None:
    options: dict[str, object] = {}
    monkeypatch.setattr(ui, "run", lambda _page, **given: options.update(given))
    glide_range_map.gui.main()
    assert options["host"] == "127.0.0.1"


def test_a_missing_extra_is_explained(monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]) -> None:
    monkeypatch.delitem(sys.modules, "glide_range_map.gui.app")
    monkeypatch.delattr(glide_range_map.gui, "app")
    monkeypatch.setitem(sys.modules, "nicegui", None)
    with pytest.raises(SystemExit):
        glide_range_map.gui.main()
    assert "uv sync --extra gui" in capsys.readouterr().err


# An unknown chart, placed by clicking

PLACES = """name,code,country,lat,lon,elev,style,rwdir,rwlen,freq,desc
LFBA Agen,LFBA,FR,4410.483N,00035.433E,62m,5,,,,
LFCR Rodez,LFCR,FR,4424.450N,00229.000E,589m,5,,,,
LFDJ Pamiers,LFDJ,FR,4305.433N,00141.750E,340m,5,,,,
LFMZ Lezignan,LFMZ,FR,4310.500N,00243.967E,63m,5,,,,
LFMG Montagne Noire,LFMG,FR,4324.383N,00159.350E,447m,4,,,,
LFAB Dieppe,LFAB,FR,4952.950N,00105.117E,105m,5,,,,
"""


@pytest.fixture
def unknown(tmp_path: Path) -> bytes:
    """A blank stand-in for a chart that nobody has positioned, after a cover page."""
    sheet = next(iter(KNOWN_SHEETS.values()))
    path = tmp_path / "unknown.pdf"
    canvas = Canvas(str(path), pagesize=(200, 300))
    canvas.showPage()
    canvas.setPageSize((sheet.width_pt, sheet.height_pt))
    canvas.showPage()
    canvas.save()
    return path.read_bytes()


def at_symbol(code: str) -> tuple[str, float, float]:
    """The key of a site, and where the Toulouse chart has it."""
    sheet = next(iter(KNOWN_SHEETS.values()))
    site = next(site for site in load_sites(["places.cup"], {})[0] if site.code == code)
    return key(site), *sheet.to_page(*sheet.transformer().transform(site.lon, site.lat))


def click(user: User, marker: str, x: float, y: float) -> None:
    user.find(marker=marker).trigger("mouse", {"mouse_event_type": "click", "image_x": x, "image_y": y})


async def show_site(user: User, code: str, off_px: float = 0) -> None:
    """Choose a site, click on it on the chart, then in the enlarged picture, `off_px` away from its middle."""
    chosen, x, y = at_symbol(code)
    element(user, "place-site").set_value(chosen)
    await asyncio.sleep(0.05)
    opened = [dialog for dialog in user.find(ui.dialog).elements if dialog.value] if has(user, "place-detail") else []
    if not opened:
        scale = OVERVIEW_PIXELS / next(iter(KNOWN_SHEETS.values())).width_pt
        click(user, "place-chart", x * scale, y * scale)
    await user.should_see(marker="place-detail", retries=20)
    click(user, "place-detail", DETAIL_PIXELS / 2 + off_px, DETAIL_PIXELS / 2)
    await user.should_see(marker=f"place-remove-{code}", retries=20)


def has(user: User, marker: str) -> bool:
    try:
        return bool(user.find(marker=marker).elements)
    except AssertionError:
        return False


@pytest.fixture
async def placing(user: User, unknown: bytes, folder: Path) -> User:
    """The page once an unknown chart has been added."""
    (folder / "files").mkdir(parents=True)
    (folder / "files" / "places.cup").write_text(PLACES, encoding="utf-8")
    library.write_last(Form(language="en", site_files=["places.cup"]).save())
    await user.open("/")
    await upload(user, "chart", "mine.pdf", unknown)
    await user.should_see(marker="place-chart", retries=100)
    await until(lambda: element(user, "place-site").options)
    return user


async def test_an_unknown_chart_is_placed_then_used(placing: User) -> None:
    await placing.should_see("points still needed: 4")
    for code in ("LFBA", "LFCR", "LFDJ", "LFMZ"):
        await placing.should_not_see(marker="place-use")
        await show_site(placing, code)
    await placing.should_see("Scale found: 1:2", retries=5)
    placing.find(marker="place-title").clear().type("My chart, 2026")
    placing.find(marker="place-use").click()
    await placing.should_see("Chart: mine.pdf", retries=100)
    await placing.should_see(marker="picture", retries=100)
    sheet = known_chart("mine.pdf")
    assert sheet.title == "My chart, 2026"
    assert sheet.scale == pytest.approx(250_000, rel=0.001)
    # The position is for this file only.
    (library.folder() / "files" / "mine.pdf").write_bytes(b"another file")
    assert library.read_placed(library.file_path("mine.pdf")) is None


async def test_a_wrong_click_is_pointed_out_and_can_be_removed(placing: User) -> None:
    for code in ("LFBA", "LFCR", "LFDJ", "LFMZ"):
        await show_site(placing, code)
    # 60 pixels of the enlarged picture are 3.5 mm on paper.
    await show_site(placing, "LFMG", 60)
    await placing.should_see("a point is more than 1 mm from where the others put it")
    await placing.should_not_see(marker="place-use")
    placing.find(marker="place-remove-LFMG").click()
    await placing.should_see(marker="place-use", retries=5)


async def test_points_of_the_grid(placing: User) -> None:
    placing.find(marker="latitude").type("44 north")
    placing.find(marker="longitude").type("1")
    placing.find(marker="place-grid").click()
    await placing.should_see("44 north: not a position")
    click(placing, "place-chart", 100, 100)
    await placing.should_see("Choose a site first")
    placing.find(marker="latitude").clear().type("44°00'")
    placing.find(marker="place-grid").click()
    await placing.should_see("Now click near 44°00' 1 on the chart.")


async def test_a_site_off_the_chart_is_not_offered_and_a_far_point_is_refused(placing: User) -> None:
    assert len(element(placing, "place-site").options) == 6
    await show_site(placing, "LFBA")
    await show_site(placing, "LFMZ")
    # Without the two already shown and Dieppe, which is off the chart.
    assert len(element(placing, "place-site").options) == 3
    placing.find(marker="latitude").type("49")
    placing.find(marker="longitude").type("1")
    placing.find(marker="place-grid").click()
    await placing.should_see("49 1 should be outside this chart")


async def test_another_page_starts_again(placing: User) -> None:
    await show_site(placing, "LFBA")
    element(placing, "place-page").set_value(0)
    await placing.should_not_see(marker="place-remove-LFBA", retries=20)
    await placing.should_see(marker="place-chart", retries=100)


async def test_placing_can_be_cancelled(placing: User) -> None:
    placing.find(marker="place-cancel").click()
    await placing.should_see(marker="download", retries=20)
    assert saved().chart == ""


async def test_sites_added_while_placing_can_be_chosen(user: User, unknown: bytes) -> None:
    library.write_last(Form(language="en").save())
    await user.open("/")
    await upload(user, "chart", "mine.pdf", unknown)
    await user.should_see("Add a site file to choose places by name.", retries=50)
    await upload(user, "sites", "places.cup", PLACES.encode())
    await until(lambda: element(user, "place-site").options)


def test_a_damaged_position_is_not_used(folder: Path) -> None:
    (folder / "files").mkdir(parents=True)
    (folder / "files" / "mine.pdf").write_bytes(b"chart")
    (folder / "files" / "mine.pdf.position.json").write_text('{"digest": "x"}', encoding="utf-8")
    with pytest.raises(UnknownChartError):
        known_chart("mine.pdf")
