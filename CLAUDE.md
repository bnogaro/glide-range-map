# glide-range-map

The development rules follow [gpx2roadbook](https://github.com/bnogaro/gpx2roadbook)'s: when something isn't settled here, do as it does there.

## Commands

```bash
make dev           # uv sync with the gui extra + prek hooks
make lint          # ruff format --check, ruff check (every rule), ty check src/ tests/
make format
make test          # pytest, branch coverage ≥ 95%
make test-network  # the tests on the real published site files, which CI leaves out
make audit         # pip-audit on the locked dependencies
```

Python 3.12+ (the dev env is pinned to 3.14 by `.python-version`), uv only (no pip). Single test: `uv run pytest tests/test_sites.py -k name --no-cov`.

## Layout

- `src/glide_range_map/sites.py`: reads CUP and CUPX site files, reports skipped lines, pairs duplicates
- `glide.py`: the altitude formula, rounding, and circle outlines at true ground distance
- `charts.py`: the known chart sheets, recognised by file hash, and their position in the projection
- `placement.py`: works out the position of an unknown chart from clicked points, and refuses a poor fit
- `territories.py`: which site needs the least altitude at a point, and the lines where two need the same
- `terrain.py`: reads the heights of an XCSoar map file, and finds how far the ground lets a glider reach a site
- `airspace.py`: reads OpenAir files, and finds where a glide enters airspace that is not allowed
- `render.py`: draws circles, labels and legend, and places the vector chart underneath
- `cli.py`: the `glide-range-map` command
- `messages.py`: `Message`, a text that keeps its template so that the page can translate it
- `gui/`: `glide-range-map-gui`, a NiceGUI page: `form.py` (the settings, saved as JSON), `preview.py` (draws the PDF and its picture), `page.py`, `placing.py` (the steps to place an unknown chart), `library.py` (kept files, with the position of placed charts), `words.py` (French, keyed by the English)
- `rust/`: the version in Rust, meant to replace the Python one, one file per Python module. Until then the Python version stays the reference, and a change to what is drawn goes into both. `rust/src/window/` is its window (egui) instead of `gui/`: `mod.rs` (redrawing), `look.rs` (colours, fonts, icons), `settings.rs` (five sections, one open at a time), `placing.rs`, `files.rs`, `widgets.rs`, `words.rs` (French). See its README

## Conventions and gotchas

- Conventional Commits (commitizen hook). Never rewrite main's history.
- An altitude printed too low is dangerous: round up, take the higher of two elevations, and give no circles to a site whose elevation is unknown. A change to any of this needs a test.
- Terrain: ground that is not known counts as blocked, and a missing terrain file is an error, never a map without it. The same goes for an airspace file, and for a zone in it that cannot be read.
- No `# noqa` or ignore without its reason beside it.
- A new chart edition needs its position measured on the graticule and checked against printed airfield symbols before its hash is added. Charts are not stored here.
- Tests stay offline, except those marked `network`. Site files carry no licence: download them pinned to a commit, don't store them here.
- GUI work: read and follow the installed `nicegui/llms.md`. The page is served to this computer only. A new text needs its French in `words.py`, and a test checks it.
- `uv.lock` is written by uv (`uv add`, `uv lock`), never by hand.
- GitHub Actions are pinned to a commit SHA, with the version in a comment.
