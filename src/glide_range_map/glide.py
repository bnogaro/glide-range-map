"""Distance circles and the altitude needed on each of them."""

import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from .messages import Message
from .sites import METRES_PER_FOOT, WGS84, LandingSite


class Unit(Enum):
    """Altitude unit, with the step that printed altitudes are rounded up to."""

    METRES = ("m", 10)
    FEET = ("ft", 100)

    def __init__(self, symbol: str, step: int) -> None:
        self.symbol = symbol
        self.step = step

    def convert(self, metres: float) -> float:
        return metres if self is Unit.METRES else metres / METRES_PER_FOOT


@dataclass(frozen=True)
class GlideSettings:
    radii_km: tuple[float, ...] = (5, 10, 15, 20)
    glide_ratios: tuple[float, ...] = (10, 20)
    margin_m: float = 300
    unit: Unit = Unit.METRES

    def __post_init__(self) -> None:
        for label, values in (
            (Message("circle radius"), self.radii_km),
            (Message("glide ratio"), self.glide_ratios),
        ):
            if not values:
                msg = Message("at least one {label} is needed", label=label)
                raise ValueError(msg)
            if not all(math.isfinite(v) and v > 0 for v in values):
                msg = Message("every {label} must be above zero", label=label)
                raise ValueError(msg)
        _check_margin(self.margin_m)


@dataclass(frozen=True)
class Circle:
    radius_km: float
    # Printed altitude above mean sea level for each glide ratio.
    altitudes: dict[float, int]


def arrival_altitude_m(site: LandingSite, settings: GlideSettings) -> float | None:
    """Altitude to arrive with over a site: its elevation and its margin. None when the elevation is unknown."""
    if site.elevation_m is None:
        return None
    margin_m = settings.margin_m if site.margin_m is None else site.margin_m
    _check_margin(margin_m)
    return site.elevation_m + margin_m


def has_own_margin(site: LandingSite, settings: GlideSettings) -> bool:
    return site.margin_m is not None and site.margin_m != settings.margin_m


def _check_margin(margin_m: float) -> None:
    if not (math.isfinite(margin_m) and margin_m >= 0):
        msg = Message("the margin cannot be negative")
        raise ValueError(msg)


def spaced_radii(spacing_km: float, largest_km: float) -> tuple[float, ...]:
    """Radii at a regular spacing, up to and including the largest."""
    if not (0 < spacing_km <= largest_km < math.inf):
        msg = Message("the spacing must be above zero and within the largest circle")
        raise ValueError(msg)
    count = math.floor(largest_km / spacing_km + 1e-9)
    return tuple(spacing_km * n for n in range(1, count + 1))


def required_altitude_m(arrival_m: float, distance_km: float, glide_ratio: float) -> float:
    """Altitude needed to arrive over the field with the margin left."""
    return arrival_m + 1000 * distance_km / glide_ratio


def printed_altitude(altitude_m: float, unit: Unit) -> int:
    """Convert to the printed unit, always rounding up."""
    value = unit.convert(altitude_m)
    # Drop floating point noise first, so that an exact 1340 stays 1340.
    return math.ceil(round(value / unit.step, 9)) * unit.step


def circles_for(site: LandingSite, settings: GlideSettings) -> list[Circle]:
    """Circles of a site, or none when its elevation is unknown."""
    arrival_m = arrival_altitude_m(site, settings)
    if arrival_m is None:
        return []
    return [
        Circle(
            radius,
            {
                ratio: printed_altitude(
                    required_altitude_m(arrival_m, radius, ratio),
                    settings.unit,
                )
                for ratio in settings.glide_ratios
            },
        )
        for radius in sorted(settings.radii_km)
    ]


def circle_outline(site: LandingSite, radius_km: float, points: int = 180) -> Sequence[tuple[float, float]]:
    """Closed ring of (lon, lat) at a true ground distance from the site."""
    bearings = [360 * n / points for n in range(points)]
    lons, lats, _ = WGS84.fwd(
        [site.lon] * points,
        [site.lat] * points,
        bearings,
        [radius_km * 1000] * points,
    )
    ring = list(zip(lons, lats, strict=True))
    return [*ring, ring[0]]
