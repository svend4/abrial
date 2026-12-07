#!/bin/bash

# Build script for WSL 2 Rust compilation

PROJECT_DIR="C:\xampp\htdocs\01\ab"
WSL_PATH="/mnt/c/xampp/htdocs/01/ab"

echo "Building Abrial API in WSL 2..."
echo "================================"
echo "Project: $PROJECT_DIR"
echo "WSL Path: $WSL_PATH"

# Run cargo check in WSL
/c/Windows/system32/wsl bash -c "cd $WSL_PATH/backend && cargo check 2>&1"

exit $?
