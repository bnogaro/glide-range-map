.PHONY: dev lint format test test-network audit build rust-lint rust-test rust-audit rust-build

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

# the Rust version, in rust/
rust-lint:
	cd rust && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings

# needs cargo-llvm-cov: cargo install cargo-llvm-cov --locked
rust-test:
	cd rust && cargo llvm-cov --locked --fail-under-lines 95

# needs cargo-audit: cargo install cargo-audit --locked
# RUSTSEC-2026-0370, -0371 and -0372: three crates merged into zbus 6, with no known flaw. Only the window's support for
# screen readers on Linux still uses them. Remove the exceptions, here and in audit.yml, once egui has moved on
rust-audit:
	cargo audit --file rust/Cargo.lock --deny warnings --ignore RUSTSEC-2026-0370 --ignore RUSTSEC-2026-0371 --ignore RUSTSEC-2026-0372

rust-build:
	cd rust && cargo build --locked --release
