import math
import zipfile
from pathlib import Path

import numpy as np
import pytest
from terrain_files import STEP, write_xcm

from glide_range_map.glide import GlideSettings
from glide_range_map.sites import WGS84, LandingSite, SiteKind
from glide_range_map.terrain import (
    TOO_HIGH,
    Box,
    Ground,
    Terrain,
    TerrainError,
    check_terrain,
    find_reach,
    read_terrain,
)

SITE = LandingSite("Montagne Noire", "LFMG", 43.40638, 1.98917, 447, SiteKind.GLIDING_AIRFIELD)
WEST, NORTH = 1.6, 43.7
# Glide ratio 10 arrives 747 m high and gains 100 m each kilometre, glide ratio 20 only 50 m.
SETTINGS = GlideSettings()


def flat(height_m: float = 200) -> np.ndarray:
    return np.full((240, 320), height_m)


def wall(height_m: float, lon: float = 2.11) -> np.ndarray:
    """A ridge from north to south, 1.5 to 2 cells wide, 9.8 km east of the site."""
    heights = flat()
    column = round((lon - WEST) / STEP)
    heights[:, column : column + 2] = height_m
    return heights


def terrain(heights: np.ndarray) -> Terrain:
    return Terrain(heights, WEST, NORTH, STEP, STEP)


def limits(heights: np.ndarray, clearance_m: float = 100) -> dict[float, list[float]]:
    reach = find_reach(SITE, terrain(heights), SETTINGS, clearance_m, 360)
    assert reach is not None
    assert reach.known
    return {ratio: list(values) for ratio, values in reach.limits_km.items()}


def test_low_ground_blocks_nothing() -> None:
    assert limits(flat()) == {10: [20] * 360, 20: [20] * 360}


def test_a_ridge_blocks_everything_behind_it() -> None:
    found = limits(wall(3000))
    for ratio in (10, 20):
        # East, up to the ridge. West, freely.
        assert 9 < found[ratio][90] < 9.9
        assert found[ratio][270] == 20


def test_a_lower_glide_ratio_clears_a_ridge_that_another_does_not() -> None:
    # 9.5 km away, glide ratio 10 is at 1700 m and glide ratio 20 at 1220 m.
    found = limits(wall(1400))
    assert found[10][90] == 20
    assert found[20][90] < 9.9


def test_the_clearance_counts() -> None:
    assert limits(wall(1450), 100)[10][90] == 20
    assert limits(wall(1450), 300)[10][90] < 9.9


def test_ground_too_close_to_the_site_itself() -> None:
    assert limits(flat(700)) == {10: [-1] * 360, 20: [-1] * 360}


def test_no_elevation_no_reach() -> None:
    site = LandingSite("Unknown", "", 43.4, 2, None, SiteKind.OUTLANDING)
    assert find_reach(site, terrain(flat()), SETTINGS, 100, 360) is None


def test_ground_that_the_file_leaves_out_is_not_crossed() -> None:
    small = Terrain(flat()[:, :200], WEST, NORTH, STEP, STEP)
    reach = find_reach(SITE, small, SETTINGS, 100, 360)
    assert reach is not None
    assert not reach.known
    assert reach.limit_km(10, 90) < 10
    assert reach.limit_km(10, 270) == 20


def test_every_clear_glide_stays_above_the_ground() -> None:
    hills = np.random.default_rng(1).integers(200, 1300, (240, 320))
    reach = find_reach(SITE, terrain(hills), SETTINGS, 100, 72)
    assert reach is not None
    for index in range(72):
        for ratio in SETTINGS.glide_ratios:
            limit = reach.limits_km[ratio][index]
            for metres in range(0, max(0, round(limit * 1000)), 50):
                lon, lat, _ = WGS84.fwd(SITE.lon, SITE.lat, index * 5, metres)
                nearest = hills[round((NORTH - lat) / STEP), round((lon - WEST) / STEP)]
                assert nearest + 100 <= 747 + metres / ratio + 1


