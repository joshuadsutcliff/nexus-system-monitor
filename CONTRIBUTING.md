# Contributing to Nexus System Monitor

Thank you for your interest in contributing to Nexus System Monitor.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (`rustup` installs it automatically).
- Platform build dependencies for macOS, Linux, or Windows (see the [Build from Source](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Build-from-Source) wiki page).

## Development Checks

Before opening a pull request, run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
```

## Pull Request Guidelines

- Keep pull requests focused on one bug fix or feature.
- Preserve Nexus's telemetry honesty contract: never fabricate zero values for unavailable or unpermitted sensors.
- Add unit tests for new logic and update wiki/README documentation when user-visible behavior changes.
