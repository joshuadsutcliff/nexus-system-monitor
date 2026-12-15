# Nexus System Monitor

<p align="center">
  <img src="Nexus System Monitor.png" width="128" alt="Nexus System Monitor icon">
</p>

<p align="center">
  <strong>A native system monitor, process controller, and telemetry studio for macOS, Windows, and Linux, written in Rust.</strong>
</p>

<p align="center">
  <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest"><img src="https://img.shields.io/github/v/release/joshuadsutcliff/nexus-system-monitor?label=latest%20release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-0A84FF" alt="Platforms: macOS, Windows, Linux">
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/rust-1.100.0-orange" alt="Rust 1.100.0"></a>
</p>

<p align="center">
  <img src="docs/screenshots/dashboard-macos.png" alt="Nexus System Monitor Dashboard on macOS showing three VFD meters, a health summary, and Processor, Memory, Graphics and Silicon Power, and Storage and Network cards">
</p>

<p align="center">
  <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest"><strong>Download the latest release</strong></a>
</p>

---

## Overview

Nexus System Monitor is a 10-crate Rust 2024 workspace built on `egui`, `wgpu`, `winit`, and `ratatui`. Core, disk, automation, UI, and CLI crates enforce `#![forbid(unsafe_code)]`, while OS-specific collector crates call native platform APIs directly.

Every metric travels inside a typed `Metric<T>` envelope carrying an 8-state `ValueState`, a 4-tier `MetricQuality`, and an interned `SourceId`. When a sensor needs an OS permission, requires a second tick to compute a delta, or sits on unsupported hardware, Nexus reports that state directly instead of fabricating a zero.

*(Screenshots below were captured on v0.10.0 and v0.11.0 builds; the current codebase adds NexusGlass optical refraction, File Lock Finder, Health Trends time-travel, Efficiency Mode, Layer 2 Windows bridges, and the read-only `nexus --mcp` server.)*

---

## For Everyday Users

### Standard Defaults, Welcome Tour, NexusGlass, and 23 Themes

- **Standard visuals by default:** Fresh installs start in Standard visuals (NexusGlass off, low idle GPU/RAM overhead) while existing users upgrading from prior preferences keep their chosen NexusGlass state. OS reduced-transparency accessibility settings automatically clamp glass effects.
- **First-launch welcome tour:** New installs show a dismissible 4-step tour covering honest telemetry, a live **Try NexusGlass** preview toggle, everyday tools, and opt-in power features (replayable anytime from Settings or `Cmd+K`). Upgraded profiles skip it automatically.
- **Non-invasive defaults:** Live background process automation, optional Windows hardware bridges, and local AI MCP access stay disabled by default until you turn them on in Settings. Quiet Hours suppresses alert notifications during a configurable local schedule.
- **NexusGlass optical backdrop:** Opt-in translucent window refraction backed by `NSGlassEffectView` / vibrancy on macOS, DXGI desktop capture or DWM Acrylic on Windows, and compositor support on Linux. Five sliders tune **Frost**, **Tint**, **Edge refraction**, **Color saturation**, and **Surface wash** in real time.
- **Freeze glass while not in front:** Holds the last captured backdrop frame when Nexus moves behind other windows and clears `WDA_EXCLUDEFROMCAPTURE` on Windows so screenshots and screen recordings capture the glass window cleanly.
- **23 built-in themes and custom color wheel:** Includes `Nexus Default` (follows Light/Dark mode), `Crystal Glass`, `Clean Light`, `Dracula`, `Nord`, `Solarized Dark`, `Solarized Light`, `KDE Breeze Dark`, `KDE Breeze Light`, and `KDE System Scheme` (reads `~/.config/kdeglobals`), plus saved custom presets from the HSV color wheel.

<p align="center">
  <img src="docs/screenshots/theme-presets-macos.png" alt="Six theme presets in a 3 by 2 grid: Nexus Default, Clean Light, Cherry Blossom, Neon, Outer Space, Solarized Light">
