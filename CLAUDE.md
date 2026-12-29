# glide-range-map

The development rules follow [gpx2roadbook](https://github.com/bnogaro/gpx2roadbook)'s: when something isn't settled here, do as it does there.

## Commands

```bash
make dev           # uv sync + prek hooks
make lint          # ruff format --check, ruff check (every rule), ty check src/ tests/
make format
make test          # pytest, branch coverage ≥ 95%
make audit         # pip-audit on the locked dependencies
```

Python 3.12+ (the dev env is pinned to 3.14 by `.python-version`), uv only (no pip). Single test: `uv run pytest tests/test_package.py -k name --no-cov`.

## Layout

- `src/glide_range_map/`: the package
- `tests/`: pytest

## Conventions and gotchas

- Conventional Commits (commitizen hook). Never rewrite main's history.
- An altitude printed too low is dangerous: round up, take the higher of two elevations, and give no circles to a site whose elevation is unknown. A change to any of this needs a test.
- No `# noqa` or ignore without its reason beside it.
- Tests stay offline.
- `uv.lock` is written by uv (`uv add`, `uv lock`), never by hand.
- GitHub Actions are pinned to a commit SHA, with the version in a comment.
