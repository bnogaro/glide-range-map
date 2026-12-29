import cmath
import math
from dataclasses import replace
from pathlib import Path

import pikepdf
import pytest
from pyproj import Transformer

from glide_range_map.charts import KNOWN_SHEETS, ChartError, ChartSheet
from glide_range_map.glide import GlideSettings
from glide_range_map.gui.preview import render_page
from glide_range_map.placement import ControlPoint, extract_page, page_sizes, parse_degrees, place
from glide_range_map.render import Layout, PageSettings, Place, render_map
from glide_range_map.sites import LandingSite, SiteKind

TOULOUSE = next(sheet for sheet in KNOWN_SHEETS.values() if "Toulouse" in sheet.title)
SIZE = TOULOUSE.width_pt, TOULOUSE.height_pt
# The symbols measured on the PDF, as in test_charts.py.
LFMG = ControlPoint("LFMG", 1.98917, 43.40638, 1874.9, 1387.8)
LFBA = ControlPoint("LFBA", 0.59055, 44.17472, 619.7, 392.3)
LFCR = ControlPoint("LFCR", 2.48333, 44.40750, 2337.2, 130.9)
LFCN = ControlPoint("LFCN", -0.03472, 43.76888, 33.3, 883.8)
LFDJ = ControlPoint("LFDJ", 1.69583, 43.09055, 1598.9, 1781.6)
LFMZ = ControlPoint("LFMZ", 2.73278, 43.17500, 2557.3, 1684.7)
AROUND = [LFBA, LFCR, LFDJ, LFMZ]


def printed(crs: str, metres_per_point: float, turn: float = 0) -> list[ControlPoint]:
    """The same places as on a chart drawn in another projection, with its corner at LFCN's longitude."""
    transformer = Transformer.from_crs("EPSG:4326", crs, always_xy=True)
    corner = complex(*transformer.transform(-0.1, 44.6))
    points = []
    for point in (*AROUND, LFMG, LFCN):
        z = (complex(*transformer.transform(point.lon, point.lat)) - corner) / cmath.rect(metres_per_point, turn)
        points.append(replace(point, x=z.real, y=-z.imag))
    return points


def test_four_symbols_place_the_toulouse_chart_as_measured() -> None:
    placement = place(AROUND, *SIZE)
    assert placement is not None
    assert placement.problem() is None
    assert placement.printed_scale(AROUND) == pytest.approx(250_000, rel=0.001)
    sheet = placement.sheet("Mine", *SIZE)
    assert (sheet.crs, sheet.title, sheet.valid_from) == ("EPSG:2154", "Mine", None)
    for found, measured in zip(sheet.corners, TOULOUSE.corners, strict=True):
        # 0.5 mm on paper is 125 m on the ground.
        assert math.dist(found, measured) < 125


@pytest.mark.parametrize(
    ("crs", "turn"),
    [
        ("EPSG:3857", 0),
        ("EPSG:32631", 0),
        ("EPSG:2154", 0.3),
        ("+proj=lcc +lat_1=43 +lat_2=44 +lat_0=43.5 +lon_0=2", 0),
    ],
)
def test_other_projections_and_tilted_pages_fit_too(crs: str, turn: float) -> None:
    points = printed(crs, 88, turn)
    placement = place(points, *SIZE)
    assert placement is not None
    assert placement.problem() is None
    sheet = placement.sheet("", *SIZE)
    for point in points:
        x, y = sheet.to_page(*sheet.transformer().transform(point.lon, point.lat))
        # 3 points are 1 mm on paper.
        assert math.dist((x, y), (point.x, point.y)) < 3


def test_a_wrong_point_is_refused() -> None:
    # 8 points are 3 mm on paper, 700 m on the ground.
    points = [*AROUND, LFMG, replace(LFCN, y=LFCN.y + 8)]
    placement = place(points, *SIZE)
    assert placement is not None
    assert "from where the others put it" in str(placement.problem())
    assert max(range(6), key=lambda n: placement.errors_mm[n] or 0) == 5


def test_two_sites_swapped_are_refused() -> None:
    swapped = [replace(LFBA, x=LFCR.x, y=LFCR.y), replace(LFCR, x=LFBA.x, y=LFBA.y), LFDJ, LFMZ, LFMG]
    placement = place(swapped, *SIZE)
    assert placement is not None
    assert placement.problem() is not None


def test_points_close_together_are_refused() -> None:
    sheet = TOULOUSE
    points = []
    for x, y in ((1800, 1300), (1900, 1300), (1800, 1400), (1900, 1400)):
        lon, lat = sheet.transformer().transform(*sheet.to_projected(x, y), direction="INVERSE")
        points.append(ControlPoint("", lon, lat, x, y))
    placement = place(points, *SIZE)
    assert placement is not None
    assert "too close together" in str(placement.problem())


def test_too_few_points() -> None:
    assert place([], *SIZE) is None
    assert place([LFMG], *SIZE) is None
    assert place([LFMG, replace(LFMG, name="again")], *SIZE) is None
    two, three = place(AROUND[:2], *SIZE), place(AROUND[:3], *SIZE)
    assert two is not None
    assert three is not None
    assert two.errors_mm == [None, None]
    assert str(two.problem()) == "points still needed: 2"
    assert str(three.problem()) == "points still needed: 1"


def test_a_page_and_its_position_agree_both_ways() -> None:
    sheet = replace(TOULOUSE, turn=0.2)
    assert sheet.to_page(*sheet.to_projected(100, 700)) == pytest.approx((100, 700))
    assert sheet.holds(*sheet.to_projected(1, 1))
    assert not sheet.holds(*sheet.to_projected(-1, 1))


