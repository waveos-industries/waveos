.PHONY: fmt lint test build verify web

fmt:
	cargo fmt --all --check

lint:
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

test:
	cargo test --workspace --locked

build:
	cargo build --workspace --release --locked

verify: fmt lint test build

web:
	bun run --cwd web typecheck
	bun run --cwd web test
	bun run --cwd web build
