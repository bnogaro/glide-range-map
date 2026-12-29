from pathlib import Path

import pytest

from glide_range_map.cli import main

SAMPLE = str(Path(__file__).parent / "data" / "sample.cup")


def test_prints_altitudes(capsys: pytest.CaptureFixture[str]) -> None:
    assert main([SAMPLE, "--site", "airfield"]) == 0
    assert "10 km   glide 10: 1840 m   glide 20: 1340 m" in capsys.readouterr().out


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
