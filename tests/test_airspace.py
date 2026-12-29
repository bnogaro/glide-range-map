import math
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np
import pytest
from airspace_files import AROUND, write_airspace, zone
from terrain_files import STEP

from glide_range_map.airspace import (
    ALLOWED,
    HIGHEST_QNH,
    LOWEST_QNH,
    Airspace,
    AirspaceError,
    Base,
    Grid,
    Limit,
    Zone,
    read_airspace,
)
from glide_range_map.glide import GlideSettings
from glide_range_map.sites import WGS84, LandingSite, SiteKind
from glide_range_map.terrain import Reach, Terrain, find_reach

SITE = LandingSite("Montagne Noire", "LFMG", 43.40638, 1.98917, 447, SiteKind.GLIDING_AIRFIELD)
# Glide ratio 10 is 1727 m high where the zone in the east begins, glide ratio 20 is 1237 m high.
SETTINGS = GlideSettings()
FREE = {10: 20, 20: 20}
EAST_BEARING, WEST_BEARING = 90, 270


def read(tmp_path: Path, text: str) -> list[Zone]:
    path = tmp_path / "airspace.txt"
    path.write_text(text, encoding="utf-8")
    return read_airspace(path)


def reach(tmp_path: Path, *zones: str, ground_m: float = 200, **options: Any) -> Reach:  # noqa: ANN401  passed on to Airspace
    terrain = Terrain(np.full((240, 320), ground_m), 1.6, 43.7, STEP, STEP)
    airspace = Airspace(write_airspace(tmp_path / "airspace.txt", *zones), **options)
    found = find_reach(SITE, terrain, SETTINGS, 50, 360, airspace.on(terrain.grid))
    assert found is not None
    return found


def limits(tmp_path: Path, *zones: str, bearing: int = EAST_BEARING, **options: Any) -> dict[float, float]:  # noqa: ANN401  the same
    return {ratio: km[bearing] for ratio, km in reach(tmp_path, *zones, **options).limits_km.items()}


# Reading


def test_reads_a_zone(tmp_path: Path) -> None:
    (found,) = read(tmp_path, zone("TMA * 1", floor="2500FT AMSL", ceiling="FL 65", more="AY TMA\nAF 121.250\n"))
    assert (found.name, found.group) == ("TMA * 1", "D")
    assert (found.floor.metres, found.floor.base) == (pytest.approx(762), Base.SEA)
    assert (found.ceiling.metres, found.ceiling.base) == (pytest.approx(1981.2), Base.PRESSURE)
    assert found.outline[0] == pytest.approx((2.11, 43.7))


@pytest.mark.parametrize(
    ("kind", "kind_type", "group"),
    [
        ("E", "", "E"),
        ("G", "TMA", "G"),
        ("D", "CTR", "D"),
        ("G", "R", "R"),
        ("G", "GSEC", "GSEC"),
        ("E", "RMZ", "RMZ"),
        ("CTR", "", "D"),
        ("W", "", "GSEC"),
        ("P", "", "P"),
        ("UNC", "", "OTHER"),
        ("G", "SOMETHING", "OTHER"),
    ],
)
def test_the_type_counts_before_the_class(tmp_path: Path, kind: str, kind_type: str, group: str) -> None:
    more = f"AY {kind_type}\n" if kind_type else ""
    assert read(tmp_path, zone(kind=kind, more=more))[0].group == group


@pytest.mark.parametrize(
    ("text", "limit"),
    [
        ("GND", Limit(-math.inf)),
        ("SFC", Limit(-math.inf)),
        ("0", Limit(-math.inf)),
        ("UNLIM", Limit(math.inf)),
        ("1000ft", Limit(304.8)),
        ("1000", Limit(304.8)),
        ("300M AMSL", Limit(300)),
        ("500FT AGL", Limit(152.4, Base.GROUND)),
        ("500 ASFC", Limit(152.4, Base.GROUND)),
        ("FL115", Limit(3505.2, Base.PRESSURE)),
    ],
)
def test_limits(tmp_path: Path, text: str, limit: Limit) -> None:
    found = read(tmp_path, zone(floor=text))[0].floor
    assert found.base is limit.base
    assert found.metres == pytest.approx(limit.metres)


def test_flight_levels_come_down_with_the_pressure() -> None:
    level = Limit(1981.2, Base.PRESSURE)
    ground = np.zeros(1)
    assert level.altitude_m(ground, 1013.25) == pytest.approx(1981.2)
    # About 8.3 m for each hectopascal.
    assert level.altitude_m(ground, 1003.25) == pytest.approx(1981.2 - 83, abs=2)


def test_circle(tmp_path: Path) -> None:
    (found,) = read(tmp_path, zone(outline=AROUND))
    centre = (1 + 59 / 60 + 21 / 3600, 43 + 24 / 60 + 23 / 3600)
    assert {round(WGS84.inv(*centre, *point)[2]) for point in found.outline} == {1852}


