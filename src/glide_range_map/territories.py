"""Share the ground between neighbouring sites: each point goes to the site that needs the least altitude there."""

import math
from collections.abc import Callable, Iterator, Sequence
from dataclasses import dataclass

from .terrain import Reach

Point = tuple[float, float]

BEARING_STEP_DEGREES = 0.5
# Finds the end of a line to a thousandth of a step.
END_HALVINGS = 10
# Grid used to find how far a site's ground goes.
DISTANCE_STEP_KM = 0.5
GROUND_BEARINGS = 180
# Absorbs floating point noise where two sites need the same altitude.
TOLERANCE_M = 1e-6


@dataclass(frozen=True)
class Contender:
    """A site on a plane, in kilometres."""

    x: float
    y: float
    elevation_m: float
    # What the ground allows, when it is taken into account.
    ground: Reach | None = None
    # Direction of true north on the plane, in degrees counterclockwise from x.
    north: float = 90

    def distance(self, point: Point) -> float:
        return math.hypot(point[0] - self.x, point[1] - self.y)

    def needed_m(self, point: Point, glide_ratio: float) -> float:
        """Altitude to reach the site from a point, before the margin."""
        return self.elevation_m + 1000 * self.distance(point) / glide_ratio

    def is_clear(self, point: Point, glide_ratio: float) -> bool:
        """Whether the ground lets a glider arrive from a point."""
        if self.ground is None:
            return True
        bearing = self.north - math.degrees(math.atan2(point[1] - self.y, point[0] - self.x))
        return self.distance(point) <= self.ground.limit_km(glide_ratio, bearing)


@dataclass(frozen=True)
class SharedLine:
    """A line where two sites need the same altitude."""

    sites: tuple[Contender, Contender]
    points: Sequence[Point]

    def needed_m(self, point: Point, glide_ratio: float) -> float:
        """Altitude to reach either site from a point, before the margin.

        At the glide ratio of the line both need the same. At another one, this is the higher of the two.
        """
        return max(site.needed_m(point, glide_ratio) for site in self.sites)

    def is_clear(self, point: Point, glide_ratio: float) -> bool:
        return all(site.is_clear(point, glide_ratio) for site in self.sites)


@dataclass(frozen=True)
class Territories:
    contenders: Sequence[Contender]
    glide_ratio: float
    # Radius of the largest circle: a site does not compete further away, where its map says nothing.
    reach_km: float
    # Higher ones, for places that no site can be reached from at the first. A higher path can enter airspace.
    more_ratios: Sequence[float] = ()

    def owns(self, site: Contender, point: Point) -> bool:
        """Whether this site can be reached, and no other one from a lower altitude."""
        for ratio in (self.glide_ratio, *self.more_ratios):
            clear = site.is_clear(point, ratio)
            needed = site.needed_m(point, ratio) - TOLERANCE_M if clear else math.inf
            if any(
                other.needed_m(point, ratio) < needed
                and other.distance(point) <= self.reach_km
                and other.is_clear(point, ratio)
                for other in self.contenders
                if other != site
            ):
                return False
            if clear:
                return True
        return False

    def extent_km(self, site: Contender, on_map: Callable[[Point], bool]) -> float | None:
        """Distance that all of a site's ground on the map is within, or None when it has none.

        The ground can start again behind a neighbour, so this looks from the outside in.
        """
        for step in range(math.ceil(self.reach_km / DISTANCE_STEP_KM), -1, -1):
            distance = step * DISTANCE_STEP_KM
            for bearing in range(GROUND_BEARINGS):
                angle = math.tau * bearing / GROUND_BEARINGS
                point = (site.x + distance * math.cos(angle), site.y + distance * math.sin(angle))
                if on_map(point) and self.owns(site, point):
                    # The ground may end anywhere before the next step.
                    return min(distance + DISTANCE_STEP_KM, self.reach_km)
        return None

    def lines(self) -> Iterator[SharedLine]:
        """Lines where two sites need the same altitude, and no other site needs less."""
        for number, one in enumerate(self.contenders):
            for other in self.contenders[number + 1 :]:
                low, high = sorted((one, other), key=lambda site: site.elevation_m)
                yield from (SharedLine((low, high), points) for points in self._shared_points(low, high))

    def _shared_points(self, low: Contender, high: Contender) -> Iterator[list[Point]]:
        """Walk around the higher site. The line is a hyperbola, bent around that site."""
        apart = low.distance((high.x, high.y))
        # How much further the glider can be from the lower site at the same altitude.
        lead = self.glide_ratio * (high.elevation_m - low.elevation_m) / 1000
        if lead >= apart or apart >= 2 * self.reach_km:
            return
        towards_low = math.atan2(low.y - high.y, low.x - high.x)

        def point_at(degrees: float) -> Point | None:
            """The point of the line in this direction, if it is there that the two sites meet."""
            angle = math.radians(degrees)
            closing = apart * math.cos(angle) + lead
            distance = (apart**2 - lead**2) / (2 * closing) if closing > 0 else math.inf
            if distance + lead > self.reach_km:
                return None
            point = (
                high.x + distance * math.cos(towards_low + angle),
                high.y + distance * math.sin(towards_low + angle),
            )
            return point if low.is_clear(point, self.glide_ratio) and self.owns(high, point) else None

        line: list[Point] = []
        steps = round(180 / BEARING_STEP_DEGREES)
        for step in range(-steps, steps + 1):
            degrees = step * BEARING_STEP_DEGREES
            point = point_at(degrees)
            if point:
                if not line:
                    line += _last_point(point_at, degrees, degrees - BEARING_STEP_DEGREES)
                line.append(point)
                continue
            if line:
                line += _last_point(point_at, degrees - BEARING_STEP_DEGREES, degrees)
                yield line
            line = []
        if line:
            yield line


def _last_point(point_at: Callable[[float], Point | None], inside: float, outside: float) -> list[Point]:
    """Where a line stops between two directions: a whole step can be several millimetres on paper."""
    found: list[Point] = []
    for _ in range(END_HALVINGS):
        middle = (inside + outside) / 2
        point = point_at(middle)
        if point:
            inside, found = middle, [point]
        else:
            outside = middle
    return found


def runs(kept: Sequence[bool]) -> list[list[int]]:
    """Group the kept positions of a closed ring into unbroken stretches."""
    if all(kept):
        return [list(range(len(kept)))]
    start = kept.index(False)
    found: list[list[int]] = []
    previous_kept = False
    for offset in range(len(kept)):
        index = (start + offset) % len(kept)
        if kept[index]:
            if not previous_kept:
                found.append([])
            found[-1].append(index)
        previous_kept = kept[index]
    return found