</p>

<p align="center">
  <img src="docs/screenshots/theme-switch.gif" alt="Theme picker switching between Clean Light, Neon, and Cherry Blossom">
</p>

### Zero-Admin Telemetry and Disk SMART Health

- **Unprivileged hardware monitoring:** CPU load, per-core activity, memory pressure, GPU telemetry, network throughput, and storage I/O work under a standard user account with no installer bloat or admin prompt required for core monitoring.
- **Unprivileged Disk SMART & SSD temperatures:** Reads physical disk health and NVMe/SSD temperatures via `ioreg` (`IONVMeController` / `IOBlockStorageDevice`) on macOS, `/sys/block` + `hwmon` on Linux, and `DeviceIoControl` on Windows for allowlisted `stornvme`, `storahci`, and `atapi` controllers (proprietary RAID/VMD drivers are skipped rather than probed unsafely).

<p align="center">
  <img src="docs/screenshots/system-info-macos.png" alt="System Info and Health view on macOS showing hardware specifications, subsystem VFD cards, and health trend chart">
</p>

### Drag-and-Drop File Lock Finder

- **Find what is locking a file or folder:** Drop any file or folder onto the Nexus window, or click **File Locks...** from Processes or Disk Space to pick a path.
- **Native OS backends:** Queries Windows Restart Manager (with binary-split batching to isolate protected entries), `lsof -F pcn` on macOS, and `/proc/*/fd` target resolution on Linux.
- **Inline verified End Process:** Terminate locking processes straight from the File Lock Finder modal using double-checked `ProcessKey` identity verification, then click **Recheck** to confirm release.

### Health Trends Historical Time-Travel

- **Click or drag to inspect past spikes:** In **System Info & Health**, click any point on the Health Trends chart to pin the nearest recorded bucket (within ±120 seconds) or drag across a time window to aggregate historical process rollups from local SQLite `telemetry.db`.
- **Inspect top consumers after the fact:** Review which processes drove CPU, peak CPU, memory, GPU, disk, or network load during past incidents, then return to live monitoring with one click.

### Disk Space Analyzer, Shaders, and Popout Mini-Monitor

- **Interactive Disk Space tools:** Squarified treemap, 7-category storage breakdown, 2-pass SHA-256 duplicate finder, SQLite snapshot diffs, and three `naga`-validated WGSL shaders (`Ocean Metaballs`, `48x26 Defrag Blocks`, `Tempest Vector Tunnel`).
- **Composable dashboard pages:** Arrange rows, columns, and tiles across 14 tile faces (including live scrolling charts and 16-segment VFD meters), edit with Cmd/Ctrl+Z undo/redo, and import/export `.nexuspage` files.
- **Transparent `.nexusskin` Popout HUD:** Detach a borderless mini-monitor sharing the primary `wgpu` device with 5 bundled skins (`Console`, `Traces`, `Winamp`, `Windows Media Player`, `Windows Task Manager`), configurable window level (`TopMost`, `Normal`, `Desktop`), adjustable opacity, and opaque-on-hover mode.

<p align="center">
  <img src="docs/screenshots/disk-space-macos.png" alt="Disk Space view on macOS with guided Full Disk Access card and 3D WGSL Ocean Metaballs visualizer">
</p>

<p align="center">
  <img src="docs/screenshots/popout-winamp-macos.png" width="290" alt="Winamp .nexusskin pop-out mini-monitor showing CPU, GPU, Memory, and Thermal VFD readouts">
</p>

<p align="center">
  <img src="docs/screenshots/pages-macos.png" alt="Composable Thermals page in the Pages sidebar">
</p>

---

## For Power Users & Developers

### Verified Process Control, Efficiency Mode (EcoQoS), and Opt-In Automation

