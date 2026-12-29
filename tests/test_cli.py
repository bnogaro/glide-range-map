import hashlib
from pathlib import Path

import numpy as np
import pytest
from airspace_files import write_airspace, zone
from reportlab.pdfgen.canvas import Canvas
from terrain_files import write_xcm

from glide_range_map.charts import KNOWN_SHEETS
from glide_range_map.cli import main

SAMPLE = str(Path(__file__).parent / "data" / "sample.cup")


def test_prints_altitudes(capsys: pytest.CaptureFixture[str]) -> None:
    assert main([SAMPLE, "--site", "airfield"]) == 0
    assert "10 km   glide 10: 1840 m   glide 20: 1340 m" in capsys.readouterr().out


def test_several_sites(capsys: pytest.CaptureFixture[str]) -> None:
    main([SAMPLE, "--site", "airfield", "tst2"])
    printed = capsys.readouterr().out
    assert "Test Airfield" in printed
    assert "Test Field" in printed
    assert "Zero Elevation" not in printed


def test_says_when_the_elevation_is_unknown(capsys: pytest.CaptureFixture[str]) -> None:
    main([SAMPLE])
    assert "No Elevation: elevation unknown, no circles" in capsys.readouterr().out


def test_same_file_twice_is_merged(capsys: pytest.CaptureFixture[str]) -> None:
    main([SAMPLE, SAMPLE])
    assert capsys.readouterr().out.count("Test Airfield") == 1


def test_missing_file(capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["missing.cup"]) == 1
    assert "Error" in capsys.readouterr().err


def test_file_without_landing_sites(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    path = tmp_path / "castles.cup"
    path.write_text("name,lat,lon,elev,style\nCastle,4400.000N,00600.000E,500m,15\n", encoding="utf-8")
    assert main([str(path)]) == 1
    assert "no landing site found" in capsys.readouterr().err


def test_differing_elevations_are_noted(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    paths = []
    for name, elevation in (("a.cup", 670), ("b.cup", 750)):
        path = tmp_path / name
        path.write_text(f"name,lat,lon,elev,style\nNossage,4400.000N,00600.000E,{elevation}m,3\n", encoding="utf-8")
        paths.append(str(path))
    main(paths)
    printed = capsys.readouterr()
    assert "Nossage: elevations differ by 80 m, using the higher one" in printed.err
    assert "Nossage (750 m)" in printed.out


@pytest.fixture
def chart(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> str:
    """A blank stand-in for the Toulouse chart, which has no airfield of the sample file."""
    path = tmp_path / "chart.pdf"
    sheet = next(iter(KNOWN_SHEETS.values()))
    canvas = Canvas(str(path), pagesize=(sheet.width_pt, sheet.height_pt))
    for _ in range(sheet.page + 1):
        canvas.showPage()
    canvas.save()
    monkeypatch.setitem(KNOWN_SHEETS, hashlib.sha256(path.read_bytes()).hexdigest(), sheet)
    return str(path)


def test_writes_a_map(chart: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    output = tmp_path / "out.pdf"
    assert main([SAMPLE, "--chart", chart, "--output", str(output), "--centre", "tst1", "--no-overlap"]) == 0
    printed = capsys.readouterr()
    assert output.exists()
    assert "print it at 100%" in printed.out
    assert "does not cover the whole map" in printed.err


def test_unknown_centre(chart: str, capsys: pytest.CaptureFixture[str]) -> None:
    assert main([SAMPLE, "--chart", chart, "--centre", "nowhere"]) == 1
    assert "no site to put at the centre" in capsys.readouterr().err


def test_whole_area_needs_the_split_display(capsys: pytest.CaptureFixture[str]) -> None:
    with pytest.raises(SystemExit):
        main([SAMPLE, "--whole-area"])
    assert "only works with --no-overlap" in capsys.readouterr().err


def test_map_with_terrain(chart: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    terrain = write_xcm(tmp_path / "flat.xcm", np.full((64, 64), 100), 5, 45)
    output = tmp_path / "map.pdf"
    options = ["--chart", chart, "--terrain", str(terrain), "--output", str(output)]
    assert main([SAMPLE, *options]) == 0
    assert output.exists()
    assert main([SAMPLE, *options, "--clearance", "400"]) == 1
    assert "between zero and the margin" in capsys.readouterr().err


def test_terrain_needs_a_map(capsys: pytest.CaptureFixture[str]) -> None:
    # Altitudes printed as text would ignore it.
    with pytest.raises(SystemExit):
        main([SAMPLE, "--terrain", "map.xcm"])
    assert "only works with --chart" in capsys.readouterr().err


def test_map_with_airspace(chart: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    terrain = write_xcm(tmp_path / "flat.xcm", np.full((64, 64), 100), 5, 45)
    airspace = write_airspace(tmp_path / "zones.txt", zone("TMA 1"))
    options = ["--chart", chart, "--terrain", str(terrain), "--output", str(tmp_path / "map.pdf")]
    options += ["--airspace", str(airspace), "--allow", "E", "G", "D"]
    assert main([SAMPLE, *options, "--allow-zone", "TMA 1"]) == 0
    assert main([SAMPLE, *options, "--allow-zone", "TMA 2"]) == 1
    assert "no zone named TMA 2" in capsys.readouterr().err
    assert main([SAMPLE, *options, "--qnh", "29"]) == 1
    assert "pressure must be between" in capsys.readouterr().err


def test_airspace_needs_the_terrain(capsys: pytest.CaptureFixture[str]) -> None:
    with pytest.raises(SystemExit):
        main([SAMPLE, "--chart", "chart.pdf", "--airspace", "zones.txt"])
    assert "--airspace needs --terrain" in capsys.readouterr().err