def test_limit_between_two_bearings_is_the_shorter() -> None:
    reach = find_reach(SITE, terrain(wall(3000)), SETTINGS, 100, 4)
    assert reach is not None
    assert reach.limit_km(10, 45) == reach.limit_km(10, 90) < 10
    assert reach.limit_km(10, -90) == 20


def test_reads_a_map_file(tmp_path: Path) -> None:
    heights = np.random.default_rng(1).integers(-10, 4000, (240, 320))
    heights[0, 0] = -31744  # the sea
    heights[0, 1] = -32768  # not known
    path = write_xcm(tmp_path / "map.xcm", heights, WEST, NORTH)
    found = read_terrain(path)
    assert (found.west, found.north, found.step_lon, found.step_lat) == (WEST, NORTH, STEP, STEP)
    assert found.heights_m[0, 0] == 0
    assert found.heights_m[0, 1] == TOO_HIGH
    assert (found.heights_m[1:] == heights[1:]).all()


def test_reads_only_the_tiles_around_a_box(tmp_path: Path) -> None:
    heights = np.random.default_rng(1).integers(0, 4000, (240, 320))
    path = write_xcm(tmp_path / "map.xcm", heights, WEST, NORTH)
    whole = read_terrain(path)
    part = read_terrain(path, Box(1.9, 43.4, 2.0, 43.45))
    assert part.heights_m.shape == (64, 128)
    lons, lats = np.meshgrid(np.linspace(1.9001, 1.9999, 50), np.linspace(43.4, 43.45, 50))
    assert (part.highest_m(lons, lats) == whole.highest_m(lons, lats)).all()
    assert (part.highest_m(lons, lats) < TOO_HIGH).all()


def test_a_box_elsewhere_has_no_known_ground(tmp_path: Path) -> None:
    path = write_xcm(tmp_path / "map.xcm", flat(), WEST, NORTH)
    check_terrain(path)
    assert (read_terrain(path, Box(6, 45, 7, 46)).highest_m(np.array([6.5]), np.array([45.5])) == TOO_HIGH).all()


@pytest.mark.parametrize("world", ["1 2 3", "0.1 0.2 0 -0.1 1 43", "0.1 0 0 0.1 1 43", "a b c d e f"])
def test_a_position_that_cannot_be_used(tmp_path: Path, world: str) -> None:
    path = write_xcm(tmp_path / "map.xcm", flat(), WEST, NORTH, world)
    with pytest.raises(TerrainError, match="no terrain found"):
        check_terrain(path)


def test_files_without_terrain(tmp_path: Path) -> None:
    path = tmp_path / "map.xcm"
    with pytest.raises(TerrainError):
        check_terrain(path)
    path.write_bytes(b"hello")
    with pytest.raises(TerrainError):
        check_terrain(path)
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("info.txt", "")
    with pytest.raises(TerrainError):
        check_terrain(path)
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("terrain.jp2", b"\xff\x4f\xff\x51" + bytes(60))
        archive.writestr("terrain.j2w", "0.1 0 0 -0.1 1 43")
    with pytest.raises(TerrainError):
        check_terrain(path)


def test_ground_reads_enough_for_all_circles(tmp_path: Path) -> None:
    path = write_xcm(tmp_path / "map.xcm", wall(1400), WEST, NORTH)
    ground = Ground(path, 100)
    unknown = LandingSite("Unknown", "", 43.4, 2, None, SiteKind.OUTLANDING)
    (reach,) = ground.limits([SITE, unknown], SETTINGS, 360).values()
    assert reach.known
    assert {ratio: list(values) for ratio, values in reach.limits_km.items()} == limits(wall(1400))
    assert not ground.limits([], SETTINGS, 360)


@pytest.mark.parametrize("clearance_m", [-1, 301, math.nan])
def test_clearance_must_fit_in_the_margin(tmp_path: Path, clearance_m: float) -> None:
    with pytest.raises(ValueError, match="between zero and the margin"):
        Ground(tmp_path / "map.xcm", clearance_m).limits([SITE], SETTINGS, 360)