- **PID-reuse safety:** Every process carries a `ProcessKey(pid, creation_token_us, uid)` verified twice against the kernel around every signal, priority, affinity, or termination action so recycled PIDs cannot be hit by mistake. Critical OS processes and PIDs are blocked by `check_critical_process_for_os`.
- **Efficiency Mode (EcoQoS):** Throttle background processes from the Processes toolbar, context menu, or automation rules using native OS calls: `SetProcessInformation(ProcessPowerThrottling)` paired with `IDLE_PRIORITY_CLASS` on Windows, `setpriority(PRIO_DARWIN_BG)` on macOS, and `nice +19` on Linux.
- **CPU affinity & live rules:** Set per-process CPU core affinity on Windows (`SetProcessAffinityMask`) and Linux (`sched_setaffinity`). When **Execute automation actions automatically** is enabled in Settings, `RulesEngine`, `AutoBalanceService`, and `IdleThrottleService` apply wildcard priority and EcoQoS actions with bounded per-process deduplication.

<p align="center">
  <img src="docs/screenshots/processes-macos.png" alt="Processes view on macOS with search, List and Tree views, Show filter, Details pane, and column controls">
</p>

### Two-Layer Windows Telemetry (Zero Bundled Kernel Drivers)

- **Layer 1 (Default, User-Mode Only):** Collects CPU usage, hybrid P/E/LP-E core topology (`GetLogicalProcessorInformationEx` + `CPUID.1A.0`), Windows EMI RAPL package power via PDH, GPU load and VRAM via NVML or DXGI/PDH, SetupAPI D3 power-state checks (so sleeping Optimus/MUXless dGPUs stay asleep), physical NIC throughput (`GetIfTable2`), disk I/O (`IOCTL_DISK_PERFORMANCE`), TCP/UDP sockets (`GetExtendedTcpTable` / `GetExtendedUdpTable`), Windows SCM services, and unprivileged SMART telemetry.
- **Layer 2 (Opt-In Hardware Sensor Bridges):** Enable **HWiNFO Shared Memory** (`Global\HWiNFO_SENS_SM2`) or **LibreHardwareMonitor** local HTTP JSON (`http://127.0.0.1:8085/data.json`) in **Settings > Remote & Updates** to pull CPU die, RAM DIMM, VRM, voltage, and fan RPM sensors into Nexus without shipping any kernel driver inside Nexus.

### Built-In Read-Only `nexus --mcp` Server

Run `nexus --mcp` (or `nexus mcp`) to start a local Model Context Protocol stdio JSON-RPC 2.0 server supporting MCP protocol versions `2024-11-05` through `2025-11-25` with zero network listeners.

- **8 read-only tools:** `get_overview`, `list_processes`, `get_process`, `query_history`, `get_history_processes`, `list_services`, `list_startup_items`, and `list_disks`.
- **Strict privacy redaction:** DTOs strip hostnames, service binary paths and user accounts, startup commands and arguments, and network socket endpoints, and redact local home paths (`/Users/<name>`, `/home/<name>`, `<drive>:\Users\<name>`) to `<user>`.
- **One-click client setup:** Enable **Local AI Access (MCP)** in **Settings > Remote & Updates > AI Access** to inspect the resolved binary path and copy the ready-to-paste JSON server config.

### Observability, TUI, and CLI

The `nexus` binary ships inside the macOS `.app` bundle and in all NexusCLI archives:

