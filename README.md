# Nexus System Monitor

<p align="center">
  <img src="Nexus System Monitor.png" width="128" alt="Nexus System Monitor icon">
</p>

<p align="center">
  <strong>A native system monitor, process manager and dashboard builder for macOS, Windows and Linux, written in Rust.</strong>
</p>

<p align="center">
  <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest"><img src="https://img.shields.io/github/v/release/joshuadsutcliff/nexus-system-monitor?label=latest%20release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-0A84FF" alt="Platforms: macOS, Windows, Linux">
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/rust-1.100.0-orange" alt="Rust 1.100.0"></a>
</p>

<p align="center">
  <img src="docs/screenshots/dashboard-macos.png" alt="The Dashboard on macOS: three VFD meters, a health summary, and the Processor, Memory, Graphics and Silicon Power, and Storage and Network cards">
</p>

<p align="center">
  <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest"><strong>Download the latest release</strong></a>
</p>

---

## Why Nexus

- **Build your own dashboard.** The Dashboard is a page made of rows and tiles. Each tile picks one of 14 faces, from line charts and gauges to VFD meters. You can add more pages from templates and share them as `.nexuspage` files.
- **Every reading says where it came from.** Each metric carries a state, a quality tier and a source ID. When a sensor needs a permission or has no data yet, Nexus shows that instead of a zero.
- **Process actions check the process first.** Nexus identifies each process by its PID and start time. It checks that key twice before it sends a signal or changes priority, so a reused PID does not get the action.
- **One app on three desktops.** Native collectors for macOS, Windows and Linux. Release builds for Apple Silicon and Intel Macs, Windows x64 and ARM64, and Linux x64 and ARM64.
- **GUI and terminal.** The `nexus` command gives you snapshots, process control, a full-screen terminal dashboard and a Prometheus endpoint.

---

## Themes

Nexus ships 23 theme presets. They include Nexus Default, Crystal Glass, Clean Light, Dracula, Nord, Solarized Dark, Solarized Light, KDE Breeze Dark and KDE Breeze Light. The KDE System Scheme preset reads the colors in `~/.config/kdeglobals` on Linux. You can also make a custom preset with the color wheel in Settings.

<p align="center">
  <img src="docs/screenshots/theme-presets-macos.png" alt="Six theme presets in a 3 by 2 grid, each showing the top of the Dashboard. Top row: Nexus Default, Clean Light, Cherry Blossom. Bottom row: Neon, Outer Space, Solarized Light">
</p>

<p align="center">
  <img src="docs/screenshots/theme-switch.gif" alt="The Settings theme picker. The theme changes to Clean Light, then Neon, then Cherry Blossom">
</p>

---

## Live graphs and VFD meters

Graphs on every data tab scroll in real time. VFD meters show values as lit segments. A VFD row fits narrow tiles: a long title truncates, the value moves below it, and the strip wraps to a second line when the meters get too narrow.

<p align="center">
  <img src="docs/screenshots/live-graphs.gif" alt="The Processor card graph during a short CPU load spike">
</p>

<p align="center">
  <img src="docs/screenshots/vfd-meters.gif" alt="VFD meters for CPU Load, Memory Used and GPU Active. The CPU Load meter rises">
</p>

---

## Composable pages and edit mode

New in 0.10.0. A page has rows, columns, sections and tiles.

- **14 tile faces:** Line chart, Bar, Pie / ring, Big number, Gauge, Grid of mini charts, Table, VFD row, Color grid, Cluster grid, Disk ocean, Disk defrag, Vector tunnel and Overview card.
- **Edit mode:** Save, Discard, Add Row, Add Title and Configure Page. Undo with Cmd+Z and redo with Cmd+Shift+Z.
- **Tile drawer:** find sensors with a pattern, for example the read rate of every disk, and give each sensor its own color.
- **Page templates:** Blank page, Performance, Thermals, Disk and Network.
- **Export and import:** save a page as a `.nexuspage` file. Import checks the file before it adds the page.
- **Density:** Comfortable or Compact.

The first time you start 0.10.0, your old dashboard layout moves to a page. A tile whose sensor is gone shows "Missing sensor".

<p align="center">
  <img src="docs/screenshots/pages-macos.png" alt="A Thermals page made from the Thermals template. The Pages sidebar section lists Dashboard and Thermals">
</p>

<p align="center">
  <img src="docs/screenshots/page-edit.gif" alt="The Thermals page in edit mode. Add Row adds a row, then Discard removes it">
</p>

---

## Processes

Click a column header to sort. The table also has a header menu, a column catalog and a Show filter. Switch between List and Tree views. Add a CPU history column, and open a details pane for the selected process.

Send Signal, priority and affinity each have a dialog. The table works from the keyboard. Keyboard actions and Send Signal always ask you to confirm. Before the details pane shows a process, it checks the process start time.

