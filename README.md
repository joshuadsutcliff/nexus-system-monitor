<a id="readme-top"></a>

<div align="center">
  <img src="Nexus System Monitor.png" width="112" alt="Nexus System Monitor icon">
  <h1>Nexus System Monitor</h1>
  <p><strong>See what's happening inside your computer.</strong></p>
  <p>Nexus is a free, open-source system monitor and process manager for Windows, macOS, and Linux. Track hardware performance, investigate resource spikes, find locked files, and discover what's consuming your disk space.</p>
  <p>Built in Rust with a GPU-accelerated interface. No accounts, usage analytics, or automatic crash uploads.</p>

  <p>
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest"><img src="https://img.shields.io/github/v/release/joshuadsutcliff/nexus-system-monitor?label=latest%20release" alt="Latest release"></a>
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/actions/workflows/ci.yml?query=branch%3Amain"><img src="https://github.com/joshuadsutcliff/nexus-system-monitor/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="License: MIT"></a>
    <a href="#install"><img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-0A84FF" alt="Platforms: macOS, Windows, Linux"></a>
  </p>

  <p>
    <a href="https://www.joshuasutcliff.com/projects/nexus-system-monitor"><strong>Download</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/wiki"><strong>Documentation</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/CHANGELOG.md"><strong>Changelog</strong></a>
  </p>
</div>

<p align="center">
  <a href="docs/screenshots/dashboard-macos.png">
    <img src="docs/screenshots/dashboard-macos.png" alt="Nexus System Monitor Dashboard on macOS showing CPU load, memory composition, power, temperature, and top active processes">
  </a>
  <br>
  <sub>CPU load, memory use, power, and the busiest processes on macOS.</sub>
</p>

<a id="install"></a>

## Download