```bash
nexus tui                                     # 8-pane ratatui terminal dashboard
nexus status                                  # Live snapshot with ValueState, quality tier, and SourceId
nexus processes --sort cpu -n 20              # Top processes
nexus processes --terminate <PID> --dry-run   # Preview a ProcessKey-verified action
nexus services --running                      # OS services (launchd / systemd / Windows SCM)
nexus startup                                 # Login items and autostart entries
nexus connections --protocol tcp4             # Active sockets with owning PID
nexus wireless                                # Wi-Fi scan and LAN subnet radar
nexus disk scan . --max-depth 4 --treemap     # Disk usage breakdown and squarified treemap
nexus disk duplicates .                       # 2-pass SHA-256 duplicate finder
nexus health                                  # Composite health score and bottleneck report
nexus alerts status                           # Evaluate alert thresholds
nexus rules status                            # Evaluate automation rules
nexus benchmark --suite all --duration-secs 5 # 4-suite hardware benchmark (NexusScore)
nexus trace record --seconds 5                # Record a .nexustrace flight recorder capture
nexus export --format csv --last 24h          # Full-range SQLite export (supports d/h/m/s, up to 100k rows)
nexus prometheus --port 9182                  # Serve Honesty-preserving /metrics endpoint
nexus prometheus --grafana                    # Print Grafana dashboard JSON
nexus prometheus --telegraf                   # Print Telegraf TOML config
nexus remote --port 51843                     # Run ChaCha20-Poly1305 encrypted Bonjour server
nexus doctor                                  # Audit sensors, WGSL shaders, and bundled skins
nexus --mcp                                   # Run read-only stdio MCP server
```

Override the SQLite telemetry history path at runtime with `NEXUS_TELEMETRY_DB_PATH`.

---

## Views & Media Gallery

Nexus provides 18 views across the desktop sidebar: Summary (Dashboard), Composable Pages, Processes, Performance, Apple Silicon / SoC & Thermals, Power & Freq, Disk Space, Connections, Wireless & LAN Radar, Services, Startup Apps, Drivers, Installed Apps, Users, System Info & Health, Benchmarks, Flight Recorder, Honesty & Provenance, and Settings.

| | |
| :---: | :---: |
| <img src="docs/screenshots/performance-macos.png" width="400" alt="Performance view on macOS"><br>**Performance:** total, user, and kernel CPU curves and per-core sparklines | <img src="docs/screenshots/apple-silicon-macos.png" width="400" alt="Apple Silicon view on macOS"><br>**Apple Silicon / SoC & Thermals:** cluster residency, GPU, and die sensors |
| <img src="docs/screenshots/benchmarks-macos.png" width="400" alt="Benchmarks view on macOS"><br>**Benchmarks:** CPU, offscreen wgpu GPU, uncached disk, and internet suites | <img src="docs/screenshots/honesty-macos.png" width="400" alt="Honesty and Provenance view on macOS"><br>**Honesty & Provenance:** live `ValueState`, quality tier, and `SourceId` audit |
| <img src="docs/screenshots/drivers-macos.png" width="400" alt="Drivers view on macOS"><br>**Drivers:** kernel extensions, DriverKit, and loaded system drivers | <img src="docs/screenshots/settings-macos.png" width="400" alt="Settings view on macOS"><br>**Settings:** NexusGlass, 23 themes, automation, Layer 2 bridges, AI Access, and updates |

<p align="center">
  <img src="docs/screenshots/live-graphs.gif" alt="Real-time scrolling Processor card graph during a CPU spike">
</p>

<p align="center">
  <img src="docs/screenshots/vfd-meters.gif" alt="16-segment VFD meters updating for CPU Load, Memory Used, and GPU Active">
</p>

<p align="center">
  <img src="docs/screenshots/page-edit.gif" alt="Composable page edit mode adding and discarding a row">
</p>

---

