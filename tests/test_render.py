import math
import re
from dataclasses import replace
from datetime import date
from pathlib import Path

import pikepdf
import pytest
from reportlab.lib.units import mm
from reportlab.pdfgen.canvas import Canvas

from glide_range_map.charts import METRES_PER_POINT, ChartSheet
from glide_range_map.glide import GlideSettings, Unit, circle_outline
from glide_range_map.render import BLACK, Label, LabelPlacer, Layout, PageSettings, line_label, paths_on_map, render_map
from glide_range_map.sites import LandingSite, SiteKind
from glide_range_map.territories import Contender, Territories

SITE = LandingSite("Montagne Noire", "LFMG", 43.40638, 1.98917, 447, SiteKind.PAVED_AIRFIELD, source="test.cup")
SHEET = ChartSheet(
    title="Made-up sheet",
    valid_from=date(2026, 11, 26),
    credit="Nobody",
    page=0,
    width_pt=2863,
    height_pt=1871,
    scale=250_000,
    crs="EPSG:2154",
    east=452_750,
    north=6_379_263,
)
PAGE = PageSettings(centre=SITE, created=date(2026, 12, 29))


@pytest.fixture
def chart(tmp_path: Path) -> Path:
    path = tmp_path / "chart.pdf"
    canvas = Canvas(str(path), pagesize=(SHEET.width_pt, SHEET.height_pt))
    canvas.drawString(100, 100, "chart")
    canvas.save()
    return path


@pytest.mark.parametrize(("scale", "radius_mm"), [(250_000, 40), (500_000, 20)])
def test_circles_are_drawn_to_scale(scale: int, radius_mm: float) -> None:
    layout = Layout(replace(PAGE, scale=scale), SHEET)
    x0, y0 = layout.from_geographic(SITE.lon, SITE.lat)
    for lon, lat in circle_outline(SITE, 10):
        x, y = layout.from_geographic(lon, lat)
        assert ((x - x0) ** 2 + (y - y0) ** 2) ** 0.5 / mm == pytest.approx(radius_mm, abs=0.1)


def test_centre_site_is_in_the_middle_of_the_map() -> None:
    layout = Layout(PAGE, SHEET)
    assert layout.from_geographic(SITE.lon, SITE.lat) == pytest.approx(
        (layout.left + layout.width / 2, layout.bottom + layout.height / 2)
    )


def test_chart_lines_up_with_the_circles(chart: Path, tmp_path: Path) -> None:
    output = tmp_path / "map.pdf"
    page = replace(PAGE, scale=500_000)
    render_map(chart, SHEET, [SITE], GlideSettings(), page, output)
    with pikepdf.open(output) as pdf:
        matrix = next(
            [float(value) for value in instruction.operands]
            for instruction in pikepdf.parse_content_stream(pdf.pages[0])
            if str(instruction.operator) == "cm"
        )
    east, north = SHEET.transformer().transform(SITE.lon, SITE.lat)
    x, y = SHEET.to_page(east, north)
    on_chart = x, SHEET.height_pt - y
    on_page = matrix[0] * on_chart[0] + matrix[4], matrix[3] * on_chart[1] + matrix[5]
    assert on_page == pytest.approx(Layout(page, SHEET).from_geographic(SITE.lon, SITE.lat), abs=0.01)


def test_page_is_the_chosen_paper(chart: Path, tmp_path: Path) -> None:
    output = tmp_path / "map.pdf"
    page = replace(PAGE, paper="a4", landscape=False, language="en")
    render_map(chart, SHEET, [SITE], GlideSettings(unit=Unit.FEET), page, output)
    with pikepdf.open(output) as pdf:
        assert len(pdf.pages) == 1
        assert [float(v) for v in pdf.pages[0].mediabox] == pytest.approx([0, 0, 210 * mm, 297 * mm], abs=0.01)


def test_every_circle_is_labelled_for_a_single_site(chart: Path, tmp_path: Path) -> None:
    assert render_map(chart, SHEET, [SITE], GlideSettings(), PAGE, tmp_path / "map.pdf") == []


