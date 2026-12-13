.PHONY: toolchain dependencies fmt lint test integration build verify web web-fmt web-lint web-typecheck web-test web-build knip doctor assets-check security hooks-install hooks-uninstall hooks-check release-notes-check release-check workflow-check catalog

.NOTPARALLEL:

toolchain:
	bun scripts/workflow.ts toolchain

dependencies: toolchain
	bun install --frozen-lockfile --ignore-scripts
	cd web && bun install --frozen-lockfile --ignore-scripts

fmt:
	cargo fmt --all --check

lint:
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

test:
	cargo test --workspace --locked

integration:
	cargo test -p wave-daemon --test ipc --locked -- --ignored

build: assets-check
	cargo build --workspace --release --locked

verify: fmt web-fmt web-lint web-typecheck web-test assets-check lint test integration hooks-check build

web-fmt: toolchain
	bun run format:check

web-lint: toolchain
	bun run lint

web-typecheck: toolchain
	bun run --cwd web typecheck

web-test: toolchain
	bun run --cwd web test

web-build: toolchain
	bun run --cwd web build

web: web-fmt web-lint web-typecheck web-test web-build

knip: toolchain
	bun run knip

doctor: toolchain
	bun run doctor

assets-check: toolchain
	bun scripts/workflow.ts assets-check

security:
	cd web && bun audit
	bun audit
	cargo audit --file Cargo.lock
	cargo deny check advisories bans licenses sources

catalog: toolchain
	bun scripts/catalog.ts

hooks-install: toolchain
	bun scripts/workflow.ts hooks-install

hooks-uninstall:
	bun scripts/workflow.ts hooks-uninstall

hooks-check: toolchain
	bun test scripts/tests

release-notes-check: toolchain
	bun scripts/release-notes.ts check "$(BASE)" "$(HEAD)"

release-check: toolchain
	bun scripts/release.ts check "$(VERSION)"

workflow-check:
	go run github.com/rhysd/actionlint/cmd/actionlint@v1.7.12 -shellcheck= .github/workflows/*.yml