@pytest.mark.parametrize("turn", [0, 0.3])
def test_a_placed_chart_lines_up_with_the_circles(tmp_path: Path, turn: float) -> None:
    chart, output = tmp_path / "chart.pdf", tmp_path / "map.pdf"
    with pikepdf.new() as pdf:
        pdf.add_blank_page(page_size=SIZE)
        pdf.save(chart)
    points = printed("EPSG:3857", 88, turn)
    placement = place(points, *SIZE)
    assert placement is not None
    sheet = placement.sheet("Mine", *SIZE)
    point = points[4]
    site = LandingSite("Montagne Noire", "LFMG", point.lat, point.lon, 447, SiteKind.GLIDING_AIRFIELD)
    page = PageSettings(centre=Place(point.lon, point.lat), created=TOULOUSE.valid_from, scale=250_000)  # ty: ignore[invalid-argument-type]  the known sheet has a date
    render_map(chart, sheet, [site], GlideSettings(), page, output)
    with pikepdf.open(output) as pdf:
        a, b, c, d, e, f = next(
            [float(value) for value in instruction.operands]
            for instruction in pikepdf.parse_content_stream(pdf.pages[0])
            if str(instruction.operator) == "cm"
        )
    x, y = point.x, SIZE[1] - point.y
    layout = Layout(page, sheet)
    # The printed symbol ends up in the middle of its circles, within 1 mm.
    assert math.dist((a * x + c * y + e, b * x + d * y + f), layout.from_geographic(point.lon, point.lat)) < 3
    # Web maps stretch distances: 10 km must still be 40 mm on the paper.
    north = layout.from_geographic(point.lon, point.lat + 10_000 / 111_100)
    centre = layout.from_geographic(point.lon, point.lat)
    assert math.dist(north, centre) * 25.4 / 72 == pytest.approx(40, rel=0.003)


def test_the_chosen_page_is_kept_upright(tmp_path: Path) -> None:
    source, output = tmp_path / "source.pdf", tmp_path / "page.pdf"
    with pikepdf.new() as pdf:
        pdf.add_blank_page(page_size=(100, 100))
        pdf.add_blank_page(page_size=(300, 200))
        pdf.pages[1].obj.Rotate = 90
        pdf.pages[1].obj.CropBox = pikepdf.Array([10, 10, 290, 190])
        pdf.save(source)
    assert page_sizes(source) == [(100, 100), (180, 280)]
    extract_page(source, 1, output)
    assert page_sizes(output) == [(180, 280)]


def test_the_picture_to_click_on_leaves_out_what_the_printer_cuts_off(tmp_path: Path) -> None:
    path = tmp_path / "chart.pdf"
    with pikepdf.new() as pdf:
        pdf.add_blank_page(page_size=(300, 200))
        # A black square whose middle is 60 points from the left of the trimmed page and 50 from its top.
        pdf.pages[0].obj.Contents = pdf.make_stream(b"65 125 10 10 re f")
        pdf.pages[0].obj.TrimBox = pikepdf.Array([10, 20, 290, 180])
        pdf.save(path)
    picture = render_page(path, 0).convert("L")
    scale = picture.width / page_sizes(path)[0][0]
    assert picture.size == (pytest.approx(280 * scale, abs=1), pytest.approx(160 * scale, abs=1))
    black = picture.point(lambda grey: 255 if grey < 128 else 0).getbbox()
    assert black
    left, top, right, bottom = black
    assert ((left + right) / 2 / scale, (top + bottom) / 2 / scale) == pytest.approx((60, 50), abs=0.5)


def test_files_that_cannot_be_opened(tmp_path: Path) -> None:
    path = tmp_path / "chart.pdf"
    path.write_bytes(b"hello")
    with pytest.raises(ChartError, match="not a PDF"):
        page_sizes(path)
    with pikepdf.new() as pdf:
        pdf.add_blank_page()
        pdf.save(path, encryption=pikepdf.Encryption(owner="a", user="b"))
    with pytest.raises(ChartError, match="password"):
        page_sizes(path)


@pytest.mark.parametrize(
    ("text", "degrees"),
    [
        ("43.5", 43.5),
        ("43,5", 43.5),
        ("43°30'", 43.5),
        ("43 30 36 N", 43.51),
        ("N43°30.6'", 43.51),
        ("2°15'O", -2.25),
        ("W 2 15", -2.25),
        ("-1.25", -1.25),
        ("0°30′00″E", 0.5),  # noqa: RUF001  the real signs for minutes and seconds
    ],
)
def test_positions_as_people_write_them(text: str, degrees: float) -> None:
    assert parse_degrees(text, 90) == pytest.approx(degrees)


@pytest.mark.parametrize("text", ["", "north", "43°75'", "95", "43 30 30 30", "1.2.3"])
def test_what_is_not_a_position(text: str) -> None:
    with pytest.raises(ValueError, match="not a position"):
        parse_degrees(text, 90)


def test_a_known_sheet_has_square_corners() -> None:
    assert isinstance(TOULOUSE, ChartSheet)
    (west, south), _, (east, north), _ = TOULOUSE.corners
    assert (west, north) == (TOULOUSE.east, TOULOUSE.north)
    assert east - west == pytest.approx(TOULOUSE.width_pt * TOULOUSE.metres_per_point)
    assert north - south == pytest.approx(TOULOUSE.height_pt * TOULOUSE.metres_per_point)