<p align="center">
  <img src="docs/screenshots/processes-macos.png" alt="Process view controls (search, List, Tree, Application Group, Show filter, Details, Columns) and the first three rows, sorted by memory">
</p>

---

## Pop-out mini monitors and skins

Open a small monitor in its own borderless window. Pick one of 5 bundled skins (Console, Traces, Winamp, Windows Media Player and Windows Task Manager) and set the window level to TopMost, Normal or Desktop.

<p align="center">
  <img src="docs/screenshots/popout-winamp-macos.png" width="290" alt="The Winamp skin pop-out mini monitor with skin, window level and opacity controls, showing CPU, GPU, Memory and Thermal">
</p>

---

## Pro tool views

The sidebar has 18 views. Here are five of them.

| | |
| :---: | :---: |
| <img src="docs/screenshots/performance-macos.png" width="400" alt="Performance view"><br>**Performance:** total, user and system CPU curves, per-core activity and memory | <img src="docs/screenshots/apple-silicon-macos.png" width="400" alt="Apple Silicon view"><br>**Apple Silicon** (SoC & Thermals on Windows and Linux): CPU cluster use, GPU, power and temperatures |
| <img src="docs/screenshots/benchmarks-macos.png" width="400" alt="Benchmarks view"><br>**Benchmarks:** CPU, GPU, disk and internet suites | <img src="docs/screenshots/honesty-macos.png" width="400" alt="Honesty and Provenance view"><br>**Honesty & Provenance:** the state, quality tier and source of every sensor |
| <img src="docs/screenshots/drivers-macos.png" width="400" alt="Drivers view"><br>**Drivers:** kernel extensions and system drivers |

The other views are Summary (the Dashboard), Processes, Services, Startup Apps, Connections, Wireless & LAN Radar, Disk Space, Power & Freq, System Info, Users, Installed Apps, Flight Recorder and Settings.

---

## Settings

Settings has the theme presets, the color wheel, Density, automation with Quiet Hours and alert thresholds, and the Companion Remote Server.

<p align="center">
  <img src="docs/screenshots/settings-macos.png" alt="Settings: display and pop-out controls, 23 curated theme presets, quiet hours and alert thresholds, and the Companion Remote Server">
</p>

---

## Command line and terminal dashboard (`nexus`)

The `nexus` binary ships inside the macOS app and in the NexusCLI archives.

```bash
nexus tui                                     # Full-screen terminal dashboard
nexus status                                  # Live snapshot with the source and quality of each metric
nexus processes --sort cpu -n 20              # Top processes
nexus processes --terminate <PID> --dry-run   # Preview a process action
nexus services --running                      # OS services (launchd / systemd / Windows SCM)
nexus startup                                 # Login items and autostart entries
nexus connections --protocol tcp4             # Active sockets with the owning process
nexus wireless                                # Wi-Fi scan and LAN device radar
nexus disk-usage --path . --max-depth 4       # Disk usage by file category
nexus disk duplicates .                       # Exact duplicate files (SHA-256)
nexus health                                  # Health score from 0 to 100, with the bottleneck
nexus alerts status                           # Check alert thresholds now
nexus rules status                            # Check automation rules now
nexus benchmark --suite all --duration-secs 5 # CPU, GPU, disk and internet benchmark
nexus trace record --seconds 5                # Record a .nexustrace capture
nexus prometheus --port 9182                  # Serve a Prometheus /metrics endpoint
nexus remote --port 51843                     # Run the encrypted companion remote server
nexus doctor                                  # Audit sensors, shaders and skins
```

Run `nexus --help` for the full list. After a DMG install on macOS, the binary is at `/Applications/Nexus System Monitor.app/Contents/MacOS/nexus`. To type it as `nexus`, add that folder to your `PATH` or use a NexusCLI archive.

---

## Updates

Nexus can check for, download and install updates from inside the app with **Check for Updates...**. The update feed is signed with minisign. The app checks the signature of the feed and of the download before it installs anything. Portable updates replace only the files that Nexus shipped.

---

## Other platforms

