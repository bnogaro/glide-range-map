from dataclasses import replace
from datetime import date
from pathlib import Path

import pikepdf
import pytest
from reportlab.lib.units import mm
from reportlab.pdfgen.canvas import Canvas

from glide_range_map.charts import ChartSheet
from glide_range_map.glide import GlideSettings, Unit, circle_outline
from glide_range_map.render import BLACK, Label, LabelPlacer, Layout, PageSettings, render_map
from glide_range_map.sites import LandingSite, SiteKind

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
    on_chart = (east - SHEET.bounds[0]) / SHEET.metres_per_point, (north - SHEET.bounds[1]) / SHEET.metres_per_point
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
