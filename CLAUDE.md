# glide-range-map

The development rules follow [gpx2roadbook](https://github.com/bnogaro/gpx2roadbook)'s where they fit a Rust project: when something isn't settled here, do as it does there.

## Commands

```bash
make dev           # prek, cargo-llvm-cov and cargo-audit, and the commit hooks
make lint          # cargo fmt --check, clippy pedantic with warnings as errors
make format
make test          # tests, line coverage ≥ 95%
make test-network  # the tests on the real published files, which CI leaves out
make expected      # writes tests/expected/maps.json again after a deliberate change of what is drawn: read the diff
make audit         # cargo-audit on the locked dependencies
make package       # the download for this system, in dist/ (scripts/package.sh)
make release       # opens the "bump: …" pull request; merging it publishes the downloads
```

The compiler is the one of `rust-toolchain.toml`. Single test: `cargo test --test sites name`.

## Layout

- `src/sites.rs`: reads CUP and CUPX site files, reports skipped lines, pairs duplicates
- `glide.rs`: the altitude formula and rounding; `geo.rs`: distances on the ground and map projections
- `charts.rs`: the known chart sheets, recognised by file hash, and their position in the projection, legends over the map and back side
- `placement.rs`: works out the position of an unknown chart from clicked points, and refuses a poor fit
- `territories.rs`: which site needs the least altitude at a point, and the lines where two need the same
- `terrain.rs`: reads the heights of an XCSoar map file, and finds how far the ground lets a glider reach a site
- `detours.rs`: the lowest altitude to reach a site from anywhere, around or over ground and airspace (any-angle search from the site outwards)
- `airspace.rs`: reads OpenAir files, and finds where a glide enters airspace that is not allowed
- `render/`: draws circles, labels and legend over the vector chart (`lines.rs` and `ruler.rs` the lines between sites, `contours.rs` the lines that replace circles when glides make detours, `glide_ruler.rs` the rulers to cut out, which have no map, `download.rs` the QR code and the link to download the program); `canvas.rs` and `pdf.rs` write and read the PDF, `fonts.rs` has its fonts and the widths of their letters
- `booklet.rs`: the map, the VAC charts and the checklists as one PDF of A5 or A6 pages; `vac.rs`: finds and downloads the VAC charts of the SIA; `basulm.rs`: the cards of microlight fields; `internet.rs`: downloads, and the folders that keep them
- `form.rs`: the settings, saved as JSON (`Form` has what all maps share, `MapForm` what each map has of its own); `library.rs`: kept files, with the position of placed charts; `preview.rs`: draws the PDF and its picture, or a booklet two pages at a time, or one of its maps alone
- `messages.rs`: `Message`, a text that keeps its template so that the window can translate it; `texts.rs`: the words on the map
- `cli.rs`, `main.rs`: the `glide-range-map` command
- `window/`, `bin/glide-range-map-gui.rs`: the window (egui). `mod.rs` (where the user is, and redrawing: one `Shot` kept for each view), `look.rs` (colours, fonts, icons), `assistant.rs` (the choice at the start, and the steps of a booklet), `settings.rs` (the sections of a map, one open at a time, the same for a simple map and in a booklet), `placing.rs` (the steps to place an unknown chart), `ruler.rs` (the glide ratio rulers, drawn apart from the maps), `files.rs`, `sources.rs` (the download pages in the tips), `downloads.rs` (the files of an area, listed in XCSoar's index), `widgets.rs`, `words.rs` (French, keyed by the English)
- `bin/glide-range-map-worker.rs`: one map for each JSON line it reads, to measure the speed
- `docs/mode-d-emploi.md`: the guide for pilots, in French with pictures, which the window links to; `docs/reference.md`: every setting and the command line; `docs/release-notes.md`: how to install, above the changes of each release

## Conventions and gotchas

- Conventional Commits (commitizen hook). Never rewrite main's history.
- An altitude printed too low is dangerous: round up, take the higher of two elevations, and give no circles to a site whose elevation is unknown. A change to any of this needs a test.
- Terrain: ground that is not known counts as blocked, and a missing terrain file is an error, never a map without it. The same goes for an airspace file, and for a zone in it that cannot be read.
- No `allow` or `expect` of a lint without its reason.
- A new chart edition needs its position measured on the graticule and checked against printed airfield symbols before its hash is added. Charts are not stored here, nor shown in pictures: those of the guide are on an invented one.
- Tests stay offline, except those of `tests/real_files.rs`. Site files carry no licence: download them pinned to a commit, don't store them here.
- Window: reading files and drawing maps happens in threads, which send an `Event` when they are done. A new text needs its French in `words.rs`, and a test checks it. In French, the chart is the "fond de carte" and the map the "carte". Say what a problem means and what to do; its technical reason goes in the `DETAIL` value, for the box of details and the log. `tests/window.rs` clicks through the window without a screen.
- Downloads: a new version in `Cargo.toml` on main is a release (`.github/workflows/release.yml`), so never change it by hand. The downloads are built only on the pull request of `make release`, for the release, and by hand (`app.yml`): run it on the branch when a change touches how they are made. A dependency with a new licence needs it in `about.toml`, if GPL programs may include it. `glide-range-map-gui --check` opens and closes the window.
- One known tie: where two points of a line need the same altitude to within a nanometre, the dot of the lowest one can be at either. The altitudes written there are the same.
- `Cargo.lock` is written by cargo (`cargo add`, `cargo update`), never by hand.
- GitHub Actions are pinned to a commit SHA, with the version in a comment.
- The Python version that came first is in the history, up to commit 6881b24.
