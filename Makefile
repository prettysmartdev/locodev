.PHONY: check test build fmt
check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo test --workspace --locked

test:
	cargo test --workspace --locked

build:
	cargo build --workspace --locked

fmt:
	cargo fmt --all