## Honest Platform Capability Matrix

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| **CPU, Memory, Process Table & Disk I/O** | Unprivileged (Mach, `libproc`, `sysctl`) | Unprivileged (Win32 Toolhelp32, `GetSystemTimes`, `IOCTL_DISK_PERFORMANCE`) | Unprivileged (`/proc`, `/sys`, `statvfs`) |
| **CPU Topology & Package Power** | Unprivileged (`libIOReport` E/P clusters & Watts) | Unprivileged (P/E/LP-E topology + EMI RAPL via PDH) | Unprivileged (`/sys` hybrid topology + powercap RAPL; `EACCES` reported honestly if restricted) |
| **GPU Telemetry** | Unprivileged (`IOAccelerator` / `libIOReport`) | Unprivileged (NVML with D3 sleep guard + DXGI/PDH fallback) | Unprivileged (`/sys/class/drm`, `hwmon`, `nvidia-smi`) |
| **Disk SMART & SSD Temps** | Unprivileged (`ioreg` NVMe / block devices) | Unprivileged (`DeviceIoControl` for `stornvme`/`storahci`/`atapi`; proprietary RAID/VMD skipped) | Unprivileged (`/sys/block` + `hwmon` / NVMe sysfs) |
| **Board / VRM / Fan / DIMM Sensors** | Unprivileged (`AppleSMC` channels where exposed) | Opt-in Layer 2 bridge (HWiNFO64 SM2 or LibreHardwareMonitor HTTP) | Unprivileged (`/sys/class/hwmon` where kernel exposes sensors) |
| **File Lock Finder** | Unprivileged (`lsof -F pcn`) | Unprivileged (Restart Manager API) | Unprivileged (`/proc/*/fd`; root-owned processes hidden without elevation) |
| **Efficiency Mode & Affinity** | `PRIO_DARWIN_BG` (affinity unsupported by XNU) | `ProcessPowerThrottling` EcoQoS + `SetProcessAffinityMask` | `nice +19` fallback + `sched_setaffinity` |
| **Wi-Fi SSID & Disk Root Scan** | Requires Location Services (SSID) and Full Disk Access (protected paths); guided unlock cards shown | Unprivileged (`netsh wlan`); protected system dirs need elevation | Unprivileged (`nmcli` / `iw` / `/proc/net/wireless`) |
| **Window Backdrop (`NexusGlass`)** | `NSGlassEffectView` (macOS 26+) / Vibrancy | DXGI Desktop Duplication capture or DWM Acrylic | Compositor translucency / solid fallback |
| **Live Automation & `nexus --mcp`** | Opt-in (`false` by default) | Opt-in (`false` by default) | Opt-in (`false` by default) |

---

## Privacy & Security

- **Zero telemetry and zero crash reporting:** Nexus makes no background analytics, telemetry, or crash-upload connections. Outbound requests occur only when you run a network benchmark, configure an alert webhook, start the companion remote server, or check for updates.
- **Zero bundled kernel drivers:** Nexus ships no `.sys` or `.kext` drivers, avoiding kernel-level anti-cheat conflicts and driver signing risks.
- **Windows DLL-hijack mitigation:** Windows MSVC GUI and CLI binaries link with `/DEPENDENTLOADFLAG:0x800` so dependent system DLLs resolve exclusively from `System32`.
- **Single-instance IPC isolation:** Windows IPC uses a per-user Named Pipe (`\\.\pipe\NexusSystemMonitor.<sid>`) protected by a current-user SID SDDL DACL and `PIPE_REJECT_REMOTE_CLIENTS` instead of localhost TCP. Unix domain sockets on macOS and Linux bind with `0600` permissions.
- **Minisign-verified updates:** In-app updates verify both the release feed and the downloaded archive against an embedded minisign public key before replacing files (`nexus-update`).
- **Encrypted companion remote:** The optional companion server uses X25519 key exchange, HKDF-SHA256, and ChaCha20-Poly1305 AEAD over `_nexus-remote._tcp` Bonjour/mDNS.
- **License:** Released under the [MIT License](LICENSE). See [SECURITY.md](SECURITY.md) for vulnerability reporting.

---

## Install

Download builds from the [latest release](https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest) (replace `<version>` with the release tag):

