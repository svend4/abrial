.PHONY: help build test check fmt fmt-check lint demo clean

help:
	@echo "Abrial Core Engine (Stage 1: Rust Workspace)"
	@echo "============================================"
	@echo ""
	@echo "  make build      Build abrial-core and abrial-cli (release)"
	@echo "  make test       Run full workspace unit, integration, and CLI tests"
	@echo "  make check      Fast cargo check across workspace"
	@echo "  make fmt        Format all Rust code with rustfmt"
	@echo "  make fmt-check  Verify formatting without modifying files"
	@echo "  make lint       Run clippy with -D warnings"
	@echo "  make demo       Run CLI verification against class1.AB and TestDB.ab"
	@echo "  make clean      Remove Cargo build artifacts"

build:
	cd backend && cargo build --workspace --release

test:
	cd backend && cargo test --workspace

check:
	cd backend && cargo check --workspace --all-targets

fmt:
	cd backend && cargo fmt --all

fmt-check:
	cd backend && cargo fmt --all -- --check

lint:
	cd backend && cargo clippy --workspace --all-targets -- -D warnings

demo:
	cd backend && cargo run --bin abrial -- check ../class1.AB
	cd backend && cargo run --bin abrial -- check ../TestDB.ab
	cd backend && cargo run --bin abrial -- inspect ../class1.AB --stats
	cd backend && cargo run --bin abrial -- query ../class1.AB "ISA(Sub, List)"

clean:
	cd backend && cargo clean

.DEFAULT_GOAL := help
