# Development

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
