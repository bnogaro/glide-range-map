import math
import re
from dataclasses import replace
from datetime import date
from pathlib import Path

import numpy as np
import pikepdf
import pytest
from airspace_files import AROUND, write_airspace, zone
from reportlab.lib.units import mm
from reportlab.pdfgen.canvas import Canvas
from terrain_files import write_xcm

from glide_range_map.airspace import Airspace
from glide_range_map.charts import ChartSheet
from glide_range_map.glide import GlideSettings, Unit, circle_outline, circles_for, printed_altitude
from glide_range_map.render import (
    BLACK,
    CIRCLE_POINTS,
    LINE_COLOURS,
    POINTS_PER_DEGREE,
    Label,
    LabelPlacer,
    Layout,
    LineColours,
    PageSettings,
    Stretch,
    _rings,
    marked_points,
    render_map,
    shared_stretches,
)
from glide_range_map.sites import LandingSite, SiteKind
from glide_range_map.terrain import Ground, Reach
from glide_range_map.territories import Contender, Point, Territories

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
    assert "Coloured line" in texts[False]
    assert "glide ratio 10" in texts[False]
    assert "Coloured line" not in texts[True]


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
        # Without overlap, the line between the two sites also ends at 2500 m, 20 km from the lower one.
        for altitude in ("1250", "1750", "2250", "2750", "1000", "1500", "2000", *(["2500"] if overlap else [])):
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


def on_plane(layout: Layout, x: float, y: float) -> Point:
    return x * layout.metres_per_point / 1000, y * layout.metres_per_point / 1000


@pytest.fixture
def meeting() -> tuple[Layout, list[Stretch], list[Contender]]:
    """Three sites around a place where their lines meet."""
    sites = [Contender(35, 25, 200), Contender(47, 25, 400), Contender(41, 35, 300)]
    layout = Layout(PAGE, SHEET)
    return layout, shared_stretches(layout, Territories(sites, 10, 20), GlideSettings()), sites


def test_marked_altitudes_reach_all_the_sites_that_meet_there(
    meeting: tuple[Layout, list[Stretch], list[Contender]],
) -> None:
    layout, stretches, sites = meeting
    settings = GlideSettings()
    points = marked_points(layout, stretches, settings)
    for marked in points:
        place = on_plane(layout, marked.x, marked.y)
        needed = sorted(site.needed_m(place, 10) + settings.margin_m for site in sites)
        assert marked.altitudes_m[10] >= needed[1] - 1e-6
        # Rounding to whole millimetres of paper may add a little, never much.
        assert marked.altitudes_m[10] <= needed[1] + 60
        # At the other glide ratio, the site that is reached last decides.
        nearest = sorted(sites, key=lambda site: site.needed_m(place, 10))[:2]
        assert marked.altitudes_m[20] >= max(site.needed_m(place, 20) for site in nearest) + settings.margin_m - 1e-6
    # The three lines share one dot where they meet.
    centre = [
        marked
        for marked in points
        if max(site.needed_m(on_plane(layout, marked.x, marked.y), 10) for site in sites)
        - min(site.needed_m(on_plane(layout, marked.x, marked.y), 10) for site in sites)
        < 60
    ]
    assert len(centre) == 1


def test_a_shared_line_is_marked_where_it_is_lowest_and_at_its_ends() -> None:
    layout = Layout(PAGE, SHEET)
    settings = GlideSettings()
    low, high = Contender(35, 25, 200), Contender(47, 25, 400)
    stretches = shared_stretches(layout, Territories([low, high], 10, 20), settings)
    (stretch,) = stretches
    marks = marked_points(layout, stretches, settings)
    assert len(marks) == 3
    altitudes = [marked.altitudes_m[10] for marked in marks]
    assert altitudes[0] == pytest.approx(min(stretch.altitudes))
    assert sorted(altitudes[1:]) == pytest.approx(sorted((stretch.altitudes[0], stretch.altitudes[-1])))
    # Between the lowest point and an end, the altitude only grows.
    bottom = stretch.altitudes.index(min(stretch.altitudes))
    assert list(stretch.altitudes[bottom:]) == sorted(stretch.altitudes[bottom:])
    assert list(stretch.altitudes[: bottom + 1]) == sorted(stretch.altitudes[: bottom + 1], reverse=True)