@pytest.mark.parametrize(
    ("turn", "arc", "count", "middle"),
    [
        ("", "DA 5,350,10", 11, 0),
        ("V D=-\n", "DA 5,10,350", 11, 0),
        ("V D=-\n", "DA 5,350,10", 171, 180),
        ("V D=+\n", "DB 43:05:00 N 002:00:00 E, 43:00:00 N 002:06:50 E", None, 45),
    ],
)
def test_arcs_turn_the_right_way(tmp_path: Path, turn: str, arc: str, count: int | None, middle: float) -> None:
    outline = f"V X=43:00:00 N 002:00:00 E\n{turn}{arc}\n"
    points = read(tmp_path, zone(outline=outline))[0].outline
    if count:
        assert len(points) == count
    bearing, _, metres = WGS84.inv(2, 43, *points[len(points) // 2])
    assert (bearing - middle + 180) % 360 - 180 == pytest.approx(0, abs=1.5)
    assert metres == pytest.approx(9260, rel=0.01)


def test_other_ways_to_write_the_same_zone(tmp_path: Path) -> None:
    expected = read(tmp_path, zone())
    assert read(tmp_path, zone().replace(" ", "\t", 1).lower().replace("wall", "WALL")) == expected
    # Decimal minutes, west and south.
    outline = "DP 10:30.000 S 002:30.000 W\nDP 11:00.0S 003:00.0W\nDP 12:00:00S 002:00:00W ; note\n"
    assert read(tmp_path, zone(outline=outline))[0].outline[0] == pytest.approx((-2.5, -10.5))


def test_a_tab_does_not_hide_the_next_zone(tmp_path: Path) -> None:
    assert [one.name for one in read(tmp_path, zone("ONE") + zone("TWO").replace("AC ", "AC\t"))] == ["ONE", "TWO"]


def test_reads_files_that_are_not_utf_8(tmp_path: Path) -> None:
    path = tmp_path / "old.txt"
    path.write_bytes(zone("Orléans").encode("cp1252"))
    assert read_airspace(path)[0].name == "Orléans"


@pytest.mark.parametrize(
    "broken",
    [
        zone(floor="ask the tower"),
        zone(outline="DP 43:42:00 N\n"),
        zone(outline="DC 5\n"),
        zone(outline="DP 43:42:00 N 002:06:36 E\n"),
        zone().replace("AL SFC\n", ""),
    ],
)
def test_an_unreadable_zone_is_never_left_out(tmp_path: Path, broken: str) -> None:
    with pytest.raises(AirspaceError, match="cannot be read"):
        read(tmp_path, zone() + broken + zone())


def test_a_file_without_airspace(tmp_path: Path) -> None:
    with pytest.raises(AirspaceError, match="no airspace found"):
        read(tmp_path, "hello\n")


# Glides


def test_a_blocked_zone_stops_the_glide(tmp_path: Path) -> None:
    for limit in limits(tmp_path, zone()).values():
        assert 9 < limit < 9.8
    assert limits(tmp_path, zone(), bearing=WEST_BEARING) == FREE


@pytest.mark.parametrize("kind", ALLOWED)
def test_flying_without_clearance_is_free(tmp_path: Path, kind: str) -> None:
    assert limits(tmp_path, zone(kind=kind)) == FREE


@pytest.mark.parametrize("kind", ["A", "B", "C", "D", "F", "R", "P", "Q", "GSEC", "TMZ", "UNKNOWN"])
def test_everything_else_is_blocked(tmp_path: Path, kind: str) -> None:
    assert max(limits(tmp_path, zone(kind=kind)).values()) < 9.8


def test_a_class_or_a_single_zone_can_be_allowed(tmp_path: Path) -> None:
    assert limits(tmp_path, zone(), allowed=frozenset("D")) == FREE
    assert limits(tmp_path, zone(), allowed_zones=frozenset({"WALL"})) == FREE
    assert max(limits(tmp_path, zone(), zone("OTHER"), allowed_zones=frozenset({"WALL"})).values()) < 9.8


def test_the_altitude_of_the_glide_decides(tmp_path: Path) -> None:
    # Above glide ratio 20, which climbs into it further out, and across glide ratio 10.
    found = limits(tmp_path, zone(floor="1500M AMSL"))
    assert found[10] < 9.8
    assert 14.5 < found[20] < 15.1
    # Below glide ratio 10.
    found = limits(tmp_path, zone(ceiling="1500M AMSL"))
    assert found[10] == 20
    assert found[20] < 9.8


def test_a_printed_altitude_is_rounded_up_into_the_zone(tmp_path: Path) -> None:
    """At 20 km, glide ratio 20 needs 1747 m, printed as 1750 m."""
    assert limits(tmp_path, zone(floor="1749M AMSL"))[20] < 20
    assert limits(tmp_path, zone(floor="1760M AMSL"))[20] == 20


def test_heights_above_the_ground(tmp_path: Path) -> None:
    high_zone = zone(floor="1300M AGL")
    assert limits(tmp_path, high_zone, ground_m=0)[20] > 9.9
    assert limits(tmp_path, high_zone, ground_m=0)[20] > limits(tmp_path, zone(floor="1100M AGL"), ground_m=0)[20]
    # The same zone is higher over higher ground.
    assert limits(tmp_path, high_zone, ground_m=0)[20] < limits(tmp_path, high_zone, ground_m=200)[20]


def test_low_pressure_brings_flight_levels_down(tmp_path: Path) -> None:
    level = zone(floor="FL 55")  # 1676 m
    assert limits(tmp_path, level, qnh_hpa=980)[20] < limits(tmp_path, level)[20]


@pytest.mark.parametrize("qnh_hpa", [LOWEST_QNH - 1, HIGHEST_QNH + 1, math.nan])
def test_impossible_pressure(tmp_path: Path, qnh_hpa: float) -> None:
    with pytest.raises(ValueError, match="pressure must be between"):
        reach(tmp_path, zone(), qnh_hpa=qnh_hpa)


def test_an_allowed_glider_sector_opens_the_controlled_airspace_around_it(tmp_path: Path) -> None:
    sector = zone("SECTOR", kind="G", more="AY GSEC\n")
    allowed = frozenset({"SECTOR"})
    assert max(limits(tmp_path, zone(), sector).values()) < 9.8
    assert min(limits(tmp_path, zone(), sector, allowed_zones=allowed).values()) == 20
    # But not a restricted area.
    assert max(limits(tmp_path, zone(kind="R"), sector, allowed_zones=allowed).values()) < 9.8
    # Two sectors side by side leave no gap.
    halves = [
        zone(
            name,
            kind="GSEC",
            outline=f"DP 43:42:00 N {a} E\nDP 43:42:00 N {b} E\nDP 43:06:00 N {b} E\nDP 43:06:00 N {a} E\n",
        )
        for name, a, b in (("WEST", "002:06:36", "002:09:00"), ("EAST", "002:09:00", "002:18:00"))
    ]
    assert limits(tmp_path, zone(), *halves, allowed_zones=frozenset({"WEST", "EAST"})) == FREE
    # The zone goes on where the sector ends.
    found = limits(tmp_path, zone(), halves[0], allowed_zones=frozenset({"WEST"}))
    assert all(12 < limit < 13.1 for limit in found.values())
    # Nor above its own top.
    low = zone("SECTOR", kind="GSEC", ceiling="1500M AMSL")
    found = limits(tmp_path, zone(), low, allowed_zones=allowed)
    assert found[10] < 9.8
    assert found[20] > 10


def test_a_site_under_a_blocked_zone_has_no_reach_and_says_why(tmp_path: Path) -> None:
    found = reach(tmp_path, zone("CTR", outline=AROUND), zone())
    assert found.zones == ["CTR"]
    assert {limit for km in found.limits_km.values() for limit in km} == {-1}
    # The last part of the flight goes down to the field, through a zone lower than the pattern.
    assert reach(tmp_path, zone("LOW", outline=AROUND, ceiling="500M AMSL")).zones == ["LOW"]


def test_no_glide_enters_a_blocked_zone(tmp_path: Path) -> None:
    corner = "DP 43:30:00 N 002:03:00 E\nDP 43:33:00 N 002:12:00 E\nDP 43:27:00 N 002:08:00 E\n"
    found = reach(tmp_path, zone(outline=corner))
    (triangle,) = read_airspace(tmp_path / "airspace.txt")
    inside = 0
    for bearing in range(360):
        for km in np.arange(0, 20, 0.1):
            lon, lat, _ = WGS84.fwd(SITE.lon, SITE.lat, bearing, km * 1000)
            if _contains(triangle.outline, lon, lat):
                inside += 1
                assert km > found.limit_km(10, bearing)
    assert inside > 100


def _contains(outline: Sequence[tuple[float, float]], lon: float, lat: float) -> bool:
    sides = [
        (bx - ax) * (lat - ay) - (by - ay) * (lon - ax)
        for (ax, ay), (bx, by) in zip(outline, [*outline[1:], outline[0]], strict=True)
    ]
    return all(side > 0 for side in sides) or all(side < 0 for side in sides)


def test_zones_far_from_the_grid_are_left_out() -> None:
    grid = Grid(10, 50, STEP, STEP, 20, 20)
    assert not grid.is_near([(2, 43), (2.1, 43), (2, 43.1)])
