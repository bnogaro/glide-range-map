# glide-range-map

Printable aeronautical maps for gliders, with glide range circles around
airfields and known outlanding fields.

Each circle shows the lowest altitude from which a glider reaches the field at
the chosen glide ratio, with a fixed margin left for the landing pattern.
Circles ignore terrain, wind and airspace. This tool does not replace the
current official chart.

## Status

Site files can be read and altitudes calculated. The chart, the PDF and the
browser interface are not built yet.

## Try it

With [uv](https://docs.astral.sh/uv/) installed:

```console
$ uv run glide-range-map guide_aires_securite.cup --site sisteron
#32 LFNS Sisteron (540 m)
  5 km   glide 10: 1340 m   glide 20: 1090 m
  10 km   glide 10: 1840 m   glide 20: 1340 m
  15 km   glide 10: 2340 m   glide 20: 1590 m
  20 km   glide 10: 2840 m   glide 20: 1840 m
```

Site files use the SeeYou CUP or CUPX format, for example the
[Alps safety guide](https://github.com/planeur-net/outlanding). Pass several
files to combine them: sites within 1 km of each other are merged, and the
higher elevation is kept. An elevation of 0 is treated as unknown.

Run `uv run glide-range-map --help` for the margin, spacing and unit options.

## Development

With [uv](https://docs.astral.sh/uv/) and make installed:

```console
make dev           # install everything, with the commit hooks
make format        # format and fix
make lint          # formatting, every ruff rule, types
make test          # tests, with at least 95% coverage
make test-network  # tests on the real published files
make audit         # known vulnerabilities in the dependencies
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/).