def test_dots_do_not_crowd_each_other(meeting: tuple[Layout, list[Stretch], list[Contender]]) -> None:
    layout, stretches, _ = meeting
    points = marked_points(layout, stretches, GlideSettings())
    for number, one in enumerate(points):
        assert all(math.dist((one.x, one.y), (other.x, other.y)) >= 11.9 * mm for other in points[number + 1 :])


@pytest.mark.parametrize("unit", list(Unit))
@pytest.mark.parametrize(("lowest", "highest"), [(580, 2430), (900, 900), (747, 1210), (300, 9000), (1000, 1200)])
def test_the_colour_of_a_line_never_says_too_little(unit: Unit, lowest: float, highest: float) -> None:
    colours = LineColours.covering([highest, lowest], unit)
    shown = colours.shown()
    assert 1 <= len(shown) <= len(LINE_COLOURS)
    assert len({colour.hexval() for _, colour in shown}) == len(shown)
    tops = {colour.hexval(): top for top, colour in shown}
    for part in range(11):
        altitude = printed_altitude(lowest + (highest - lowest) * part / 10, unit)
        top = tops[colours.colour_of(altitude).hexval()]
        assert top >= altitude
        # And it is the lowest band that is enough.
        assert not any(altitude <= other < top for other in tops.values())


def test_no_line_needs_no_colour() -> None:
    assert LineColours.covering([], Unit.METRES).shown() == []


def test_shared_lines_say_the_altitude_to_change_site(chart: Path, tmp_path: Path) -> None:
    neighbour = replace(SITE, name="Neighbour", code="", lat=SITE.lat + 0.1)
    texts = {}
    for overlap in (True, False):
        output = tmp_path / f"{overlap}.pdf"
        render_map(
            chart, SHEET, [SITE, neighbour], GlideSettings(), replace(PAGE, language="en", overlap=overlap), output
        )
        texts[overlap] = drawn_text(output)
    assert "Black dots" in texts[False]
    assert "Black dots" not in texts[True]
    # The circles have 1250, 1750, 2250 and 2750 m, so any other altitude is on the line.
    on_line = {int(m) for m in re.findall(r"10: (\d+)", texts[False])} - {1250, 1750, 2250, 2750}
    # 5.6 km from both, 447 m high, with a 300 m margin.
    assert on_line == {1310}


@pytest.fixture
def ridge(tmp_path: Path) -> Ground:
    """A north-south ridge 9.8 km east of the site, low enough for glide ratio 10 and not for 20."""
    heights = np.full((240, 320), 200)
    heights[:, 204:206] = 1400
    return Ground(write_xcm(tmp_path / "ridge.xcm", heights, 1.6, 43.7), 100)


def test_terrain_cuts_circles_and_leaves_the_glide_ratio_that_works(chart: Path, tmp_path: Path, ridge: Ground) -> None:
    page = replace(PAGE, language="en", ground=ridge)
    output = tmp_path / "map.pdf"
    assert render_map(chart, SHEET, [SITE], GlideSettings(), page, output) == []
    text = drawn_text(output)
    # Each circle behind the ridge is labelled twice: with both altitudes, and with the only one that works.
    assert len(re.findall(r"10: 1750", text)) == 2
    assert len(re.findall(r"20: 1250", text)) == 1
    assert len(re.findall(r"10: 1250", text)) == 1
    assert "within 100 m of the ground \\(ridge.xcm\\)" in text
    assert "ignore terrain" not in text
    # Dots for the part that is not good for every glide ratio.
    assert "[1.5 2.5] 0 d" in text


def test_circles_are_whole_or_cut_exactly_at_the_ridge(ridge: Ground) -> None:
    settings = GlideSettings()
    layout = Layout(PAGE, SHEET)
    (reach,) = ridge.limits([SITE], settings, CIRCLE_POINTS).values()
    circles = {circle.radius_km: circle for circle in circles_for(SITE, settings)}
    near = _rings(layout, SITE, circles[5], reach, lambda _: True)
    assert [ring.partial for ring in near] == [False]
    assert near[0].is_whole(near[0].arcs[0])
    both, one = _rings(layout, SITE, circles[15], reach, lambda _: True)
    assert (both.partial, one.partial) == (False, True)
    assert list(one.circle.altitudes) == [10]
    (arc,) = one.arcs
    east = CIRCLE_POINTS // 4
    assert east in arc
    # The ridge hides what is more than 9.6 km east: 50 degrees on both sides, on a circle of 15 km.
    assert len(arc) / POINTS_PER_DEGREE == pytest.approx(100, abs=3)


