import math
from dataclasses import replace

import pytest

from glide_range_map.terrain import Reach
from glide_range_map.territories import Contender, Point, Territories, runs

# Sisteron and Nossage, the example of the spec.
SISTERON = Contender(0, 0, 540)
NOSSAGE = Contender(15.1, 0, 670)


def anywhere(_: Point) -> bool:
    return True


def altitude(site: Contender, point: Point, glide_ratio: float) -> float:
    return site.elevation_m + 1000 * site.distance(point) / glide_ratio


@pytest.mark.parametrize(("glide_ratio", "from_sisteron", "needed"), [(10, 8.2, 1660), (20, 8.85, 1290)])
def test_line_between_sisteron_and_nossage(glide_ratio: float, from_sisteron: float, needed: float) -> None:
    (line,) = Territories([SISTERON, NOSSAGE], glide_ratio, 20).lines()
    x, y = min(line.points, key=lambda point: abs(point[1]))
    assert (x, y) == pytest.approx((from_sisteron, 0), abs=0.01)
    # The spec adds the 300 m margin and rounds up.
    assert math.ceil((altitude(SISTERON, (x, y), glide_ratio) + 300) / 10) * 10 == needed


@pytest.mark.parametrize("sites", [[SISTERON, NOSSAGE], [NOSSAGE, SISTERON], [SISTERON, Contender(15.1, 0, 540)]])
def test_both_sites_need_the_same_altitude_along_the_line(sites: list[Contender]) -> None:
    (line,) = Territories(sites, 10, 20).lines()
    for point in line.points:
        assert altitude(sites[0], point, 10) == pytest.approx(altitude(sites[1], point, 10))
        assert max(site.distance(point) for site in sites) <= 20 + 1e-6


def test_line_stops_where_a_third_site_needs_less() -> None:
    third = Contender(8, 6, 500)
    lines = list(Territories([SISTERON, NOSSAGE, third], 10, 20).lines())
    assert lines
    for line in lines:
        for point in line.points:
            needed = sorted(altitude(site, point, 10) for site in (SISTERON, NOSSAGE, third))
            assert needed[0] == pytest.approx(needed[1])


def test_third_site_can_split_a_line_in_two() -> None:
    sites = [Contender(-8, 0, 500), Contender(8, 0, 500), Contender(0, 0, 900)]
    lines = list(Territories(sites, 10, 20).lines())
    straight = [line for line in lines if all(abs(x) < 1e-6 for x, _ in line.points)]
    assert len(straight) == 2


def test_each_point_goes_to_the_site_that_needs_less() -> None:
    ground = Territories([SISTERON, NOSSAGE], 10, 20)
    assert ground.owns(SISTERON, (8.1, 0))
    assert not ground.owns(NOSSAGE, (8.1, 0))
    assert ground.owns(NOSSAGE, (8.3, 0))
    assert not ground.owns(SISTERON, (8.3, 0))


def test_no_ground_is_lost_beyond_the_reach_of_the_other_site() -> None:
    ground = Territories([SISTERON, NOSSAGE], 10, 20)
    assert ground.owns(NOSSAGE, (34, 0))
    assert ground.owns(SISTERON, (-19, 0))


def test_sites_far_apart_share_no_line() -> None:
    assert not list(Territories([SISTERON, Contender(41, 0, 540)], 10, 20).lines())


def test_altitude_to_reach_either_site_at_another_glide_ratio() -> None:
    (line,) = Territories([SISTERON, NOSSAGE], 10, 20).lines()
    middle = (8.2, 0)
    # Sisteron needs 950 m there and Nossage 1015 m.
    assert line.needed_m(middle, 20) == pytest.approx(1015)
    assert line.needed_m(middle, 10) == pytest.approx(1360)


def test_site_high_above_its_neighbour() -> None:
    low, high = Contender(0, 0, 100), Contender(3, 0, 600)
    ground = Territories([low, high], 10, 20)
    assert not list(ground.lines())
    assert not ground.owns(high, (3, 0))
    # Behind the reach of the low site, the high one is the only one left, so its ground starts there.
    assert ground.extent_km(high, anywhere) == 20
    assert ground.extent_km(high, lambda point: low.distance(point) <= 20) is None


def test_extent_covers_all_the_ground() -> None:
    ground = Territories([SISTERON, NOSSAGE], 10, 20)
    extent = ground.extent_km(NOSSAGE, lambda point: abs(point[1]) < 1 and point[0] < 15.1)
    assert extent is not None
    assert 6.9 <= extent <= 7.5


@pytest.mark.parametrize(
    ("kept", "expected"),
    [
        ([True, True, True], [[0, 1, 2]]),
        ([False, False], []),
        ([True, False, True, True], [[2, 3, 0]]),
        ([True, False, True, False], [[2], [0]]),
    ],
)
def test_runs_go_around_the_ring(kept: list[bool], expected: list[list[int]]) -> None:
    assert runs(kept) == expected


def test_lines_that_meet_end_at_the_same_place() -> None:
    lines = list(Territories([Contender(0, 0, 200), Contender(12, 0, 400), Contender(6, 10, 300)], 10, 20).lines())
    assert len(lines) == 3
    ends = [point for line in lines for point in (line.points[0], line.points[-1])]
    # One end of each of the three lines.
    assert any(sum(math.dist(one, other) < 0.01 for other in ends) == 3 for one in ends)


def east_blocked(from_km: float) -> Reach:
    """Free to 20 km everywhere, but not towards the east."""
    return Reach({10: [20 if abs(bearing - 90) > 45 else from_km for bearing in range(360)]}, known=True)


def test_ground_goes_to_the_site_that_terrain_does_not_block() -> None:
    blocked = replace(SISTERON, ground=east_blocked(4))
    ground = Territories([blocked, NOSSAGE], 10, 20)
    assert ground.owns(blocked, (3.9, 0))
    assert not ground.owns(NOSSAGE, (3.9, 0))
    # Behind the ridge, only the other site is left, though it needs more altitude.
    assert not ground.owns(blocked, (4.1, 0))
    assert ground.owns(NOSSAGE, (4.1, 0))
    assert not [point for line in ground.lines() for point in line.points if abs(point[1]) < 1]


def test_bearings_follow_true_north() -> None:
    # With north to the left of the plane, east is up.
    turned = replace(SISTERON, ground=east_blocked(4), north=180)
    assert turned.is_clear((10, 0), 10)
    assert not turned.is_clear((0, 10), 10)


def test_shared_line_blocked_at_one_glide_ratio() -> None:
    reach = Reach({10: [20] * 4, 20: [5] * 4}, known=True)
    (line,) = Territories([replace(SISTERON, ground=reach), NOSSAGE], 10, 20).lines()
    assert line.is_clear((8.2, 0), 10)
    assert not line.is_clear((8.2, 0), 20)


def test_ground_goes_to_a_site_that_only_a_higher_glide_ratio_reaches() -> None:
    """Airspace can block the lowest glide ratio, which starts higher, and leave the others."""
    everywhere, nowhere = [20.0] * 360, [-1.0] * 360
    low_only = replace(SISTERON, ground=Reach({10: nowhere, 20: everywhere}, known=True))
    unreachable = replace(NOSSAGE, ground=Reach({10: nowhere, 20: nowhere}, known=True))
    assert not Territories([low_only, unreachable], 10, 20).owns(low_only, (1, 0))
    assert Territories([low_only, unreachable], 10, 20, [20]).owns(low_only, (1, 0))
    # A site that the lowest glide ratio reaches comes first.
    assert not Territories([low_only, NOSSAGE], 10, 20, [20]).owns(low_only, (1, 0))
