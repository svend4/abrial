.DEFAULT_GOAL := help
.PHONY: help setup build test check lint fmt dev run docker-up docker-down docker-clean docker-logs migrate seed clean

help:
	@echo "make setup        Generate local .env and install frontend development dependencies"
	@echo "make dev          Build and start PostgreSQL, the API, and the web UI"
	@echo "make build        Build the two application images"
	@echo "make test         Run Rust, frontend and documentation checks"
	@echo "make migrate      Start the API and apply pending database migrations"
	@echo "make seed         Create example data using ABRIAL_API_KEY"
	@echo "make docker-down  Stop the stack and retain data"

setup:
	node scripts/init-env.mjs
	npm --prefix frontend ci

build:
	node scripts/init-env.mjs
	docker compose build

dev docker-up:
	node scripts/init-env.mjs
	docker compose up --build --wait

run:
	cargo run --locked --manifest-path backend/Cargo.toml

test:
	cargo test --locked --manifest-path backend/Cargo.toml
	npm --prefix frontend test
	node docs/tools/check-docs.mjs

check:
	cargo check --locked --all-targets --manifest-path backend/Cargo.toml
	npm --prefix frontend run type-check
	node docs/tools/check-docs.mjs

lint:
	cargo clippy --locked --all-targets --manifest-path backend/Cargo.toml -- -D warnings
	npm --prefix frontend run lint

fmt:
	cargo fmt --manifest-path backend/Cargo.toml
	npm --prefix frontend run format

migrate:
	node scripts/init-env.mjs
	docker compose up --build --wait postgres backend

seed:
	node docs/tools/api-example.mjs --seed

docker-down:
	docker compose down

docker-clean:
	docker compose down -v

docker-logs:
	docker compose logs -f

clean:
	cargo clean --manifest-path backend/Cargo.toml
	node -e "require('node:fs').rmSync('frontend/dist',{recursive:true,force:true})"