def test_terrain_everywhere_leaves_no_circles(chart: Path, tmp_path: Path) -> None:
    ground = Ground(write_xcm(tmp_path / "high.xcm", np.full((240, 320), 2000), 1.6, 43.7), 100)
    for overlap in (True, False):
        page = replace(PAGE, ground=ground, overlap=overlap)
        warnings = render_map(chart, SHEET, [SITE], GlideSettings(), page, tmp_path / "map.pdf")
        assert [str(w) for w in warnings] == [
            "Montagne Noire: no circles, because of the terrain or of sites nearby that need less"
        ]


def test_terrain_file_of_another_place(chart: Path, tmp_path: Path) -> None:
    ground = Ground(write_xcm(tmp_path / "far.xcm", np.full((64, 64), 200), 6, 45), 100)
    warnings = render_map(chart, SHEET, [SITE], GlideSettings(), replace(PAGE, ground=ground), tmp_path / "map.pdf")
    assert "does not cover all of its circles" in warnings[0]


def test_whole_area_with_terrain_gives_the_lowest_glide_ratio_only(chart: Path, tmp_path: Path) -> None:
    ground = Ground(write_xcm(tmp_path / "flat.xcm", np.full((240, 320), 100), 1.6, 43.7), 100)
    outline = circle_outline(SITE, 8, 6)[:-1]
    around = [replace(SITE, name=f"N{n}", code="", lat=lat, lon=lon) for n, (lon, lat) in enumerate(outline)]
    page = replace(PAGE, overlap=False, whole_area=True, ground=ground, scale=100_000)
    output = tmp_path / "map.pdf"
    render_map(chart, SHEET, [SITE, *around], GlideSettings(), page, output)
    text = drawn_text(output)
    assert "toute la zone:" in text
    after = text[text.index("toute la zone:") :]
    assert re.findall(r"(\d+): \d+", after)[0] == "10"
    assert "20:" not in after[: after.index("BT") if "BT" in after else 200]


def test_dots_leave_out_a_glide_ratio_that_the_terrain_blocks() -> None:
    layout = Layout(PAGE, SHEET)
    settings = GlideSettings()
    # At glide ratio 20 the ground lets nobody reach the first site from more than 8 km.
    reach = Reach({10: [20] * 4, 20: [8] * 4}, known=True)
    sites = [Contender(35, 25, 300, reach), Contender(47, 25, 300)]
    marks = marked_points(layout, shared_stretches(layout, Territories(sites, 10, 20), settings), settings)
    # 6 km from both in the middle, and 20 km at the ends.
    assert [list(marked.altitudes_m) for marked in marks] == [[10, 20], [10], [10]]


def test_airspace_cuts_circles_and_is_explained(chart: Path, tmp_path: Path) -> None:
    low = Ground(write_xcm(tmp_path / "low.xcm", np.full((240, 320), 200), 1.6, 43.7), 50)
    output = tmp_path / "map.pdf"

    def drawn(*zones: str) -> tuple[list[str], str]:
        path = write_airspace(tmp_path / "zones.txt", *zones)
        ground = replace(low, airspace=Airspace(path, allowed_zones=frozenset({"MINE"})))
        page = replace(PAGE, language="en", ground=ground, overlap=False, whole_area=True)
        return [str(one) for one in render_map(chart, SHEET, [SITE], GlideSettings(), page, output)], drawn_text(output)

    warnings, text = drawn(zone())
    assert warnings == []
    assert "airspace other than E, G, RMZ, MINE" in text
    assert "QNH 1013 hPa" in text
    assert "the airspace above their altitude" in text
    # One altitude for the whole area could be inside a zone.
    assert "whole area" not in text
    warnings, _ = drawn(zone("CTR", outline=AROUND))
    assert warnings == ["Montagne Noire: no circles. Blocked airspace close to it: CTR"]
