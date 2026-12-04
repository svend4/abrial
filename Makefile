.PHONY: help build build-frontend build-all test test-backend test-frontend check type-check fmt fmt-check lint lint-frontend dev-server dev-frontend demo docker-up docker-down docker-logs clean

help:
	@echo "Abrial Active Semantic Network (Backend + Web API + Frontend)"
	@echo "============================================================="
	@echo ""
	@echo "  make build          Build Rust workspace (abrial-core, abrial-cli, abrial-server)"
	@echo "  make build-frontend Build production React/Vite bundle"
	@echo "  make build-all      Build both backend and frontend"
	@echo "  make test           Run all backend and frontend tests"
	@echo "  make test-backend   Run Rust workspace unit, integration, CLI, and HTTP tests"
	@echo "  make test-frontend  Run Vitest frontend test suite"
	@echo "  make check          Fast cargo check + TypeScript type-check"
	@echo "  make lint           Run clippy (-D warnings) and ESLint (--max-warnings 0)"
	@echo "  make fmt            Format Rust code with rustfmt"
	@echo "  make fmt-check      Verify Rust formatting"
	@echo "  make dev-server     Run persistent abrial-server on http://127.0.0.1:8000"
	@echo "  make dev-frontend   Run Vite dev server on http://127.0.0.1:3000"
	@echo "  make demo           Run CLI verification against class1.AB and TestDB.ab"
	@echo "  make docker-up      Build and start persistent backend + frontend via Docker Compose"
	@echo "  make docker-down    Stop Docker Compose stack (preserves abrial_data volume)"
	@echo "  make docker-logs    Tail Docker Compose logs"
	@echo "  make clean          Remove Cargo and Vite build artifacts"

build:
	cd backend && cargo build --workspace --release

build-frontend:
	npm --prefix frontend run build

build-all: build build-frontend

test: test-backend test-frontend

test-backend:
	cd backend && cargo test --workspace

test-frontend:
	npm --prefix frontend test

check:
	cd backend && cargo check --workspace --all-targets
	npm --prefix frontend run type-check

type-check:
	npm --prefix frontend run type-check

fmt:
	cd backend && cargo fmt --all

fmt-check:
	cd backend && cargo fmt --all -- --check

lint: lint-frontend
	cd backend && cargo clippy --workspace --all-targets -- -D warnings

lint-frontend:
	npm --prefix frontend run lint

dev-server:
	cd backend && cargo run --bin abrial-server -- --host 127.0.0.1 --port 8000 --roget-path ../class1.AB --data-dir ../data_local

dev-frontend:
	npm --prefix frontend run dev

demo:
	cd backend && cargo run --bin abrial -- check ../class1.AB
	cd backend && cargo run --bin abrial -- check ../TestDB.ab
	cd backend && cargo run --bin abrial -- inspect ../class1.AB --stats
	cd backend && cargo run --bin abrial -- query ../class1.AB "ISA(Sub, List)"

docker-up:
	docker compose up --build -d

docker-down:
	docker compose down

docker-logs:
	docker compose logs -f

clean:
	cd backend && cargo clean
	rm -rf frontend/dist

.DEFAULT_GOAL := help