Get the recommended installer for your system on the [Nexus project page](https://www.joshuasutcliff.com/projects/nexus-system-monitor), or browse every package on [GitHub Releases](https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest):

- **macOS (13.0+, Apple Silicon and Intel):** DMG installer (`Nexus-Mac-Apple-Silicon-<version>.dmg` or `Nexus-Mac-Intel-<version>.dmg`). Developer ID signed and Apple notarized.
- **Windows (10 1809 / build 17763+, x64 and ARM64):** Setup installer (`Nexus-Windows-Installer-<version>.exe` or `Nexus-Windows-ARM-Installer-<version>.exe`). Current release builds carry `.minisig` update signatures and are not Authenticode signed, so Windows SmartScreen may prompt on first run.
- **Linux (x64 and ARM64):** AppImage (`Nexus-Linux-<version>.AppImage`) or Debian/Ubuntu `.deb` (`Nexus-Linux-<version>.deb`) on x64; portable and CLI `.tar.gz` archives on x64 and ARM64.

Portable archives, standalone CLI packages, install commands, verification steps, and macOS CLI bundle paths live in [Wiki: Installation](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Installation) and [Wiki: Updates and Signatures](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Updates-and-Signatures). Package filenames use the numeric version without a leading `v` (for example, `0.15.0`).

## Features

- **Live monitoring:** Track CPU, GPU, memory, temperatures, power, disk activity, SMART health, and network traffic in real time.
- **Process manager:** Find resource-hungry apps, toggle low-power Efficiency Mode, adjust priorities, and close unresponsive processes. Nexus checks process identity (`PID`, start timestamp, and user ID) twice against the OS kernel before acting so a reused PID cannot be hit by mistake.
- **Activity Recorder:** Rewind a recording to see what happened during a slowdown or temperature spike, or diff process snapshots.
- **File Lock Finder:** Drop a locked file or folder into Nexus to see which process holds it open and release it cleanly.
- **Disk analyzer:** Explore storage usage with a squarified treemap, locate large folders, and find exact SHA-256 duplicate files on demand.
- **Network Radar:** Discover devices on your local network on latency rings and inspect nearby Wi-Fi channels.

## Know which readings you can trust

An unavailable temperature shouldn't look like 0°C. Open **Data Accuracy** ([view screenshot](docs/screenshots/data-accuracy-macos.png)) to see which readings come directly from hardware, which are estimates, and which need OS permissions.

Hardware coverage and permissions vary by OS, sensor, and process ownership. Core monitoring, process control, and standard NVMe/SATA SMART health run unprivileged without bundled kernel drivers. On macOS, Wi-Fi network names require Location Services, protected folders require Full Disk Access, and inspecting UID 0 system daemons requires elevation. On Windows, motherboard VRM, DIMM, and fan RPM sensors require an opt-in local bridge to HWiNFO64 or LibreHardwareMonitor. On Linux, `/proc/*/fd` and RAPL powercap access depend on kernel permissions. See [Wiki: Known Limits](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Known-Limits) for the full breakdown.

## Explore Nexus

Click any screenshot to view it at full resolution.

<p align="center">
  <a href="docs/screenshots/processes-macos.png">
    <img src="docs/screenshots/processes-macos.png" width="740" alt="Nexus System Monitor Processes view showing sortable CPU and memory columns, List/Tree/App Group modes, and File Lock Finder">
  </a>
  <br>
  <sub><strong>Processes:</strong> live search, List/Tree/App Group modes, process inspector, and File Lock Finder.</sub>
</p>

<p align="center">
  <a href="docs/screenshots/disk-space-macos.png">
    <img src="docs/screenshots/disk-space-macos.png" width="740" alt="Nexus System Monitor Disk Space Analyzer showing a nested treemap, category breakdown, and largest folders">
  </a>
  <br>
  <sub><strong>Disk Space:</strong> on-demand treemap, file type breakdown, duplicate finder, and volume usage.</sub>
</p>

<p align="center">
  <a href="docs/screenshots/activity-recorder-macos.png">
    <img src="docs/screenshots/activity-recorder-macos.png" width="740" alt="Nexus System Monitor Activity Recorder showing stacked CPU, GPU, Power, and Temp timeline tracks">
  </a>
  <br>
  <sub><strong>Activity Recorder:</strong> aligned CPU, GPU, power, and thermal tracks with a shared scrubber.</sub>
</p>

<p align="center">
  <a href="docs/screenshots/network-radar-macos.png">
    <img src="docs/screenshots/network-radar-macos.png" width="740" alt="Nexus System Monitor Network Radar showing concentric latency rings, discovered LAN devices, and Wi-Fi status">
  </a>
  <br>
  <sub><strong>Network Radar:</strong> local network latency rings, discovered devices, and Wi-Fi spectrum diagnostics.</sub>
</p>

## Customize your workspace

Choose from 13 visual styles and 23 color themes. Fresh installs match your operating system automatically while preserving saved preferences on upgrade. Build custom pages around the sensors you care about, or detach a transparent mini-monitor to keep key numbers in view while you work.

<p align="center">
  <a href="docs/screenshots/popout-winamp-macos.png">
    <img src="docs/screenshots/popout-winamp-macos.png" width="290" alt="Winamp-styled transparent pop-out mini-monitor showing live CPU, GPU, memory, and thermal readouts">
  </a>
  <br>
  <sub>The detached Winamp pop-out mini-monitor (one of five bundled skins).</sub>
</p>

<p align="center">
  <a href="docs/screenshots/style-showcase.gif">
    <img src="docs/screenshots/style-showcase.gif" width="740" alt="Animated tour cycling through all 13 visual styles in Nexus System Monitor">
  </a>
  <br>
  <sub>Animated tour of all 13 styles (<a href="docs/screenshots/style-macos27.png">static preview</a> &middot; <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Themes">full style and theme gallery</a>).</sub>
</p>

## Privacy and performance

Nexus stores system metrics, preferences, and SQLite history locally. It collects no usage analytics and sends no automatic crash reports. Desktop builds check GitHub Releases once every 24 hours for signed updates by default (opt out in **Settings > Remote & Updates**). Internet benchmarks, LAN radar scans, alert webhooks, Prometheus metrics, encrypted companion remote streaming, Windows loopback sensor bridges, and local stdio MCP access (`nexus --mcp`) run only when you trigger or enable them. Read [PRIVACY.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/PRIVACY.md) for every trigger, default, and destination.

The UI, core, disk, automation, and CLI crates enforce `#![forbid(unsafe_code)]`, with platform FFI isolated in collector and glass crates. Automated tests verify 0 Hz UI redraw scheduling when idle across all 13 styles (this measures UI repaint cadence, not background OS sampling), check WCAG 2.2 AA contrast ratios across all 299 style-by-theme color combinations (`>= 4.5:1` text and `>= 3.0:1` focus rings), and expose native AccessKit trees. See [TESTING.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/TESTING.md) for test scopes and measurement steps, and [docs/architecture/README.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/docs/architecture/README.md) for internals.

## Command-line tools

The `nexus` binary ships inside the macOS app bundle and in all standalone CLI archives:

```sh
nexus status
nexus processes --sort cpu -n 20
nexus disk scan . --max-depth 4
nexus tui
```

See [Wiki: CLI and TUI](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/CLI-and-TUI) and [Wiki: Keyboard Shortcuts](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Keyboard-Shortcuts) for all subcommands, environment variables, and shortcuts.

## Build from source

`rust-toolchain.toml` pins Rust `1.100.0`:

```sh
git clone https://github.com/joshuadsutcliff/nexus-system-monitor.git
cd nexus-system-monitor
cargo build --release -p nexus-ui --bin nexus-monitor -p nexus-cli --bin nexus
./target/release/nexus-monitor
```

See [Wiki: Build from Source](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki/Build-from-Source) for Linux system libraries and packaging scripts, [CONTRIBUTING.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/CONTRIBUTING.md) for pull request checks, and [TESTING.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/TESTING.md) for verification suites.

---

## Support, security, and credits

- **Support:** [Report a bug](https://github.com/joshuadsutcliff/nexus-system-monitor/issues/new?template=bug_report.md) · [Request a feature](https://github.com/joshuadsutcliff/nexus-system-monitor/issues/new?template=feature_request.md) · [Project website](https://www.joshuasutcliff.com/projects/nexus-system-monitor)
- **Contributing:** Read [CONTRIBUTING.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/CONTRIBUTING.md) before opening a pull request.
- **Security:** Report vulnerabilities privately via [SECURITY.md](https://github.com/joshuadsutcliff/nexus-system-monitor/blob/main/SECURITY.md).
- **License:** Released under the [MIT License](LICENSE).
- **Credits:** Built with [egui](https://github.com/emilk/egui), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [ratatui](https://github.com/ratatui/ratatui), and [minisign-verify](https://github.com/jedisct1/rust-minisign-verify). Bundled fonts (`Inter`, `JetBrains Mono`, `Michroma`, `Silkscreen`) are licensed under SIL OFL 1.1. KDE Breeze theme colors are adapted from the KDE Breeze color scheme files (LGPL-2.0-or-later, KDE contributors).

<p align="right">(<a href="#readme-top">back to top</a>)</p>
