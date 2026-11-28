.PHONY: check test build fmt
check:
	python3 scripts/check-layers.py
	./scripts/cargo fmt --all --check
	./scripts/cargo clippy --workspace --all-targets --locked -- -D warnings
	./scripts/cargo test --workspace --locked

test:
	./scripts/cargo test --workspace --locked

build:
	./scripts/cargo build --workspace --locked

fmt:
	./scripts/cargo fmt --all