def test_warns_about_what_the_map_does_not_show(chart: Path, tmp_path: Path) -> None:
    sites = [
        replace(SITE, name="Unknown", elevation_m=None, kind=SiteKind.OUTLANDING),
        replace(SITE, name="Far away", lat=48, elevation_m=None),
        SITE,
    ]
    settings = GlideSettings(radii_km=(0.5, 5))
    page = replace(PAGE, scale=1_000_000)
    warnings = render_map(chart, SHEET, sites, settings, page, tmp_path / "map.pdf")
    assert warnings == [
        "the chart does not cover the whole map: part of it is blank",
        "Unknown: elevation unknown, no circles",
        "Montagne Noire: no room for the altitudes on the 0.5 km circle",
        "Montagne Noire: no room for the altitudes on the 5 km circle",
    ]


def test_too_many_glide_ratios(chart: Path, tmp_path: Path) -> None:
    settings = GlideSettings(glide_ratios=(10, 15, 20, 25))
    with pytest.raises(ValueError, match="at most 3"):
        render_map(chart, SHEET, [SITE], settings, PAGE, tmp_path / "map.pdf")


@pytest.mark.parametrize("changes", [{"paper": "a9"}, {"scale": 0}])
def test_invalid_page(changes: dict[str, str | int]) -> None:
    with pytest.raises(ValueError, match=r"paper size|scale"):
        replace(PAGE, **changes)


def test_labels_do_not_overlap() -> None:
    placer = LabelPlacer(Layout(PAGE, SHEET))
    row = [("10: 1750", BLACK)]
    placer.take(Label([row], 500, 400))
    assert not placer.fits(Label([row], 510, 400, angle=90))
    assert placer.fits(Label([row], 500, 430))


def drawn_text(path: Path) -> str:
    with pikepdf.open(path) as pdf:
        streams = [item for item in pdf.objects if isinstance(item, pikepdf.Stream)]
        return b"".join(stream.read_bytes() for stream in streams).decode("latin-1")


def test_split_map_explains_its_lines(chart: Path, tmp_path: Path) -> None:
    neighbour = replace(SITE, name="Neighbour", code="", lat=43.5, elevation_m=200)
    page = replace(PAGE, language="en")
    texts = {}
    for overlap in (True, False):
        output = tmp_path / f"{overlap}.pdf"
        render_map(chart, SHEET, [SITE, neighbour], GlideSettings(), replace(page, overlap=overlap), output)
        texts[overlap] = drawn_text(output)
    assert "Dashes" in texts[False]
    assert "glide ratio 10" in texts[False]
    assert "Dashes" not in texts[True]


def test_split_map_gives_the_altitude_for_ground_outside_the_last_circle(chart: Path, tmp_path: Path) -> None:
    # Six neighbours, 8 km away at the same elevation: the ground ends 4 to 4.6 km out, inside the 5 km circle.
    outline = circle_outline(SITE, 8, 6)[:-1]
    around = [replace(SITE, name=f"N{n}", code="", lat=lat, lon=lon) for n, (lon, lat) in enumerate(outline)]
    output = tmp_path / "map.pdf"
    page = replace(PAGE, language="en", overlap=False)
    render_map(chart, SHEET, [SITE, *around], GlideSettings(), replace(page, whole_area=True), output)
    text = drawn_text(output)
    assert "whole area" in text
    assert "10: 1250" in text
    assert "Beyond the last" not in text

    render_map(chart, SHEET, [SITE, *around], GlideSettings(), page, output)
    text = drawn_text(output)
    assert "whole area" not in text
    assert "Beyond the last" in text


