# glide-range-map

Printable aeronautical maps for gliders, with glide range circles around
airfields and known outlanding fields.

Each circle shows the lowest altitude from which a glider reaches the field at
the chosen glide ratio, with a fixed margin left for the landing pattern.
Circles ignore terrain, wind and airspace. This tool does not replace the
current official chart.

## Status

One chart is recognised by itself: the SIA 1:250 000 sheet "Toulouse Région
Occitanie", 2nd edition 2026. Any other chart in PDF can be placed by hand in
the browser, as explained below.

## Make a map in the browser

With [uv](https://docs.astral.sh/uv/) installed:

```console
uv run --extra gui glide-range-map-gui
```

A page opens in your browser, in French or English. Add the chart PDF and one or
more site files, then choose the area, circles, glide ratios, margin and sites.
The preview is a picture of the PDF you download. Files and settings stay on
your computer, and the next start finds them again. "Save the settings" writes
them to a file, without the chart and site files.

### Use another chart

When you add a chart that the software does not know, the page asks where it
lies. Add a site file first, then for at least four places far from each other:

1. Choose a site, or type the latitude and longitude of a crossing of the
   printed grid.
2. Click near it on the chart, then exactly on it in the enlarged picture. From
   the third place on, the enlarged picture opens by itself.

The page shows how far each place is from where the others put it, and the scale
it found: compare it with the printed one. The chart can be used once every
place agrees within 1 mm on paper and they are spread widely enough. Its
position is kept with it on your computer. The legend of the map says that the
chart was placed by hand: check the circles against the printed airfields before
you rely on them.

## Use the command line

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

Add a chart to draw a map instead:

```console
$ uv run glide-range-map sites.cup --site LFMG --chart carte_toulouse_edition_02_2026.pdf --output map.pdf
```

Print the PDF at 100%, without fitting it to the page, or the scale is wrong.
The chart itself is not included here. A chart or edition that has not been
positioned yet is refused here, because misplaced circles would look right and
be wrong: place it in the browser instead. Leaving out `--site` draws every site of the file on the map.

With several sites, add `--no-overlap` to keep the map readable. Each place
then belongs to the site that needs the least altitude there, and coloured lines
show where two sites need the same altitude: from there, it is enough to reach
either of them, so you can change your mind. The altitude grows along the line,
away from the two sites:

- The colour gives it everywhere on the line, rounded up to the number in the
  legend.
- Black dots give it exactly where they are, at the lowest point of the line and
  at its ends. A dot without room for its altitudes is left out.

The lines depend on the glide ratio, so they and their colours are for the lowest
one you print. For the others, the two sites do not need the same altitude on the
line, and the dots give the higher one.

Beyond the last
visible circle of a site, more altitude is needed than that circle says: add
`--whole-area` to write beside its name the altitude good for all of the
ground left to it. A site beyond the largest
circle does not compete, and neither does one outside the map or without a
known elevation.

Run `uv run glide-range-map --help` for the margin, spacing, unit,
paper and scale options.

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
