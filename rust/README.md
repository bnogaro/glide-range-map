# glide-range-map in Rust

A trial rewrite of the Python version beside it, to compare how fast they redraw a map. It has the `glide-range-map`
command with the same options, texts and maps. The page in the browser, and placing an unknown chart, are only in the
Python version so far.

```console
cargo run --release -- --help
```

From the repository's folder, `make rust-lint`, `make rust-test` and `make rust-audit` run what CI runs.

- `src/bin/glide-range-map-worker.rs` draws one map for each JSON line it reads: the benchmark and the comparisons
  drive it.
- `tests/maps.rs` checks nine maps, text by text and line by line, against what the Python version drew. Their files
  are made up. After a deliberate change of the Python maps, `tests/make_expected.py` reads the new ones.
- One known difference: where two points of a line need the same altitude to within a nanometre, the dot that marks
  the lowest one can be at the other point. The altitudes written there are the same.