def test_altitudes_are_written_once_on_each_circle(chart: Path, tmp_path: Path) -> None:
    output = tmp_path / "map.pdf"
    # Two sites 12 km apart cut each other's circles, but no circle gets a second label.
    neighbour = replace(SITE, name="Neighbour", code="", lat=SITE.lat + 0.108, elevation_m=200)
    for overlap in (True, False):
        render_map(chart, SHEET, [SITE, neighbour], GlideSettings(), replace(PAGE, overlap=overlap), output)
        text = drawn_text(output)
        for altitude in ("1250", "1750", "2250", "2750", "1000", "1500", "2000", "2500"):
            assert text.count(f"10: {altitude}") == 1


def test_split_map_notes_a_site_without_ground(chart: Path, tmp_path: Path) -> None:
    # 3 km from the other site and 400 m higher.
    high = replace(SITE, name="High", code="", lat=SITE.lat + 0.027, elevation_m=847)
    page = replace(PAGE, overlap=False, paper="a4")
    settings = GlideSettings(radii_km=(5, 60))
    warnings = render_map(chart, SHEET, [SITE, high], settings, page, tmp_path / "map.pdf")
    assert any(warning.startswith("High: no circles") for warning in warnings)


def test_split_map_with_an_unknown_elevation(chart: Path, tmp_path: Path) -> None:
    unknown = replace(SITE, name="Unknown", code="", lat=43.45, elevation_m=None)
    render_map(chart, SHEET, [SITE, unknown], GlideSettings(), replace(PAGE, overlap=False), tmp_path / "map.pdf")
    assert (tmp_path / "map.pdf").exists()


def test_names_of_close_sites_do_not_hide_each_other(chart: Path, tmp_path: Path) -> None:
    # 500 m apart, 2 mm on the map: the two names fit side by side, but nine do not.
    close = [replace(SITE, name=f"Close {n}", code="", lat=SITE.lat + 0.0045 * n) for n in range(9)]
    output = tmp_path / "map.pdf"
    assert not any("name" in w for w in render_map(chart, SHEET, close[:2], GlideSettings(), PAGE, output))
    assert any("no room for its name" in w for w in render_map(chart, SHEET, close, GlideSettings(), PAGE, output))


def test_altitudes_on_a_shared_line_reach_both_sites_from_all_of_the_label() -> None:
    settings = GlideSettings()
    layout = Layout(PAGE, SHEET)
    # 12 km apart, with one 200 m higher: a line that bends.
    line = max(
        Territories([Contender(35, 25, 200), Contender(47, 25, 400)], 10, 20).lines(), key=lambda s: len(s.points)
    )
    (path,) = paths_on_map(layout, line)
    labels = [(spot, line_label(layout, line, path, spot, settings)) for spot in range(0, len(path), 5)]
    written = [(spot, label) for spot, label in labels if label]
    # Not at the ends, where it would stick out of the line.
    assert labels[0][1] is None
    assert len(written) > 5
    for spot, label in written:
        half_km = label.width / 2 * METRES_PER_POINT * PAGE.scale / 1000
        hidden = [point for point in path if math.dist(point, path[spot]) <= half_km]
        for ratio, (text, _) in zip(settings.glide_ratios, label.rows[0], strict=True):
            altitude = int(text.split(": ")[1])
            for site in line.sites:
                assert all(altitude >= site.needed_m(point, ratio) + settings.margin_m for point in hidden)


def test_shared_lines_say_the_altitude_to_change_site(chart: Path, tmp_path: Path) -> None:
    neighbour = replace(SITE, name="Neighbour", code="", lat=SITE.lat + 0.09)
    texts = {}
    for overlap in (True, False):
        output = tmp_path / f"{overlap}.pdf"
        render_map(
            chart, SHEET, [SITE, neighbour], GlideSettings(), replace(PAGE, language="en", overlap=overlap), output
        )
        texts[overlap] = drawn_text(output)
    assert "Framed" in texts[False]
    assert "Framed" not in texts[True]
    # The circles have 1250, 1750, 2250 and 2750 m, so any other altitude is on the line.
    on_line = {int(m) for m in re.findall(r"10: (\d+)", texts[False])} - {1250, 1750, 2250, 2750}
    assert on_line
    # 5 km from both, 447 m high, with a 300 m margin.
    assert min(on_line) >= 1250
