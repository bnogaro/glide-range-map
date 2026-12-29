"""Calculate glide range altitudes for landing sites, as text or on a printable map."""

import argparse
import sys
from collections.abc import Sequence
from datetime import UTC, datetime
from pathlib import Path

from .airspace import ALLOWED, GROUPS, Airspace, read_airspace
from .charts import identify_chart
from .glide import GlideSettings, Unit, circles_for, spaced_radii
from .render import PAPER_SIZES, TEXTS, PageSettings, render_map
from .sites import LandingSite, SiteFileError, add_sites, read_sites
from .terrain import CLEARANCE_M, Ground


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="glide-range-map", description=__doc__)
    parser.add_argument("files", nargs="+", help="CUP or CUPX site files")
    parser.add_argument("--site", nargs="+", help="only these sites, by code or part of the name")
    parser.add_argument("--glide", nargs="+", type=float, default=[10, 20])
    parser.add_argument("--margin", type=float, default=300, help="metres")
    parser.add_argument("--spacing", type=float, default=5, help="kilometres")
    parser.add_argument("--largest", type=float, default=20, help="kilometres")
    parser.add_argument("--feet", action="store_true", help="altitudes in feet")
    chart = parser.add_argument_group("map", "Draw a map instead of printing the altitudes.")
    chart.add_argument("--chart", help="chart PDF to draw on")
    chart.add_argument("--output", default="map.pdf", help="map to write (default: %(default)s)")
    chart.add_argument("--centre", help="name or code of the site at the centre (default: the first site)")
    chart.add_argument("--paper", choices=PAPER_SIZES, default="a3")
    chart.add_argument("--portrait", action="store_true")
    chart.add_argument("--scale", type=int, help="for example 250000 (default: the scale of the chart)")
    chart.add_argument(
        "--no-overlap",
        action="store_true",
        help="cut the circles of neighbouring sites where both need the same altitude",
    )
    chart.add_argument(
        "--whole-area",
        action="store_true",
        help="with --no-overlap, write beside a site the altitude good for all of its ground",
    )
    chart.add_argument(
        "--terrain", help="XCSoar map file (.xcm), to cut the circles where the terrain blocks the glide"
    )
    chart.add_argument(
        "--clearance", type=float, default=CLEARANCE_M, help="metres above the terrain (default: %(default)s)"
    )
    chart.add_argument(
        "--airspace", help="OpenAir file, to cut the circles where the glide enters blocked airspace; needs --terrain"
    )
    chart.add_argument(
        "--allow",
        nargs="+",
        choices=GROUPS,
        default=ALLOWED,
        metavar="CLASS",
        help=f"airspace to fly in, among {', '.join(GROUPS)} (default: {' '.join(ALLOWED)})",
    )
    chart.add_argument("--allow-zone", nargs="+", default=(), metavar="NAME", help="zones allowed one by one")
    chart.add_argument("--qnh", type=float, default=1013, help="hPa, for flight levels (default: %(default)s)")
    chart.add_argument("--language", choices=TEXTS, default="fr", help="language of the legend")
    args = parser.parse_args(argv)
    if args.whole_area and not args.no_overlap:
        parser.error("--whole-area only works with --no-overlap")
    if args.terrain and not args.chart:
        parser.error("--terrain only works with --chart")
    if args.airspace and not args.terrain:
        parser.error("--airspace needs --terrain, because some of its limits are heights above the ground")

    try:
        settings = GlideSettings(
            radii_km=spaced_radii(args.spacing, args.largest),
            glide_ratios=tuple(args.glide),
            margin_m=args.margin,
            unit=Unit.FEET if args.feet else Unit.METRES,
        )
        sites = _load(args.files)
        if args.site:
            sites = [s for s in sites if any(_matches(s, text) for text in args.site)]
        if args.chart:
            _write_map(args, sites, settings)
            return 0
    except (ValueError, OSError) as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1

    for site in sites:
        _print_site(site, settings)
    return 0


def _write_map(args: argparse.Namespace, sites: Sequence[LandingSite], settings: GlideSettings) -> None:
    sheet = identify_chart(args.chart)
    centre = next((s for s in sites if not args.centre or _matches(s, args.centre)), None)
    if centre is None:
        msg = "no site to put at the centre of the map"
        raise ValueError(msg)
    page = PageSettings(
        centre=centre,
        created=datetime.now(UTC).astimezone().date(),
        paper=args.paper,
        landscape=not args.portrait,
        scale=round(sheet.scale) if args.scale is None else args.scale,
        language=args.language,
        overlap=not args.no_overlap,
        whole_area=args.whole_area,
        ground=Ground(Path(args.terrain), args.clearance, _airspace(args)) if args.terrain else None,
    )
    for warning in render_map(args.chart, sheet, sites, settings, page, args.output):
        _note(f"Warning: {warning}")
    print(f"{args.output} written: print it at 100%, without fitting it to the page")


def _airspace(args: argparse.Namespace) -> Airspace | None:
    if not args.airspace:
        return None
    # A mistyped name would leave its zone blocked without a word.
    unknown = set(args.allow_zone) - {zone.name for zone in read_airspace(args.airspace)}
    if unknown:
        msg = f"{args.airspace}: no zone named {', '.join(sorted(unknown))}"
        raise ValueError(msg)
    return Airspace(Path(args.airspace), frozenset(args.allow), frozenset(args.allow_zone), args.qnh)


def _matches(site: LandingSite, text: str) -> bool:
    return text.lower() in site.name.lower() or text.lower() == site.code.lower()


def _load(paths: Sequence[str]) -> list[LandingSite]:
    sites: list[LandingSite] = []
    for path in paths:
        loaded = read_sites(path)
        if not loaded.sites:
            msg = f"{path}: no landing site found"
            raise SiteFileError(msg)
        _note(
            f"{path}: {len(loaded.sites)} landing sites, "
            f"{loaded.not_landable} other points, {len(loaded.skipped)} skipped"
        )
        for skipped in loaded.skipped:
            _note(f"  line {skipped.line_number} skipped: {skipped.reason}")

        sites, warnings = add_sites(sites, loaded.sites)
        for warning in warnings:
            _note(f"  {warning}")
    return sites


def _print_site(site: LandingSite, settings: GlideSettings) -> None:
    if site.elevation_m is None:
        print(f"\n{site.name}: elevation unknown, no circles")
        return
    print(f"\n{site.name} ({site.elevation_m:.0f} m)")
    for circle in circles_for(site, settings):
        altitudes = "   ".join(
            f"glide {ratio:g}: {altitude} {settings.unit.symbol}" for ratio, altitude in circle.altitudes.items()
        )
        print(f"  {circle.radius_km:g} km   {altitudes}")


def _note(message: str) -> None:
    print(message, file=sys.stderr)


if __name__ == "__main__":
    sys.exit(main())
