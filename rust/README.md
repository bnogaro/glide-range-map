# glide-range-map in Rust

Everything the Python version does, several times faster and without Python. It is meant to replace it. It has:

- the window, to choose the files and settings, see the map as it will print, save it as a PDF, and place a chart that
  is not known yet by clicking on a few airfields
- the `glide-range-map` command, with the same options, texts and maps as the Python one

```console
cargo run --release --bin glide-range-map-gui
cargo run --release --bin glide-range-map -- --help
```

Files and settings are kept in the same folder and format as those of the Python version, so each finds what the other
kept. On Linux, the window needs OpenGL and, on X11, the package `libxkbcommon-x11-0`.

From the repository's folder, `make rust-lint`, `make rust-test` and `make rust-audit` run what CI runs.

- `src/window/` is the window, drawn with egui. Reading files and drawing maps happens in threads, which send an
  `Event` when they are done. A new text needs its French in `words.rs`, and a test checks it.
- `src/window/look.rs` holds the colours, fonts and icons. The font is Inter, in `assets/` with its licence (OFL).
- `tests/window.rs` clicks through the window without a screen. The dialogs that choose files are answered by the test.
- `src/bin/glide-range-map-worker.rs` draws one map for each JSON line it reads: the benchmark and the comparisons
  drive it.
- `tests/maps.rs` checks nine maps, text by text and line by line, against what the Python version drew. Their files
  are made up. After a deliberate change of the Python maps, `tests/make_expected.py` reads the new ones.
- One known difference: where two points of a line need the same altitude to within a nanometre, the dot that marks
  the lowest one can be at the other point. The altitudes written there are the same.