Nexus ships builds for Windows and Linux in every [release](https://github.com/joshuadsutcliff/nexus-system-monitor/releases). The screenshots on this page are from macOS 0.10.0. The Windows and Linux builds of 0.10.0 are not hand-tested on hardware.

---

## Install

Download from the [latest release](https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest). Release file names follow this layout (replace `<version>` with the release number):

| Platform | App | Portable | CLI only |
| :--- | :--- | :--- | :--- |
| macOS, Apple Silicon | `Nexus-Mac-Apple-Silicon-<version>.dmg` | `Nexus-Mac-Apple-Silicon-Portable-<version>.tar.gz` | `Nexus-Mac-Apple-Silicon-CLI-<version>.tar.gz` |
| macOS, Intel | `Nexus-Mac-Intel-<version>.dmg` | `Nexus-Mac-Intel-Portable-<version>.tar.gz` | `Nexus-Mac-Intel-CLI-<version>.tar.gz` |
| Windows x64 | `Nexus-Windows-Installer-<version>.exe` | `Nexus-Windows-Portable-<version>.zip` | `Nexus-Windows-CLI-<version>.zip` |
| Windows ARM64 | `Nexus-Windows-ARM-Installer-<version>.exe` | `Nexus-Windows-ARM-Portable-<version>.zip` | `Nexus-Windows-ARM-CLI-<version>.zip` |
| Linux x64 | `Nexus-Linux-<version>.AppImage`, `Nexus-Linux-<version>.deb` | `Nexus-Linux-Portable-<version>.tar.gz` | `Nexus-Linux-CLI-<version>.tar.gz` |
| Linux ARM64 | | `Nexus-Linux-ARM-Portable-<version>.tar.gz` | `Nexus-Linux-ARM-CLI-<version>.tar.gz` |

**macOS:** the app is signed with a Developer ID and notarized by Apple. Open the DMG and drag the app to Applications.

**Windows:** the installers are **not code-signed**. Windows SmartScreen shows a warning when you run one. Click **More info**, then **Run anyway**. The release also has a minisign `.minisig` signature file for each Windows installer and portable zip.

**Linux:** for the AppImage, run `chmod +x Nexus-Linux-<version>.AppImage` and then start it. On Debian or Ubuntu, you can run `sudo apt install ./Nexus-Linux-<version>.deb`.

### Build from source

`rust-toolchain.toml` pins the toolchain to Rust 1.100.0. If `rustup` does not install it for you, run `rustup toolchain install 1.100.0`.

```bash
git clone https://github.com/joshuadsutcliff/nexus-system-monitor.git
cd nexus-system-monitor
cargo build --release -p nexus-ui --bin nexus-monitor -p nexus-cli --bin nexus
./target/release/nexus-monitor
```

On Debian or Ubuntu, install these packages first (the release workflow uses this list):

```bash
sudo apt-get install -y build-essential pkg-config libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libxcb-xkb-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev libvulkan-dev
```

Packaging scripts:

```bash
./scripts/bundle-macos.sh      # macOS .app bundle (ad-hoc signed) in target/release/bundle/
./scripts/package-linux.sh     # Linux portable AppDir and tarball
./scripts/package-windows.sh   # Windows build and package
```

Format, lint and test checks (CI runs these):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

[TESTING.md](TESTING.md) has more CLI checks and the screenshot harness.

---

## Requirements

| Platform | Minimum |
| :--- | :--- |
| macOS | macOS 13.0, Apple Silicon or Intel |
| Windows | Windows 10 version 1809 (build 17763) or later, x64 or ARM64 |
| Linux (`.deb`) | `libc6`, `libx11-6`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libvulkan1` |

Some sensors need a permission. Nexus then shows a card that names the permission and links to the right settings page. Examples are Full Disk Access and Location Services (for Wi-Fi names) on macOS.

---

## Keyboard shortcuts

On Windows and Linux, use Ctrl where this table says Cmd.

| Keys | Where | Action |
| :--- | :--- | :--- |
| Cmd+K | Anywhere | Open or close the command palette |
| F12 | Anywhere | Turn the full-screen screensaver on or off |
| Esc | Anywhere | Close the command palette or the screensaver |
| Cmd+Z | Page edit mode | Undo |
| Cmd+Shift+Z | Page edit mode | Redo |
| Up / Down | Processes | Move the selection |
| Cmd+A | Processes | Select all |
| Enter | Processes | Inspect the selected process |
| Delete (or Backspace on macOS) | Processes | Quit the selected process, after you confirm |
| Shift+Delete (or Shift+Backspace on macOS) | Processes | Force quit, after you confirm |
| Esc | Processes | Clear the selection |

---

## Known limits

- **Windows installers are not code-signed.** Expect a SmartScreen warning.
- **The Linux and Windows builds of 0.10.0 were not hand-tested on hardware.** The release workflow builds and packages them. Please report problems.
- **Some sensors need permissions** (see Requirements). Without them, Nexus marks the sensor as unavailable and shows no value.
- **Wi-Fi network names on macOS** stay hidden until you grant Location Services.

---

## Contribute

Bug reports and pull requests are welcome. Open an [issue](https://github.com/joshuadsutcliff/nexus-system-monitor/issues) with your platform, the Nexus version and the output of `nexus doctor`. Before you open a pull request, run the format, lint and test commands above. [CHANGELOG.md](CHANGELOG.md) lists the changes in each release.

---

## License and credits

Released under the [MIT License](LICENSE).

Nexus is built with [egui](https://github.com/emilk/egui), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [ratatui](https://github.com/ratatui/ratatui) and [minisign-verify](https://github.com/jedisct1/rust-minisign-verify). The KDE Breeze theme colors come from the published Breeze color scheme files (LGPL-2.0-or-later, KDE contributors).
