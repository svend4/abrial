# Contributing to Abrial

We welcome contributions! This document provides guidelines for contributing.

## Code of Conduct

Please read [CODE_OF_CONDUCT.md](./CODE_OF_CONDUCT.md) first.

## Getting Started

1. Fork the repository
2. Clone your fork: `git clone https://github.com/YOUR_USERNAME/abrial.git`
3. Create a branch: `git checkout -b feature/your-feature-name`
4. Set up environment: `make setup`

## Development Workflow

### Running Tests
```bash
make test
```

### Code Quality
```bash
make fmt      # Format code
make lint     # Check for issues
```

### Starting Development
```bash
make dev      # Start full development environment
```

## Submitting Changes

1. Make your changes
2. Write or update tests
3. Run `make fmt` to format code
4. Run `make test` to verify
5. Commit with descriptive message
6. Push and create a Pull Request

## Commit Messages

- Use present tense ("Add feature" not "Added feature")
- Use imperative mood ("Move cursor to..." not "Moves cursor to...")
- Limit to 50 characters
- Reference issues when applicable

## Pull Request Process

1. Update documentation if needed
2. Add tests for new functionality
3. Ensure all tests pass
4. Wait for review and address feedback
5. Squash commits if requested

## Questions?

- Open an issue for bugs
- Use Discussions for questions
- Check existing issues first

Thank you for contributing! 🎉
