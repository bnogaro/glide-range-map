"""Print the altitudes for the sites of one or more files."""

import argparse
import sys
from collections.abc import Sequence

from .glide import GlideSettings, Unit, circles_for, spaced_radii
from .sites import LandingSite, SiteFileError, find_duplicates, read_sites

ELEVATION_WARNING_M = 20


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="glide-range-map", description=__doc__)
    parser.add_argument("files", nargs="+", help="CUP or CUPX site files")
    parser.add_argument("--site", help="only sites whose name contains this text")
    parser.add_argument("--glide", nargs="+", type=float, default=[10, 20])
    parser.add_argument("--margin", type=float, default=300, help="metres")
    parser.add_argument("--spacing", type=float, default=5, help="kilometres")
    parser.add_argument("--largest", type=float, default=20, help="kilometres")
    parser.add_argument("--feet", action="store_true", help="altitudes in feet")
    args = parser.parse_args(argv)

    try:
        settings = GlideSettings(
            radii_km=spaced_radii(args.spacing, args.largest),
            glide_ratios=tuple(args.glide),
            margin_m=args.margin,
            unit=Unit.FEET if args.feet else Unit.METRES,
        )
        sites = _load(args.files)
    except (ValueError, OSError) as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1

    if args.site:
        sites = [s for s in sites if args.site.lower() in s.name.lower()]
    for site in sites:
        _print_site(site, settings)
    return 0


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

        duplicates = find_duplicates(sites, loaded.sites)
        for duplicate in duplicates:
            difference = duplicate.elevation_difference_m
            if difference is not None and difference >= ELEVATION_WARNING_M:
                _note(f"  {duplicate.first.name}: elevations differ by {difference:.0f} m, using the higher one")
        merged = {d.first: d.merged() for d in duplicates}
        already_known = {d.second for d in duplicates}
        sites = [merged.get(s, s) for s in sites]
        sites += [s for s in loaded.sites if s not in already_known]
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
