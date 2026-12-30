.PHONY: dev lint format test test-network expected audit build

# the compiler itself comes with rustup, in the version of rust-toolchain.toml
dev:
	cargo install --locked prek cargo-llvm-cov cargo-audit
	prek install

lint:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings

format:
	cargo fmt

test:
	cargo llvm-cov --locked --fail-under-lines 95

# the tests CI leaves out: they download the published site, terrain and airspace files
test-network:
	cargo test --locked --test real_files -- --ignored

# after a deliberate change of what is drawn: write the maps that tests/maps.rs compares with, then read the diff
expected:
	cargo test --locked --test maps -- --ignored write_the_expected_maps

# RUSTSEC-2026-0370, -0371 and -0372: three crates merged into zbus 6, with no known flaw. Only the window's support for
# screen readers on Linux still uses them. Remove the exceptions, here and in audit.yml, once egui has moved on
audit:
	cargo audit --deny warnings --ignore RUSTSEC-2026-0370 --ignore RUSTSEC-2026-0371 --ignore RUSTSEC-2026-0372

build:
	cargo build --locked --release
