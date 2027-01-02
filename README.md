# glide-range-map

Printable aeronautical maps for gliders, with glide range circles around
airfields and known outlanding fields.

Each circle shows the lowest altitude from which a glider reaches the field at
the chosen glide ratio, with a fixed margin left for the landing pattern.
Circles ignore wind, and also terrain and airspace unless you add a file for each.
This tool does not replace the current official chart.

## Status

One chart is recognised by itself: the SIA 1:250 000 sheet "Toulouse Région
Occitanie", 2nd edition 2026. Any other chart in PDF can be placed by hand in
the window, as explained below.

## Install

Download the file for your system from the
[latest release](https://github.com/bnogaro/glide-range-map/releases/latest), and
unpack it. There is nothing else to install.

- **Windows**, `glide-range-map-…-windows.zip`: open `Glide Range Map.exe`. The
  first time, Windows says that it protected your PC from an unknown publisher,
  because the program isn't signed (that takes a paid certificate). Click
  **More info**, then **Run anyway**.
- **Mac**, `glide-range-map-…-macos.zip`, for macOS 11 or later with an Apple or
  Intel processor: move `Glide Range Map.app` to Applications and open it. macOS
  says that it can't check it for malicious software, because Apple hasn't
  approved it. On macOS 15 or later, go to System Settings → Privacy & Security and
  click **Open Anyway**. On earlier versions, right-click the app and choose
  **Open**.
- **Linux**, `glide-range-map-…-linux.tar.gz`, for 64-bit Intel or AMD: run
  `glide-range-map` in the unpacked folder. It needs OpenGL and, on X11, the
  package `libxkbcommon-x11-0`.

To update, download the new file and replace the program. Your settings and files
are kept, as they are in your user folders. The small menu shows the version that
you have.

### Build it yourself

This also gives you the command line. Install [Rust](https://rustup.rs/), then run
this in the folder of this repository. The first time takes a few minutes:

```console
cargo build --release
```

It makes `glide-range-map-gui`, the window, and `glide-range-map`, for the command
line, in `target/release`.

## Make a map

Open the program, or run `cargo run --release --bin glide-range-map-gui` if you
build it yourself. A window opens, in French or English. Choose "Simple map"; the other
choices, "Flight booklet" and "Glide ratio ruler", are explained below ([booklet](#print-a-booklet-for-the-flight),
[ruler](#print-a-glide-ratio-ruler)). Add the chart PDF and one
or more site files, or drop them on the window. Then choose the area, circles, glide ratios,
margin, airspace and sites, in five sections of which one is open at a time. A
closed section still says what is set in it.

"Download the files of an area…" fetches the sites, terrain and airspace of a part of
the world from [XCSoar](https://download.xcsoar.org/), [planeur.net](https://github.com/planeur-net)
and [openAIP](https://www.openaip.net/) (CC BY-NC 4.0). The airspace includes that of
the countries around, where openAIP has it. The chart is not included, because the SIA
wants an account. "Where to find it?", beside each kind of file, links to the pages to
download it by hand. Nothing else in the program uses the internet, except a
booklet, for its VAC charts and the cards of microlight fields.

Names and altitudes are written in narrow letters, straight on the chart, with only a thin
white edge. In the "Map" section, you can choose wider letters, their size, and a white
background, which is easier to read but hides the chart.

The preview is a picture of the PDF that you save. Files and settings stay on your
computer, and the next start finds them again. The small menu above the sections
has the language, the units, and "Save the settings", which writes them to a file,
without the chart and site files.

### Take the terrain into account

Add an XCSoar map file (`.xcm`), ready-made from
[XCSoar's download site](https://download.xcsoar.org/source/map/region/FRA_FULL_HighRes.xcm)
(this one covers France) or from the [XCSoar map generator](https://mapgen.xcsoar.org/).
Prefer the `HighRes` files: in the Alps, the others can be more than 100 m too low
on sharp ridges.

The circles then become the lines from which a glider really reaches the site, going
beside or above the ground in its way. Where nothing is in the way they stay circles,
and behind a ridge they come closer to the site. The glide keeps a clearance of 50 m
above the ground, unless you change it. It cannot be more than the margin.

- The legend's "Lines at 5, 10 km of glide" are the length of the way, with its detours.
- The way itself is not drawn: behind a ridge, find on the chart which side to pass.
- Thin lines run along slopes that are higher than the altitude of the line.
- Between two lines, read the higher one.
- Turns cost no height, and the way can have several. Wind is ignored.
- The altitudes can be a little higher than needed, because the way turns only at
  points about 200 m apart.

You can also have circles that are only cut, which is faster to draw: "Cut the circles"
in the window, or `--straight`. A circle is then cut wherever a straight glide to the
site, from the altitude written on that circle, would pass too close to the ground.

- Dotted parts are good only for the glide ratios written on them, usually the
  lowest, which starts higher. The same goes for the dots on the lines between sites.
- A cut means "not from this altitude": from higher up, or around the ridge, the
  site may still be in reach.

In both cases:

- Without overlap, the ground behind a ridge goes to the next site that can be
  reached from there.
- Ground that the file does not cover counts as blocked, with a warning.
- The heights are averages over cells of about 100 m (300 m without `HighRes`),
  without trees, masts or cables. The highest of the cells around the path is used,
  but a sharp summit can still be higher.

With the command line, use `--terrain map.xcm`, `--clearance` and `--straight`.

### Take the airspace into account

Add an airspace file in the OpenAir format, such as `france.txt` from
[planeur.net](https://github.com/planeur-net/airspace), and a terrain file, because
some airspace limits are heights above the ground.

Outside France, [openAIP](https://www.openaip.net/data/exports) has the airspace of most
countries: take the OpenAIR Version 2 file (`de_asp_v2.txt` for Germany), because
version 1 does not say what some zones are and is refused. It is not made for gliding:
check which zones are blocked. Aerodrome traffic zones are, until you allow them by name.

Glides then also go around airspace that is not allowed, or above or below it. With
"Cut the circles", a circle is cut where the straight glide would enter it. Classes E and G and radio zones (RMZ) are allowed at first. You can
allow other classes, or single zones by name.

- Restricted and prohibited areas can only be allowed one by one.
- Glider sectors are blocked at first, whatever class the file gives them, because
  they need an agreement with air traffic control. One that you allow also opens the
  controlled airspace (A to D) around it, between its own limits.
- Every zone counts as active, also those that only are at times or by NOTAM.
- Only the altitude written on a line or circle is checked: higher up, you may be in
  another zone.
- Flight levels move with the pressure: set the QNH, 1013 hPa at first.
- Zones are widened by about one terrain cell, and a glide that passes within one
  rounding step below a zone counts as inside.
- A site without any circles gets a warning that names the zones around it.
- A zone that cannot be read is an error, never left out.

With the command line, use `--airspace`, `--allow`, `--allow-zone` and `--qnh`.

### Use another chart

When you add a chart that the software does not know, the window asks where it
lies. Add a site file first, then for at least four places far from each other:

1. Choose a site, or type the latitude and longitude of a crossing of the
   printed grid.
2. Click near it on the chart, then exactly on it in the enlarged picture. From
   the third place on, the enlarged picture opens by itself.

The window shows how far each place is from where the others put it, and the scale
it found: compare it with the printed one. The chart can be used once every
place agrees within 1 mm on paper and they are spread widely enough. Its
position is kept with it on your computer. The legend of the map says that the
chart was placed by hand: check the circles against the printed airfields before
you rely on them.

## Use the command line

```console
$ cargo run --release -- guide_aires_securite.cup --site sisteron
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
$ cargo run --release -- sites.cup --site LFMG --chart carte_toulouse_edition_02_2026.pdf --output map.pdf
```

The map stays on the chart: near an edge of it, the centre you chose is no longer in the
middle of the page, and a chart smaller than the page gives a smaller map. `--letters`,
`--letter-size` and `--label-background` change how names and altitudes are written, as in
the "Map" section of the window.

The window offers A5, A4 and A3 paper, and the scales 1:125 000, 1:250 000 and 1:500 000
(`--paper` and `--scale`, which takes any scale). A chart printed at another scale than its
own is only made larger or smaller: at 1:125 000, the SIA chart shows nothing more, but is
twice as large. The smaller the page and the larger the scale, the fewer sites fit on it,
and a site outside the map has no circles on it.

To see those of its neighbours too, tick "Also sites just outside the map" in the "Sites" section, or add
`--off-map`. Every site whose largest circle reaches the map then has the part of its circles that is
on it. A purple arrow at the edge points to the site, with its name, its elevation and how far away it is
from the arrow. On A5, this also brings back a site under the box. In a booklet, such an airfield has its
VAC chart as the others do. Terrain and airspace count all the way to the site, so your terrain file has to cover it.

On A5, the map fills the page. The glide ratios and the scale are in a box in the
corner of the map that hides the fewest sites. How to read the lines, and what they ignore,
is on a second page, to print on the back. A site under the box is left out, with a warning.

The legend, or that second page, also has a QR code and a link to download the program, for whoever sees your map.

Print the PDF at 100%, without fitting it to the page, or the scale is wrong.

### Print a booklet for the flight

Choose "Flight booklet" at the start. An assistant then goes step by step, and the bar above opens any step again
at any time, without losing the others:

1. **Files and pages**: the chart, the sites, the terrain and the airspace, which all the maps share, and the size of
   the pages. When the files are there, the assistant starts at the first map instead.
2. **Map 1**: all the settings of a map, which begin as those of your simple map. It goes on one page, or over two
   facing pages. A click on the map moves it, for example towards where you fly cross-country.
3. **As many other maps as you want**: "Add another map" copies the one you are looking at, and then every setting is
   its own: scale, centre, circles, glide ratios, margins, airspace and sites. Maps can change places and be removed.
4. **VAC charts and checklists**. Each checklist has a field for its name in the table of contents, which is the name of
   its file until you type another. French microlight fields can have their card too: only its front, or both sides.
5. **Review**: the whole booklet, two pages at a time, as it will be. Click on a line of the list to see its pages, or
   on "Change" to go back to where it is set. Turn the pages with the arrows, or the Page Up and Page Down keys. Then
   save the PDF.

The page with the explanations says which maps a sentence is about when they have different margins, airspace or
detours. A map over two pages starts on a left page, so a page can stay blank before it: you are told when it does.

The VAC charts are downloaded once and kept until the SIA publishes the next ones, every
28 days. Without them there is no booklet: choose "None" to make one offline,
and "No card" for the microlight fields. Check the date in the contents of the booklet, and print it again when it has
passed.

To have it printed by a print shop, tick "For a print shop" (`--print-shop`) and send the file as
it is. Each page has 5 mm more on every side, to be cut off: 115 × 158 mm for A6, and 158 × 220 mm for A5. The
maps go to the edge of the paper and over the fold, without a frame. Everything else stays 5 mm away
from the cut and 10 mm from the binding, except on a map over two pages, where names and altitudes only
avoid the fold itself. Blank pages at the end make a multiple of four. Fonts and pictures are in the
file, but letters are not turned into shapes.

On the command line:

```console
$ cargo run --release -- sites.cup --chart carte_toulouse_edition_02_2026.pdf --centre LFMG --no-overlap \
    --booklet 2 --checklist cris.pdf tvbcr.pdf --output booklet.pdf
```

It makes A5 pages, to print on both sides of A5 paper, or on A4 paper with the booklet
printing of your PDF reader. For a small cockpit, "A6 pages" (`--booklet-page a6`) makes a booklet
that is A6 when closed and A5 when open, to print on A5 paper. The maps keep their scale and
show less ground, and the VAC charts, made for A5, are 30% smaller. In both sizes, print at 100%,
or the scale of the maps is wrong:

1. The map, on one page with its explanations on the back (`--booklet 1`), or over two
   facing pages with its explanations before them (`--booklet 2`). Between two facing pages, each keeps
   5 mm of white, because printers and bindings hide what is there. No altitude is written
   across the fold, and the map moves aside to keep its centre 15 mm away from it. With
   `--portrait`, the map over two pages is higher than wide: turn the booklet to the right to read it.
2. The first landing chart ("carte VAC") of each airfield on the map, downloaded from the
   [SIA](https://www.sia.aviation-civile.gouv.fr/) in the version of the day, at its own
   scale. `--all-vac-pages` adds its other pages, with the instructions of the airfield. Other sites,
   such as microlight fields and outlanding fields, have no such chart. The charts are numbered
   from 1, and the map has the same number before the name of the airfield.
3. With `--microlight-cards front`, the card of each French microlight field on the map, downloaded from
   [BASULM](https://basulm.ffplum.fr/), the base of the Fédération Française d'ULM. The front has the runways, the radio,
   the instructions and a map. `--microlight-cards both` adds the back, with the contact, the remarks and photos, on a
   page of its own. Their numbers follow those of the VAC charts. A field is found by its code, such as LF1123, in
   your site file. The cards can change any day, so they are kept until the next day only. Many of these fields are
   private: read on the card whether you need a permission.
4. Your checklists, without their white margins and as large as the page allows, with letters from A.

A booklet can have several maps at different scales, for example one page for local flights
and two facing pages for cross-country ones. On the command line, they share their other settings. `--spacing` and `--largest` can also have one value for
each map:

```console
$ cargo run --release -- sites.cup --chart carte_toulouse_edition_02_2026.pdf --centre LFMG --no-overlap \
    --booklet 1,2 --scale 125000,500000 --spacing 5,10 --largest 10,40 --output booklet.pdf
```

`--north 0,15` moves the second map 15 km to the north, for an airfield where every flight leaves that way,
and `--east` does the same to the east. Below zero, they move it to the south and to the west.

A small map is then the first page, and the explanations come after the large one. An airfield has
the same VAC number on both maps.

The page with the explanations has the contents, a QR code to download the program, and until when the VAC charts are
in force: make the booklet again after that. If a chart cannot be downloaded, there is no booklet.

### Print a glide ratio ruler

Choose "Glide ratio ruler" at the start. It makes rulers to cut out of an A4 sheet, one for each scale of your
maps: 1:125 000, 1:250 000 and 1:500 000. It needs no chart and no other file.

Put the 0 on a point of a printed map, and read at another point the distance in kilometres and nautical miles, and
the altitude lost at each glide ratio. That altitude ignores the wind, and has no margin: add them, with the
elevation of the field. A ruler is only right on maps of its scale, which is written at its left end.

Choose up to six glide ratios, from 5 to 100. In metres, those with a round loss for each kilometre, such as 10, 20, 25 and
50, are read on the bars of the kilometres. The others have a line of their own.

Print it on a transparent sheet to see the map through it: the lines are then thick, in solid and clear
blocks, and the numbers are clear on dark labels. For paper, the lines are thin. Print it at 100%, and
check the length given under the rulers.

On the command line, `--ruler-sheet paper` is for paper:

```console
$ cargo run --release -- --ruler 250000,500000 --glide 10 15 20 --output ruler.pdf
```

### About the chart

The chart itself is not included here. A chart or edition that has not been
positioned yet is refused here, because misplaced circles would look right and
be wrong: place it in the window instead. Leaving out `--site` draws every site of the file on the map.

With several sites, add `--no-overlap` to keep the map readable. Each place
then belongs to the site that needs the least altitude there, and grey lines
show where two sites need the same altitude: from there, it is enough to reach
either of them, so you can change your mind. The altitude grows along the line,
away from the two sites:

- Bars across the line are at round altitudes: every 100 m, for example, with a longer
  one every 500 m, which has its altitude in small letters where there is room. The
  legend gives the step. Between two bars, you need the higher one.
- A black dot gives the altitude at its lowest point, and at an end that is many bars
  higher. Count the bars from there. Where a dot has no room for its altitudes, one of
  the bars has them instead, and a line without room for any gets a warning.

The lines depend on the glide ratio, so they and their bars are for one of those
you print: the first, unless you choose another with `--line-glide`, or under "Glide
ratio of the middle lines" in the window. The circles stop on these lines. For the
other glide ratios, the two sites do not need the same altitude on the line, and the
dots give the higher one. Where the terrain or the airspace blocks the glide ratio of
the lines, there is no line, and a place goes to a site that another one can reach.

`--no-lines`, or "Middle lines" in the window, leaves the lines out. The circles still
stop at the same places.

Beyond the last
visible circle of a site, more altitude is needed than that circle says: add
`--whole-area` to write beside its name the altitude good for all of the
ground left to it. A site beyond the largest
circle does not compete, and neither does one without a known elevation, or outside the map
unless you add `--off-map`.

Run `cargo run --release -- --help` for the margin, spacing, unit,
paper and scale options.

## Development

With [Rust](https://rustup.rs/) and make installed:

```console
make dev           # the tools below, and the commit hooks
make format        # format
make lint          # formatting, and clippy with its pedantic rules
make test          # tests, with at least 95% coverage
make test-network  # tests on the real published files
make audit         # known vulnerabilities in the dependencies
make expected      # write the expected maps again, after a deliberate change
make package       # the download for your system, in dist/
make release       # opens the pull request of the next version
```

`tests/maps.rs` compares sixteen maps, text by text and line by line, with the
expected ones. `tests/window.rs` clicks through the window without a screen. All
their files are made up.

`glide-range-map-worker` draws one map for each JSON line that it reads, to
measure the speed.

GitHub builds the three downloads, and opens each window once, only on the pull
request of `make release`. Merging it publishes them as the new version. To try
the downloads at another time, run the "App" workflow by hand.
`make package` needs [cargo-about](https://github.com/EmbarkStudios/cargo-about).

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/).

## Licence

GPL-3.0 or later. The fonts have their own licence, the OFL, in `assets/`:
[Inter](https://rsms.me/inter/) in the window, and
[Barlow Condensed](https://github.com/jpt/barlow) and
[Archivo Narrow](https://github.com/Omnibus-Type/ArchivoNarrow) for the labels of the map, and
[Liberation Sans](https://github.com/liberationfonts/liberation-fonts) for its other texts.
