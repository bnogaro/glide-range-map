.PHONY: dev lint format test test-network audit build

dev:
	uv sync --extra gui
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
# CVE-2026-137940: Pillow crashes in ImageMath, which nothing here calls, and has no fixed release yet. Remove the
# exception, here and in audit.yml, once there is one
audit:
	uv run --locked pip-audit --skip-editable --ignore-vuln CVE-2026-137940

build:
	uv build
