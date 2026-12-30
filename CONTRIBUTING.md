# Contributing to Nexus System Monitor

Thank you for your interest in contributing to Nexus System Monitor.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (currently Rust `1.100.0`; `rustup` installs it automatically).
- On Debian/Ubuntu Linux, install the graphics and windowing development libraries:

```sh
sudo apt-get install -y build-essential pkg-config libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libxcb-xkb-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev libvulkan-dev
```

For macOS, Windows, and packaging scripts, see [Wiki: Build from Source](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Build-from-Source). For workspace internals and crate boundaries, see [docs/architecture/README.md](docs/architecture/README.md).

## Development Checks

Before opening a pull request, run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p nexus-glass --target x86_64-pc-windows-gnu -- -D warnings
cargo test --workspace --no-fail-fast
```

See [TESTING.md](TESTING.md) for CLI verification commands, screenshot capture harnesses, accessibility test scope, and resource measurement steps.

## Pull Request Guidelines

- Keep pull requests focused on one bug fix or feature.
- Preserve `#![forbid(unsafe_code)]` in `nexus-ui`, `nexus-core`, `nexus-disk`, `nexus-automation`, and `nexus-cli`.
- Preserve Nexus's data accuracy contract: never fabricate zero values for unavailable or permission-gated sensors.
- Keep bundled fonts 100% SIL OFL 1.1 with bundled license texts (`Inter`, `JetBrains Mono`, `Michroma`, `Silkscreen`).
- Add unit tests for new logic and update README, Wiki, or architecture documentation when user-visible behavior changes.
