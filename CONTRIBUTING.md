# Contributing to Aperture

Thank you for your interest in contributing to Aperture! This document provides guidelines and information for contributors.

## Getting Started

1. **Fork the repository** on GitHub
2. **Clone your fork** locally:
   ```bash
   git clone https://github.com/YOUR_USERNAME/aperture.git
   cd aperture
   ```
3. **Create a new branch** for your feature or bugfix:
   ```bash
   git checkout -b feature/your-feature-name
   ```

## Development Setup

### Prerequisites

- Rust 1.91.0 or later (MSRV; CI explicitly checks the locked default, no-default, and all-feature builds)
- Git

### Local Development

```bash
# Install dependencies and build
cargo build

# Run tests
cargo test

# Run formatting and linting
cargo fmt
cargo clippy -- -D warnings

# Run integration tests
cargo test --test '*'
```

### Git Hooks

This project uses git hooks (`.github/hooks/`) to ensure code quality. Activate them once after cloning:

```bash
git config core.hooksPath .github/hooks
```

The pre-commit hook will automatically:

- Format code (`cargo fmt`) and re-stage fixed files
- Lint (`cargo clippy -- -D warnings`)
- Run structural linting (`ast-grep scan`) on staged files
- Run tests (`cargo test`)

The commit-msg hook enforces [Conventional Commits](https://www.conventionalcommits.org/) format.

## Code Guidelines

### Rust Code Style

- Follow the official [Rust Style Guide](https://doc.rust-lang.org/nightly/style-guide/)
- Use `cargo fmt` to format your code
- Address all `cargo clippy` warnings
- Write comprehensive tests for new functionality

### Testing

- **Unit tests**: In `tests/` directory with `_tests.rs` suffix (~0.2s runtime)
- **Integration tests**: Full end-to-end testing using `assert_cmd` and `wiremock` (~9s runtime)
- **Test coverage**: Aim for high test coverage of new code
- **Test isolation**: Ensure tests can run in parallel safely

#### Running Tests

```bash
# Run all tests (unit + integration)
cargo test

# Run unit tests only (fastest)
cargo test --no-default-features

# Run all tests including integration
cargo test --features integration

# Run specific test file
cargo test --features integration --test integration_tests
```

#### Optimized Test Execution

For faster local development, use `cargo-nextest`:

```bash
# Install nextest
cargo install cargo-nextest --locked

# Run with optimized profiles
cargo nextest run --profile fast        # Fast local development
cargo nextest run --profile default     # Standard configuration
cargo nextest run --profile ci          # CI optimized

# Or use the provided script
./scripts/test-fast.sh
```

See [ADR-007](docs/adr/007-test-suite-performance-optimization.md) for test performance optimizations and metrics.

### Documentation

- Document all public APIs with rustdoc comments
- Update README.md for user-facing changes
- Update relevant docs in `docs/` (guide.md, security.md, configuration.md, agent-integration.md)
- Create ADRs (Architecture Decision Records) for significant design decisions
- Update CHANGELOG.md following [Keep a Changelog](https://keepachangelog.com/) format

## Commit Guidelines

Follow [Conventional Commits](https://www.conventionalcommits.org/) specification:

```
<type>[optional scope]: <description>

[optional body]

[optional footer(s)]
```

### Types

- `feat`: A new feature
- `fix`: A bug fix
- `docs`: Documentation only changes
- `style`: Changes that do not affect the meaning of the code
- `refactor`: A code change that neither fixes a bug nor adds a feature
- `perf`: A code change that improves performance
- `test`: Adding missing tests or correcting existing tests
- `chore`: Changes to the build process or auxiliary tools

### Examples

```
feat(config): add base URL management commands
fix(executor): handle timeout errors properly
docs: update installation instructions
test(engine): add integration tests for command generation
```

## Pull Request Process

1. **Ensure tests pass**: Run `cargo test` before submitting
2. **Update documentation**: Include relevant documentation updates
3. **Add tests**: Include tests that cover your changes
4. **Update CHANGELOG**: Add an entry describing your changes
5. **Small, focused PRs**: Keep pull requests focused on a single feature or fix
6. **Descriptive title**: Use a clear, descriptive title for your PR

### PR Template

When creating a pull request, please include:

- **Description**: Clear description of what the PR does
- **Motivation**: Why is this change needed?
- **Testing**: How has this been tested?
- **Breaking changes**: Any breaking changes and migration notes
- **Related issues**: Link to any related issues

## Code Review Process

- All submissions require review before merging
- Reviewers will check for code quality, test coverage, and adherence to guidelines
- Address feedback promptly and professionally
- Be open to suggestions and improvements

## Release Process

Keep the major version at zero. Use a minor release for breaking changes or
significant features. Patch releases preserve compatibility. Document breaking
changes and migration steps in the changelog.

Update the package version and lockfile together. After review and CI, tag
the exact verified commit as `vX.Y.Z`. Pushing the tag starts the release
workflow for crates.io, GitHub binaries and Homebrew.

## Getting Help

- **Documentation**: Check the README and inline documentation
- **Issues**: Search existing issues before creating new ones
- **Discussions**: Use GitHub Discussions for questions and ideas
- **Code Review**: Don't hesitate to ask questions during code review

## Project Structure

```
aperture/
├── src/                    # Main source code
│   ├── config/            # Configuration management
│   ├── engine/            # Dynamic CLI generation and execution
│   ├── cache/             # Spec caching and models
│   └── ...
├── tests/                 # Integration tests
├── docs/                  # Project documentation
│   └── adr/              # Architecture Decision Records
├── scripts/               # Development and release scripts
└── .github/              # GitHub workflows and templates
```

## Code of Conduct

This project follows the [Rust Code of Conduct](https://www.rust-lang.org/policies/code-of-conduct). Please be respectful and inclusive in all interactions.

## License

By contributing to Aperture, you agree that your contributions will be licensed under the MIT License.

---

Thank you for contributing to Aperture!

The current Rust 1.91 minimum is required by standard-library APIs used by the
source (`Duration::from_mins`/`from_hours`); Rust 1.90 rejects those constructors
as unstable. The MSRV job uses explicit `cargo +1.91.0` commands so the stable
`rust-toolchain.toml` cannot silently substitute a newer compiler. All checks use
`--locked` and include test targets, default/no-default features, and all features.

### Release source and version

Prepare the changelog on main before tagging. The release workflow generates
notes from the tagged revision and leaves the branch unchanged. The release
helper prepares both Cargo files and stops for review when the requested
version differs. After CI passes, rerun it from clean main at the same revision
as origin/main. It runs a locked check and asks for confirmation before pushing
only the requested tag.

For a manual release, select the existing release tag as the workflow ref
(or main at that exact commit) and enter the same `vX.Y.Z` tag. The tag must
resolve to the event commit on main's history and match the package version.
The binary size workflow measures the selected commit. Its optional version
input checks the package version. Only branch runs can record measurements,
and a concurrent branch update prevents a stale push.
