.PHONY: dev lint format test test-network audit build

dev:
	uv sync
	uv run prek install

lint:
	uv run ruff format --check .
	uv run ruff check .
	uv run ty check src/ tests/

format:
	uv run ruff check --fix .
	uv run ruff format .

test:
	uv run pytest

# the tests CI leaves out: they download the published site files
test-network:
	uv run pytest -m network --no-cov

# audits the locked dependencies; the project itself is the local editable install, not a PyPI release, so skip it
audit:
	uv run --locked pip-audit --skip-editable

build:
	uv build
