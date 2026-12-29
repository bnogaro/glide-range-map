# glide-range-map
Generate aeronautical maps for gliders with glide range circles around airfields and known outlanding fields.

## Development

With [uv](https://docs.astral.sh/uv/) and make installed:

```console
make dev           # install everything, with the commit hooks
make format        # format and fix
make lint          # formatting, every ruff rule, types
make test          # tests, with at least 95% coverage
make audit         # known vulnerabilities in the dependencies
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/).
