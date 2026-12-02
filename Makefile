.PHONY: help setup build test dev run clean fmt lint docker-up docker-down migrate seed

help:
	@echo "Abrial Development Commands"
	@echo "=============================="
	@echo ""
	@echo "Setup & Installation:"
	@echo "  make setup          Install all dependencies (Rust + Node)"
	@echo "  make build          Build both backend and frontend"
	@echo ""
	@echo "Development:"
	@echo "  make dev            Start dev environment (docker + cargo run)"
	@echo "  make run            Run backend only (cargo run)"
	@echo "  make test           Run all tests"
	@echo "  make fmt            Format code (cargo fmt + prettier)"
	@echo "  make lint           Lint code (clippy + eslint)"
	@echo ""
	@echo "Docker:"
	@echo "  make docker-up      Start PostgreSQL, Redis, Elasticsearch"
	@echo "  make docker-down    Stop all containers"
	@echo "  make docker-logs    View container logs"
	@echo "  make docker-clean   Remove all containers and volumes"
	@echo ""
	@echo "Database:"
	@echo "  make migrate        Run database migrations"
	@echo "  make seed           Seed database with example data"
	@echo ""
	@echo "Cleanup:"
	@echo "  make clean          Remove build artifacts"
	@echo ""

setup:
	@echo "Installing Rust dependencies..."
	cd backend && cargo build
	@echo "Installing Node.js dependencies..."
	cd frontend && npm install
	@echo "✓ Setup complete!"

build:
	@echo "Building backend..."
	cd backend && cargo build --release
	@echo "Building frontend..."
	cd frontend && npm run build
	@echo "✓ Build complete!"

test:
	@echo "Running Rust tests..."
	cd backend && cargo test
	@echo "Running TypeScript tests..."
	cd frontend && npm test
	@echo "✓ Tests complete!"

dev:
	@echo "Starting development environment..."
	docker-compose up -d
	@echo "Waiting for services to be ready..."
	sleep 5
	@echo "Starting backend server..."
	cd backend && cargo run

run:
	@echo "Starting backend server..."
	cd backend && cargo run

fmt:
	@echo "Formatting Rust code..."
	cd backend && cargo fmt
	@echo "Formatting TypeScript/React..."
	cd frontend && npm run format || npx prettier --write src
	@echo "✓ Code formatted!"

lint:
	@echo "Linting Rust code..."
	cd backend && cargo clippy -- -D warnings
	@echo "Linting TypeScript/React..."
	cd frontend && npm run lint || npx eslint src --max-warnings 0
	@echo "✓ Linting complete!"

docker-up:
	@echo "Starting Docker containers..."
	docker-compose up -d
	@echo "Waiting for services..."
	sleep 10
	@echo "✓ Services running!"
	@echo ""
	@echo "Services:"
	@echo "  PostgreSQL:    localhost:5432 (user: abrial_dev, pass: dev_password_123)"
	@echo "  Redis:         localhost:6379"
	@echo "  Elasticsearch: http://localhost:9200"

docker-down:
	@echo "Stopping containers..."
	docker-compose down
	@echo "✓ Containers stopped"

docker-logs:
	docker-compose logs -f

docker-clean:
	@echo "Removing all containers and volumes..."
	docker-compose down -v
	@echo "✓ Cleaned!"

migrate:
	@echo "Running database migrations..."
	psql -h localhost -U abrial_dev -d abrial -f backend/migrations/001_initial_schema.sql
	@echo "✓ Migrations complete!"

seed:
	@echo "Seeding database with example data..."
	psql -h localhost -U abrial_dev -d abrial -f backend/migrations/002_seed_data.sql
	@echo "✓ Database seeded!"

clean:
	@echo "Cleaning build artifacts..."
	cd backend && cargo clean
	cd frontend && rm -rf node_modules build dist
	@echo "✓ Cleaned!"

check:
	@echo "Running checks..."
	cd backend && cargo check
	cd frontend && npm run type-check
	@echo "✓ All checks passed!"

.DEFAULT_GOAL := help
