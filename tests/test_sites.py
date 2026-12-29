import zipfile
from pathlib import Path

import pytest

from glide_range_map.sites import (
    LandingSite,
    SiteFileError,
    SiteKind,
    find_duplicates,
    parse_cup,
    read_sites,
)

SAMPLE = Path(__file__).parent / "data" / "sample.cup"
HEADER = "name,code,country,lat,lon,elev,style\n"


def site(name: str = "A", lat: float = 44.0, lon: float = 6.0, elevation_m: float | None = 500.0) -> LandingSite:
    return LandingSite(name, "", lat, lon, elevation_m, SiteKind.OUTLANDING)


def test_keeps_only_landable_points() -> None:
    loaded = read_sites(SAMPLE)
    assert [s.code for s in loaded.sites] == ["TST1", "TST2", "TST3", "TST4"]
    assert loaded.not_landable == 1


def test_reads_position_and_details() -> None:
    airfield = read_sites(SAMPLE).sites[0]
    assert airfield.lat == pytest.approx(44 + 17.25 / 60)
    assert airfield.lon == pytest.approx(5 + 55.783 / 60)
    assert airfield.elevation_m == 540
    assert airfield.kind is SiteKind.PAVED_AIRFIELD
    assert airfield.description == "Hard runway, 170/350"


def test_reports_skipped_lines() -> None:
    skipped = read_sites(SAMPLE).skipped
    assert [s.line_number for s in skipped] == [2, 8]
    assert "latitude" in skipped[1].reason


def test_converts_feet() -> None:
    assert read_sites(SAMPLE).sites[1].elevation_m == pytest.approx(609.6)


def test_missing_or_zero_elevation_is_unknown() -> None:
    assert [s.elevation_m for s in read_sites(SAMPLE).sites[2:]] == [None, None]


def test_south_and_west_are_negative() -> None:
    row = "A,,AR,3330.000S,07030.000W,500m,3"
    loaded = parse_cup(HEADER + row).sites[0]
    assert (loaded.lat, loaded.lon) == (-33.5, -70.5)


def test_column_order_is_free() -> None:
    text = "lat,lon,elev,name,style\n4400.000N,00600.000E,500m,A,3\n"
    assert parse_cup(text).sites[0].name == "A"


def test_file_without_header() -> None:
    text = '"A","A1",FR,4400.000N,00600.000E,500.0m,3,110,300.0m,,"note"\n'
    assert parse_cup(text).sites[0].description == "note"


def test_stray_quote_does_not_hide_the_next_site() -> None:
    text = HEADER + '"A,,FR,4400.000N,00600.000E,500m,3\nB,,FR,4400.000N,00600.000E,500m,3'
    loaded = parse_cup(text)
    assert [s.name for s in loaded.sites] == ["B"]
    assert len(loaded.skipped) == 1


def test_missing_column_is_an_error() -> None:
    with pytest.raises(SiteFileError, match="elev"):
        parse_cup("name,lat,lon,style\nA,4400.000N,00600.000E,3\n")


def test_legacy_encoding(tmp_path: Path) -> None:
    path = tmp_path / "old.cup"
    text = HEADER + "Céreste,,FR,4400.000N,00600.000E,500m,3\n"
    path.write_bytes(text.encode("cp1252"))
    assert read_sites(path).sites[0].name == "Céreste"


def test_cupx_with_pictures_first(tmp_path: Path) -> None:
    pictures, points = tmp_path / "pics.zip", tmp_path / "points.zip"
    with zipfile.ZipFile(pictures, "w") as archive:
        archive.writestr("pics/a.jpg", b"not a real picture")
    with zipfile.ZipFile(points, "w") as archive:
        archive.write(SAMPLE, "POINTS.CUP")
    path = tmp_path / "sample.cupx"
    path.write_bytes(pictures.read_bytes() + points.read_bytes())
    assert len(read_sites(path).sites) == 4


def test_invalid_cupx(tmp_path: Path) -> None:
    path = tmp_path / "bad.cupx"
    path.write_bytes(b"nothing here")
    with pytest.raises(SiteFileError):
        read_sites(path)


def test_duplicates_pair_the_closest_sites_once() -> None:
    a = site("A")
    near, nearer = site("near", lat=44.005), site("nearer", lat=44.001)
    pairs = find_duplicates([a], [near, nearer, site("far", lat=44.1)])
    assert [(p.first.name, p.second.name) for p in pairs] == [("A", "nearer")]
    assert pairs[0].distance_m == pytest.approx(111, abs=1)


@pytest.mark.parametrize(
    ("first", "second", "expected"),
    [(670, 750, 750), (750, 670, 750), (None, 670, 670), (None, None, None)],
)
def test_merge_keeps_the_higher_elevation(first: float | None, second: float | None, expected: float | None) -> None:
    pair = find_duplicates([site("A", elevation_m=first)], [site("B", elevation_m=second)])
    assert pair[0].merged() == site("A", elevation_m=expected)


def test_cupx_without_points(tmp_path: Path) -> None:
    path = tmp_path / "pictures.cupx"
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("pics/a.jpg", b"not a real picture")
    with pytest.raises(SiteFileError, match=r"no POINTS\.CUP"):
        read_sites(path)


def test_stops_at_the_task_section() -> None:
    row = "A,,FR,4400.000N,00600.000E,500m,3\n"
    loaded = parse_cup(HEADER + "\n" + row + "-----Related Tasks-----\n" + row)
    assert len(loaded.sites) == 1
    assert loaded.skipped == []
