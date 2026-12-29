from dataclasses import replace
from typing import Any

import pytest

from glide_range_map.glide import (
    GlideSettings,
    Unit,
    circle_outline,
    circles_for,
    printed_altitude,
    spaced_radii,
)
from glide_range_map.sites import WGS84, LandingSite, SiteKind

SISTERON = LandingSite("Sisteron", "LFNS", 44.2875, 5.9297, 540, SiteKind.PAVED_AIRFIELD)


def test_sisteron_table_of_the_specification() -> None:
    circles = circles_for(SISTERON, GlideSettings())
    assert {c.radius_km: c.altitudes for c in circles} == {
        5: {10: 1340, 20: 1090},
        10: {10: 1840, 20: 1340},
        15: {10: 2340, 20: 1590},
        20: {10: 2840, 20: 1840},
    }


@pytest.mark.parametrize(
    ("altitude_m", "unit", "expected"),
    [
        (1340, Unit.METRES, 1340),
        (1340.1, Unit.METRES, 1350),
        (1331, Unit.METRES, 1340),
        (304.8, Unit.FEET, 1000),
        (305, Unit.FEET, 1100),
    ],
)
def test_altitudes_round_up(altitude_m: float, unit: Unit, expected: int) -> None:
    assert printed_altitude(altitude_m, unit) == expected


def test_unknown_elevation_gives_no_circles() -> None:
    unknown = LandingSite("A", "", 44, 6, None, SiteKind.OUTLANDING)
    assert circles_for(unknown, GlideSettings()) == []


@pytest.mark.parametrize("lat", [0, 44.2875, 51])
def test_outline_is_at_true_ground_distance(lat: float) -> None:
    site = LandingSite("A", "", lat, 6, 0, SiteKind.OUTLANDING)
    ring = circle_outline(site, 10)
    assert ring[0] == ring[-1]
    for lon, point_lat in ring:
        distance = WGS84.inv(site.lon, site.lat, lon, point_lat)[2]
        assert distance == pytest.approx(10_000, abs=0.01)


def test_spaced_radii() -> None:
    assert spaced_radii(2.5, 10) == (2.5, 5, 7.5, 10)
    assert spaced_radii(5, 12) == (5, 10)
    assert len(spaced_radii(0.1, 0.3)) == 3


@pytest.mark.parametrize(
    ("changes", "message"),
    [
        ({"glide_ratios": (0,)}, "glide ratio must be above zero"),
        ({"radii_km": ()}, "at least one circle radius"),
        ({"margin_m": -1}, "margin cannot be negative"),
    ],
)
def test_invalid_settings(changes: dict[str, Any], message: str) -> None:
    with pytest.raises(ValueError, match=message):
        GlideSettings(**changes)


def test_spacing_wider_than_the_largest_circle() -> None:
    with pytest.raises(ValueError, match="within the largest circle"):
        spaced_radii(10, 5)


def test_a_site_can_have_its_own_margin() -> None:
    (circle,) = circles_for(replace(SISTERON, margin_m=500), GlideSettings(radii_km=(5,)))
    assert circle.altitudes == {10: 1540, 20: 1290}
    (circle,) = circles_for(replace(SISTERON, margin_m=0), GlideSettings(radii_km=(5,)))
    assert circle.altitudes == {10: 1040, 20: 790}


@pytest.mark.parametrize("margin_m", [-1, float("nan"), float("inf")])
def test_a_site_margin_is_checked_like_the_other(margin_m: float) -> None:
    with pytest.raises(ValueError, match="margin cannot be negative"):
        circles_for(replace(SISTERON, margin_m=margin_m), GlideSettings())
