# Compilation Guide for Abrial Backend

Due to Windows Group Policy restrictions, the Rust backend must be compiled in WSL 2.

## Prerequisites

- Windows 11 with WSL 2 enabled
- Ubuntu 20.04+ on WSL
- Rust toolchain installed in WSL
- Docker Desktop (optional, for containerized build)

## Setup WSL Environment (One-time)

```bash
# 1. Enter WSL
wsl

# 2. Update apt packages
sudo apt update && sudo apt upgrade -y

# 3. Install Rust (if not already installed)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source $HOME/.shell/env

# 4. Install build dependencies
sudo apt install -y build-essential libssl-dev pkg-config libpq-dev

# 5. Verify Rust installation
rustc --version
cargo --version
```

## Compile the Backend

### Option 1: Direct Compilation in WSL

```bash
# 1. Navigate to project directory
cd /mnt/c/xampp/htdocs/01/ab

# 2. Compile the project
cd backend
cargo build --release

# 3. Output binary
./target/release/server
```

**Expected output**:
```
   Compiling abrial-api v0.1.0 (...)
    Finished `release` profile [opt-level=3, lto=true, codegen-units=1, strip = true] target(s)
✓ Binary at: ./target/release/server (~7MB)
```

### Option 2: Using Provided Build Script

```bash
# From WSL
cd /mnt/c/xampp/htdocs/01/ab
bash build_wsl.sh
```

**Script does**:
1. Checks WSL environment
2. Installs dependencies if needed
3. Compiles backend in release mode
4. Verifies binary creation
5. Copies binary to expected location

### Option 3: Docker Build (Recommended for Production)

```bash
# From Windows PowerShell or any terminal
cd C:\xampp\htdocs\01\ab

# Build Docker image
docker build -f backend/Dockerfile -t abrial-api:latest .

# Verify image
docker images | grep abrial

# Run with docker-compose
docker-compose up -d
```

## Common Issues

### "command not found: cargo"
**Solution**: 
```bash
# In WSL, source Rust environment
source $HOME/.cargo/env
```

### "Cannot find PostgreSQL development files"
**Solution**:
```bash
# Install libpq-dev
sudo apt install -y libpq-dev
```

### "OpenSSL not found"
**Solution**:
```bash
# Install OpenSSL development files
sudo apt install -y libssl-dev pkg-config
```

### "Compilation very slow"
**Solution**:
```bash
# Use -j flag to limit parallel jobs
cargo build --release -j 2

# Or allocate more memory to WSL (edit .wslconfig)
# [wsl2]
# memory=8GB
# processors=4
```

## Running Compiled Backend

### Directly in WSL

```bash
# Navigate to backend directory
cd /mnt/c/xampp/htdocs/01/ab/backend

# Set environment variables
export DATABASE_URL=postgresql://abrial_dev:dev_password_123@localhost:5432/abrial
export REDIS_URL=redis://localhost:6379
export ELASTICSEARCH_URL=http://localhost:9200
export JWT_SECRET=dev_secret_key

# Run the server
./target/release/server
```

### Via Docker Compose (Recommended)

```bash
# From Windows or WSL, in project root
cd C:\xampp\htdocs\01\ab  # or /mnt/c/xampp/htdocs/01/ab from WSL

# Start all services
docker-compose up

# Or in background
docker-compose up -d

# Check logs
docker-compose logs -f api

# Stop services
docker-compose down
```

## Development Workflow

### Quick Recompile During Development

```bash
# In WSL, inside /mnt/c/xampp/htdocs/01/ab/backend
cargo build
cargo check  # Quick compile check without linking
```

### Run Tests

```bash
# Unit tests
cargo test --lib

# Integration tests (requires running services)
bash ../backend/tests/search_tests.sh
```

### Profile Build Times

```bash
# See which dependencies take longest
cargo build -j 1 -v

# Generate timing report
cargo clean
time cargo build --release
```

## Binary Information

**Default binary location**: `backend/target/release/server`

**Binary size**: ~7MB (stripped, optimized)

**Features**:
- Statically linked where possible
- LTO enabled for optimizations
- Single codegen unit for maximum optimization
- Symbols stripped for minimal size

## Troubleshooting Build Script

The `build_wsl.sh` script included in the project:

```bash
#!/bin/bash
# Located at: build_wsl.sh

# Sets up WSL environment
# Installs required dependencies
# Compiles backend in release mode
# Verifies successful compilation

bash build_wsl.sh
```

**To make it executable**:
```bash
chmod +x build_wsl.sh
```

## Next Steps

1. ✅ Compile backend
2. ✅ Verify compilation succeeded
3. ✅ Run with Docker Compose
4. ✅ Access API at http://localhost:8000
5. ✅ Run test suite: `bash backend/tests/search_tests.sh`

## Performance Tips

**For faster compilation**:
- Use `cargo build` for dev (faster)
- Use `cargo build --release` for production
- Use `cargo check` to verify without linking
- Increase WSL memory allocation in `.wslconfig`

**To reduce binary size**:
- Already enabled: LTO, opt-level=3, strip=true
- Consider: `cargo strip` for further reduction

## References

- [The Cargo Book](https://doc.rust-lang.org/cargo/)
- [Rust on Windows & WSL](https://www.rust-lang.org/what/wasm/)
- [WSL Documentation](https://learn.microsoft.com/en-us/windows/wsl/)

---

**Last Updated**: 2026-12-04
**Status**: Production Ready
