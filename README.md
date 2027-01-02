# glide-range-map

**Vous êtes pilote et vous voulez faire votre carte ? Suivez le [mode d'emploi en français](docs/mode-d-emploi.md),
avec des images.**

Printable aeronautical maps for gliders, with glide range circles around
airfields and known outlanding fields.

![A map: circles around airfields, with the lowest altitude for two glide ratios on each](docs/images/lire-la-carte.png)

Each circle shows the lowest altitude from which a glider reaches the field at
the chosen glide ratio, with a fixed margin left for the landing pattern.
Circles ignore wind, and also terrain and airspace unless you add a file for each.
This tool does not replace the current official chart.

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

## Make a map

1. Open the program and choose "Simple map". The other choices are a
   [flight booklet](docs/reference.md#print-a-booklet-for-the-flight), with VAC charts and checklists, and a
   [glide ratio ruler](docs/reference.md#print-a-glide-ratio-ruler).
2. Click on "Download the files of an area…" and choose yours. This adds the sites, the terrain and the airspace.
3. Add the chart, a PDF. The [SIA](https://www.sia.aviation-civile.gouv.fr/produits-numeriques-en-libre-disposition/cartes-sia-1-250-000.html)
   gives those of France for free, with an account and an order of 0 €. The 2nd editions of 2026 are
   [recognised by themselves](docs/reference.md#charts-that-are-recognised). Any other chart can be
   [placed by hand](docs/reference.md#use-another-chart).
4. Choose your airfield above the map.
5. Save the PDF, and print it at 100%, without fitting it to the page. Then measure the scale bar with a ruler: its
   length is printed beside it.

## More

- [Reference](docs/reference.md): what every setting does, what the circles take into account, and the command line
- [Development](docs/development.md): build, test and release
- [Report a problem](https://github.com/bnogaro/glide-range-map/issues/new)

## Build it yourself

This also gives you the command line. Install [Rust](https://rustup.rs/), then run
this in the folder of this repository. The first time takes a few minutes:

```console
cargo build --release
```

It makes `glide-range-map-gui`, the window, and `glide-range-map`, for the command
line, in `target/release`.

## Licence

GPL-3.0 or later. The fonts have their own licence, the OFL, in `assets/`:
[Inter](https://rsms.me/inter/) in the window, and
[Barlow Condensed](https://github.com/jpt/barlow) and
[Archivo Narrow](https://github.com/Omnibus-Type/ArchivoNarrow) for the labels of the map, and
[Liberation Sans](https://github.com/liberationfonts/liberation-fonts) for its other texts.