| Platform | Installer / Package | Portable | CLI Only |
| :--- | :--- | :--- | :--- |
| macOS, Apple Silicon | `Nexus-Mac-Apple-Silicon-<version>.dmg` | `Nexus-Mac-Apple-Silicon-Portable-<version>.tar.gz` | `Nexus-Mac-Apple-Silicon-CLI-<version>.tar.gz` |
| macOS, Intel | `Nexus-Mac-Intel-<version>.dmg` | `Nexus-Mac-Intel-Portable-<version>.tar.gz` | `Nexus-Mac-Intel-CLI-<version>.tar.gz` |
| Windows x64 | `Nexus-Windows-Installer-<version>.exe` | `Nexus-Windows-Portable-<version>.zip` | `Nexus-Windows-CLI-<version>.zip` |
| Windows ARM64 | `Nexus-Windows-ARM-Installer-<version>.exe` | `Nexus-Windows-ARM-Portable-<version>.zip` | `Nexus-Windows-ARM-CLI-<version>.zip` |
| Linux x64 | `Nexus-Linux-<version>.AppImage`, `Nexus-Linux-<version>.deb` | `Nexus-Linux-Portable-<version>.tar.gz` | `Nexus-Linux-CLI-<version>.tar.gz` |
| Linux ARM64 | | `Nexus-Linux-ARM-Portable-<version>.tar.gz` | `Nexus-Linux-ARM-CLI-<version>.tar.gz` |

- **macOS:** Signed with Developer ID and notarized by Apple. Open the DMG and drag the app to Applications. The `nexus` CLI lives at `/Applications/Nexus System Monitor.app/Contents/MacOS/nexus`.
- **Windows:** Release builds include Authenticode signing (when configured in CI) and `.minisig` signatures.
- **Linux:** Run `chmod +x Nexus-Linux-<version>.AppImage && ./Nexus-Linux-<version>.AppImage`, or `sudo apt install ./Nexus-Linux-<version>.deb` on Debian/Ubuntu.

### Build from Source

`rust-toolchain.toml` pins Rust `1.100.0`.

```bash
git clone https://github.com/joshuadsutcliff/nexus-system-monitor.git
cd nexus-system-monitor
cargo build --release -p nexus-ui --bin nexus-monitor -p nexus-cli --bin nexus
./target/release/nexus-monitor
```

Debian/Ubuntu build dependencies:

```bash
sudo apt-get install -y build-essential pkg-config libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libxcb-xkb-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev libvulkan-dev
```

Format, lint, and test checks:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

See [TESTING.md](TESTING.md) for CLI checks and screenshot harnesses, and [CONTRIBUTING.md](CONTRIBUTING.md) for contributor guidelines.

---

## Requirements & Keyboard Shortcuts

| Platform | Minimum |
| :--- | :--- |
| macOS | macOS 13.0, Apple Silicon or Intel |
| Windows | Windows 10 version 1809 (build 17763) or later, x64 or ARM64 |
| Linux (`.deb`) | `libc6`, `libx11-6`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libvulkan1` |

On Windows and Linux, use `Ctrl` where the shortcut lists `Cmd`.

| Keys | Scope | Action |
| :--- | :--- | :--- |
| `Cmd+K` | Anywhere | Open or close the command palette |
| `F12` | Anywhere | Toggle the full-screen WGSL screensaver |
| `Esc` | Anywhere | Close command palette, modal, or screensaver |
| `Cmd+Z` / `Cmd+Shift+Z` | Page edit mode | Undo / Redo |
| `Up` / `Down` | Processes | Move selection |
| `Cmd+A` | Processes | Select all |
| `Enter` | Processes | Inspect selected process |
| `Delete` / `Backspace` | Processes | Quit selected process (with confirmation) |
| `Shift+Delete` / `Shift+Backspace` | Processes | Force quit selected process (with confirmation) |

---

## Credits

Built with [egui](https://github.com/emilk/egui), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [ratatui](https://github.com/ratatui/ratatui), and [minisign-verify](https://github.com/jedisct1/rust-minisign-verify). KDE Breeze theme colors are adapted from the KDE Breeze color scheme files (LGPL-2.0-or-later, KDE contributors).
