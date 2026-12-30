<a id="readme-top"></a>

<div align="center">
  <img src="Nexus System Monitor.png" width="112" alt="Nexus System Monitor icon">
  <h1>Nexus System Monitor</h1>
  <p><strong>A fast, native Rust system monitor and process manager for macOS, Windows, and Linux.</strong></p>

[![Latest release][release-shield]][release-url]
[![License][license-shield]][license-url]
[![Platforms][platforms-shield]][install-anchor]
[![Rust][rust-shield]][build-anchor]

  <p>
    <a href="#install"><strong>Download</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/wiki"><strong>Wiki</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://joshuasutcliff.com/projects/nexus-system-monitor"><strong>Project Page</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="CHANGELOG.md"><strong>Changelog</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/issues/new?template=bug_report.md"><strong>Report Bug</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://github.com/joshuadsutcliff/nexus-system-monitor/issues/new?template=feature_request.md"><strong>Request Feature</strong></a>
  </p>
</div>

<p align="center">
  <img src="docs/screenshots/dashboard-macos.png" alt="Nexus System Monitor Dashboard on macOS in the macOS 27 style showing the unified DashboardBlueprint, live hardware cards, health summary, and FloatingSidebar chrome">
  <br>
  <sub>Main Dashboard on macOS in the <strong>macOS 27</strong> style using the unified <code>DashboardBlueprint</code> and <code>FloatingSidebar</code> chrome.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/style-showcase.gif" alt="Animated showcase cycling through all 13 styles across 5 shell archetypes in Nexus System Monitor">
  <br>
  <sub>Animated tour of the 13-style slot-driven Style Kit across all 5 shell archetypes.</sub>
</p>

<details>
  <summary><strong>Table of Contents</strong></summary>
  <ol>
    <li><a href="#what-nexus-does">What Nexus Does</a></li>
    <li><a href="#why-use-nexus">Why Use Nexus</a></li>
    <li><a href="#13-style-studio-kit--5-shell-archetypes">13-Style Studio Kit &amp; 5 Shell Archetypes</a></li>
    <li><a href="#core-features-ready-out-of-the-box">Core Features</a></li>
    <li><a href="#redesigned-views--telemetry-depth">Redesigned Views &amp; Telemetry Depth</a></li>
    <li><a href="#themes-custom-pages--pop-outs">Themes, Custom Pages &amp; Pop-Outs</a></li>
    <li><a href="#opt-in-features-off-by-default">Opt-In Features</a></li>
    <li><a href="#engineering-accessibility--font-rigor">Engineering, Accessibility &amp; Font Rigor</a></li>
    <li><a href="#power-users-cli--technical-details">CLI, TUI &amp; Security</a></li>
    <li><a href="#install">Install &amp; Build from Source</a></li>
    <li><a href="#requirements--keyboard-shortcuts">Requirements &amp; Shortcuts</a></li>
    <li><a href="#credits">Credits</a></li>
  </ol>
</details>

---

## What Nexus Does

- **Monitors hardware live:** Tracks CPU, memory, GPU, disk, network, power, and drive SMART health in one native window.
- **Manages processes safely:** Searches, filters, throttles, pins, and closes apps with double `ProcessKey` safety verification and a 700 ms hold-to-confirm kill bar.
- **Maps networks and wireless spectrum:** Plots local hosts on concentric latency rings in **Network Radar** and inspects Wi-Fi RF channels.
- **Finds locked files:** Drop a locked file on the window to see which process holds it open and release it cleanly.
- **Maps disk space:** Visualizes large folders with an interactive squarified treemap and locates exact SHA-256 duplicates on demand.
- **Records and replays spikes:** Scrub stacked CPU, GPU, power, and thermal tracks in **Activity Recorder** or inspect SQLite Health Trends.
- **Adapts to your workflow:** Runs as a desktop app, 8-pane terminal dashboard (`nexus tui`), scriptable CLI, Prometheus exporter, or opt-in read-only local MCP server.

## Why Use Nexus

- **Native speed without web shells:** Pure Rust on `winit`, `wgpu`, and `egui` with `#![forbid(unsafe_code)]` across the entire UI, core, disk, automation, and CLI layers.
- **Matches your OS on first launch:** Automatically opens in **macOS 27** on macOS, **Windows 11** on Windows, or **KDE Plasma 6.8** on Linux while preserving saved preferences on upgrade.
- **No admin prompts or kernel drivers:** Core monitoring, process control, and standard NVMe/SATA SMART health run unprivileged with zero bundled `.sys` or `.kext` drivers.
- **Plain-English sensor accuracy:** Labels unsupported, warming-up, or permission-gated sensors clearly in **Data Accuracy** rather than displaying fake zeros.
- **Zero tracking, calm defaults:** Sends zero analytics or crash uploads, settles to 0 Hz when idle across all 13 styles, and keeps heavy effects and automation off until you enable them.

---

## 13-Style Studio Kit & 5 Shell Archetypes

Nexus separates visual chrome from color. Each of the 13 `UiStyle` definitions is declared by a const `StyleManifest` and `StyleSpec` that drive `SurfacePainter`, `WidgetKit`, and the unified `DashboardBlueprint` across **5 Shell Archetypes**:

| Shell Archetype | Navigation Pattern | Styles |
| :--- | :--- | :--- |
| **`FloatingSidebar`** | Rounded floating sidebar inset over the window canvas | `macOS 27`, `Nexus Modern`, `Sakura` |
| **`DockedSidebar`** | Flush edge-docked navigation sidebar | `Windows 11`, `KDE Plasma 6.8`, `Windows 7`, `Windows Vista`, `Minimalist` |
| **`TopConsoleNav`** | Top 4-hub console bar with secondary sub-tab strip | `SteamOS`, `JARVIS` |
| **`HardwareRack`** | Machined hardware rack selector bank | `Retro`, `SteamPunk` |
| **`AngledDeck`** | Angled cyber-deck rail with chamfered markers | `Anime` |

### 4 Tier-1 Anchor Styles

First-launch host-OS styles plus the flagship studio default. All four keep interior data cards crisp and opaque (`CardSurfacePolicy::OpaqueCards`) while supporting native optical glass on outer chrome, `GlassMaterialHint::Opaque` gating, and automatic OS Reduced Transparency clamping across macOS, Windows, and Linux.

| | |
| :---: | :---: |
| <img src="docs/screenshots/style-macos27.png" width="420" alt="Dashboard in the macOS 27 Tier-1 style"><br>**macOS 27** (`FloatingSidebar`, Liquid Glass chrome, host default on macOS) | <img src="docs/screenshots/style-windows11.png" width="420" alt="Dashboard in the Windows 11 Tier-1 style"><br>**Windows 11** (`DockedSidebar`, Mica + raised Fluent cards, host default on Windows) |
| <img src="docs/screenshots/style-kde-plasma.png" width="420" alt="Dashboard in the KDE Plasma 6.8 Tier-1 style"><br>**KDE Plasma 6.8** (`DockedSidebar`, Breeze Union lines, host default on Linux) | <img src="docs/screenshots/style-nexus-modern.png" width="420" alt="Dashboard in the Nexus Modern Tier-1 style"><br>**Nexus Modern** (`FloatingSidebar`, calm studio surfaces with opt-in NexusGlass) |

### 9 Tier-2 Classic & Custom Styles

Every Tier-2 style composes with all 23 color themes through the same slot-driven `WidgetKit` primitives, including `AnalogDial` (Vista and SteamPunk), `ArcRing` (JARVIS), `SegmentedVfd` (Retro and Anime), `GlossBar` (Windows 7), and `HairlineBar` (Minimalist).

| | | |
| :---: | :---: | :---: |
| <img src="docs/screenshots/style-windows7.png" width="280" alt="Windows 7 style"><br>**Windows 7**<br>`DockedSidebar` · `GlossBar` | <img src="docs/screenshots/style-windows-vista.png" width="280" alt="Windows Vista style"><br>**Windows Vista**<br>`DockedSidebar` · `AnalogDial` | <img src="docs/screenshots/style-minimalist.png" width="280" alt="Minimalist style"><br>**Minimalist**<br>`DockedSidebar` · `HairlineBar` |
| <img src="docs/screenshots/style-retro.png" width="280" alt="Retro style"><br>**Retro**<br>`HardwareRack` · `SegmentedVfd` | <img src="docs/screenshots/style-steamos.png" width="280" alt="SteamOS style"><br>**SteamOS**<br>`TopConsoleNav` · Console tiles | <img src="docs/screenshots/style-jarvis.png" width="280" alt="JARVIS style"><br>**JARVIS**<br>`TopConsoleNav` · `ArcRing` |
| <img src="docs/screenshots/style-anime.png" width="280" alt="Anime style"><br>**Anime**<br>`AngledDeck` · `SegmentedVfd` | <img src="docs/screenshots/style-sakura.png" width="280" alt="Sakura style"><br>**Sakura**<br>`FloatingSidebar` · Washi cards | <img src="docs/screenshots/style-steampunk.png" width="280" alt="SteamPunk style"><br>**SteamPunk**<br>`HardwareRack` · Brass `AnalogDial` |

<p align="center">
  <img src="docs/screenshots/settings-macos.png" alt="Settings Glass and Effects view showing the frosted Live Preview glass card, active NexusGlass Backdrop toggle, five optical sliders, and per-card reset controls">
  <br>
  <sub><strong>Settings &gt; Glass &amp; Effects</strong> with the frosted <strong>Live Preview</strong> glass card, active <strong>NexusGlass Backdrop</strong>, five optical sliders, and per-card reset controls.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/live-telemetry.gif" alt="Animated redacted live telemetry motion on Dashboard and Performance charts">
  <br>
  <sub>Live scrolling telemetry charts and smooth gauge motion.</sub>
</p>

---

## Core Features (Ready Out of the Box)

### Unified Dashboard & Live Hardware Telemetry

The unified `DashboardBlueprint` renders a consistent, style-aware hardware overview across all 13 styles: live CPU, memory, GPU, storage, and network telemetry paired with a plain-English health summary and top active consumers. Opt-in **Custom Pages** remain available in the sidebar whenever you want custom rows and `.nexuspage` layouts.

### Process Manager, Efficiency Mode & File Lock Finder

Inspect every running process in a sortable list, parent-child tree, or application group view from a single-row toolbar with live search, filters, and a slideover Process Inspector.

- **Double `ProcessKey` safety:** Before terminating, signaling, or changing priority on a process, Nexus verifies `(pid, creation_token_us, uid)` twice against the kernel so a recycled PID cannot be hit by mistake. Critical OS processes stay protected.
- **Efficiency Mode & CPU affinity:** Throttle background apps into low-power Efficiency Mode on all three platforms (`PRIO_DARWIN_BG` on macOS, `ProcessPowerThrottling` EcoQoS on Windows, `nice +19` on Linux), plus per-process CPU core affinity on Windows and Linux.
- **Single-row toolbar & 700 ms hold-to-confirm kill:** Keep primary actions compact and require a deliberate 700 ms hold for destructive terminations.
- **Drag-and-drop File Lock Finder:** Drop any locked file or folder onto the Nexus window, or open **File Locks...** from Processes or Disk Space, to inspect locking processes and recheck after closing them.

<p align="center">
  <img src="docs/screenshots/processes-macos.png" alt="Processes view with single-row toolbar, search, grouping modes, and sortable process table">
  <br>
  <sub><strong>Processes</strong> with a single-row toolbar, live search, List/Tree/Group modes, and sortable resource columns.</sub>
</p>

### Disk Space Analyzer

Disk Space scans on demand rather than at startup. Explore directories through a nested squarified treemap, a 7-category breakdown, a 2-pass SHA-256 duplicate finder, local snapshot diffs, and an optional WGSL 3D visualizer.

<p align="center">
  <img src="docs/screenshots/disk-space-macos.png" alt="Disk Space view displaying folder analysis, category breakdown, and storage volumes">
  <br>
  <sub><strong>Disk Space</strong> with category breakdown, nested treemap, duplicate detection, and volume metrics.</sub>
</p>

### System Info, Health Trends & Unprivileged SMART

Open **System Info** to inspect hardware specifications, memory composition, subsystem status cards, and unprivileged NVMe/SSD SMART temperatures. Click or drag on the Health Trends chart to inspect SQLite historical process rollups around past spikes.

<p align="center">
  <img src="docs/screenshots/system-info-macos.png" alt="System Info and Health view showing hardware specifications, subsystem status, and Health Trends">
  <br>
  <sub><strong>System Info</strong> with hardware details, subsystem diagnostics, and historical Health Trends.</sub>
</p>

---

## Redesigned Views & Telemetry Depth

Nexus provides 18 views across four sidebar groups (`Overview`, `Apps & processes`, `Storage & network`, `Hardware & pro tools`). Five views carry updated plain-English titles alongside permanent `--view` CLI aliases so existing scripts keep working:

| View Title | Primary `--view` Slug | Permanent CLI Aliases | Highlights |
| :--- | :--- | :--- | :--- |
| **Network Radar** | `network-radar` | `wireless`, `radar`, `wireless-radar` | Concentric dotted-canvas latency rings (`< 1 ms` to `50 ms`), host slideover, and Wi-Fi RF spectrum |
| **Sensors** | `sensors` | `apple-silicon`, `soc-thermals`, `soc-and-thermals` | Unified 2x2 cross-OS processor clusters, GPU telemetry, compute/media blocks, and thermal sensors |
| **Power** | `power` | `power-and-freq` | Clean 60/40 power rail breakdown, DVFS clocks, and performance profiles |
| **Activity Recorder** | `activity-recorder` | `flight-recorder` | Vertically stacked CPU, GPU, Power, and Temp timeline tracks under one shared scrubber plus `.nexustrace` replay |
| **Data Accuracy** | `data-accuracy` | `honesty`, `honesty-and-provenance` | Plain-English hardware/estimated/permission counts, guided OS permission cards, and sensor provenance matrix |

| | |
| :---: | :---: |
| <img src="docs/screenshots/network-radar-macos.png" width="420" alt="Network Radar view showing dotted-canvas concentric latency rings and LAN endpoints"><br>**Network Radar:** concentric dotted-canvas latency rings and Wi-Fi RF spectrum | <img src="docs/screenshots/sensors-macos.png" width="420" alt="Sensors view showing processor clusters, GPU telemetry, and die temperatures"><br>**Sensors:** unified cross-OS cluster residency, GPU telemetry, and die thermals |
| <img src="docs/screenshots/power-macos.png" width="420" alt="Power view with 60/40 rail breakdown and frequency controls"><br>**Power:** 60/40 power rails, frequency telemetry, and profile controls | <img src="docs/screenshots/activity-recorder-macos.png" width="420" alt="Activity Recorder view showing stacked CPU, GPU, Power, and Temp tracks"><br>**Activity Recorder:** stacked timeline tracks with shared scrubber and `.nexustrace` diffs |
| <img src="docs/screenshots/data-accuracy-macos.png" width="420" alt="Data Accuracy view auditing live hardware readings, estimated metrics, and OS permissions"><br>**Data Accuracy:** live sensor provenance audit and OS permission shortcuts | <img src="docs/screenshots/performance-macos.png" width="420" alt="Performance view displaying CPU curves, per-core charts, and memory pressure"><br>**Performance:** subsystem curves across CPU, per-core loads, memory, disk, network, and GPU |
| <img src="docs/screenshots/benchmarks-macos.png" width="420" alt="Benchmarks view with CPU, GPU, disk, and internet suites"><br>**Benchmarks:** CPU, offscreen GPU, uncached disk, and internet suites (`NexusScore`) | <img src="docs/screenshots/drivers-macos.png" width="420" alt="Drivers view listing kernel extensions and DriverKit modules"><br>**Drivers:** kernel extensions, DriverKit modules, and OS drivers |

<p align="center">
  <img src="docs/screenshots/services-macos.png" width="640" alt="Background Services view listing launchd daemons and runtime states">
  <br>
  <sub><strong>Services</strong> inspecting background daemons across <code>launchd</code>, <code>systemd</code>, and Windows SCM.</sub>
</p>

---

## Themes, Custom Pages & Pop-Outs

### 23 Curated Color Themes & Custom HSV Studio

Compose any of the 13 styles with 23 built-in color palettes, including `Nexus Default` (tracks OS Light/Dark), `Crystal Glass`, `Clean Light`, `Dracula`, `Nord`, `Solarized Dark`, `Solarized Light`, `KDE Breeze Dark`, `KDE Breeze Light`, and `KDE System Scheme` (reads `~/.config/kdeglobals`). Use the HSV color wheel in Settings to author, export, and import custom JSON palettes.

### Opt-In Custom Pages (`.nexuspage`)

Beyond the unified `DashboardBlueprint`, create extra sidebar pages from built-in templates (`Blank`, `Performance`, `Thermals`, `Disk`, `Network`) using 14 tile faces. Drag rows to reorder, undo or redo with `Cmd+Z` / `Cmd+Shift+Z`, and share `.nexuspage` exports.

<p align="center">
  <img src="docs/screenshots/pages-macos.png" width="640" alt="Custom Thermals page built with composable rows and sensor tiles">
  <br>
  <sub>An opt-in <strong>Thermals</strong> custom page under the sidebar Pages section.</sub>
</p>

### Transparent Pop-Out Mini-Monitors & GPU Visualizers

- **Pop-out mini-monitors (`.nexusskin`):** Detach a borderless HUD with 5 bundled skins (`Console`, `Traces`, `Winamp`, `Windows Media Player`, `Windows Task Manager`), configurable window level (`TopMost`, `Normal`, `Desktop`), opacity slider, and hover-to-100% visibility.
- **Built-in WGSL visualizers:** Switch between `Ocean Metaballs`, `48x26 Defrag Blocks`, and `Tempest Vector Tunnel` in Disk Space or full-screen with `F12`.

<p align="center">
  <img src="docs/screenshots/popout-winamp-macos.png" width="290" alt="Winamp-styled transparent pop-out mini-monitor with crisp SIL OFL Silkscreen readouts">
  <br>
  <sub>The Winamp pop-out mini-monitor detached from the main window.</sub>
</p>

---

## Opt-In Features (Off by Default)

Every feature below starts disabled on a fresh install. Nothing runs in the background or binds a port until you turn it on in **Settings**.

- **NexusGlass optical window backdrop:** Disabled by default for low idle GPU/RAM overhead, clamped automatically when OS Reduced Transparency is enabled (macOS, Windows, and Linux), and overridden to solid surfaces by `GlassMaterialHint::Opaque` styles. Includes five optical sliders (**Frost**, **Tint**, **Edge refraction**, **Color saturation**, **Surface wash**) plus **Freeze glass while not in front** for clean captures.
- **Automatic Process Rules & Background Automation:** Wildcard priority rules, auto-balancing, and idle Efficiency Mode throttling never modify processes until you enable **Execute automation actions automatically**. Quiet Hours mute alert notifications on a local schedule.
- **Windows Layer 2 Sensor Bridges:** Pull CPU die, RAM DIMM, VRM, voltage, and fan RPM sensors on Windows from **HWiNFO64** shared memory or **LibreHardwareMonitor** local HTTP without bundling kernel drivers.
- **Local AI Access (`nexus --mcp`):** Read-only local stdio Model Context Protocol server with 8 inspection tools, zero network listeners, and automatic redaction of hostnames, home paths, service binary paths, and socket endpoints.
- **Encrypted Companion Remote Server & Alert Webhooks:** Zero open network ports and zero outbound webhooks unless explicitly started or configured.

---

## Engineering, Accessibility & Font Rigor

- **Memory-safe UI & core crates:** `#![forbid(unsafe_code)]` is enforced across `nexus-ui`, `nexus-core`, `nexus-disk`, `nexus-automation`, and `nexus-cli`. Platform FFI stays quarantined inside `nexus-glass` and `nexus-collectors-{macos,windows,linux}`.
- **299-combo WCAG 2.2 AA contrast verification:** Automated tests verify all `13 x 23 = 299` style-by-theme combinations meet the `4.5:1` contrast floor (including muted text) and `3.0:1` focus-ring floor.
- **Ergonomics floors & AccessKit:** Minimum `14 px` body text, `12 px` captions, `24 px` compact row targets (`28 px` comfortable), `2.0 px` focus rings, reduced-motion gating, and native AccessKit trees (`NSAccessibility`, Windows UI Automation, Linux AT-SPI).
- **0 Hz idle guarantee:** All 13 styles settle to 0 Hz redraw when idle, with separate AC (60 fps) and battery (30 fps) active pacing.
- **100% SIL OFL 1.1 bundled fonts:** Ships `Inter`, `JetBrains Mono`, `Michroma`, and `Silkscreen` with full license files and native OS font fallbacks.
- **Architecture map:** See [`docs/architecture/nexus-ui-style-system.drawio`](docs/architecture/nexus-ui-style-system.drawio) for the complete `StyleManifest`, `ShellArchetype`, `SurfacePainter`, `WidgetKit`, `DashboardBlueprint`, `nexus-glass`, and AccessKit diagram.

---

## Power Users, CLI & Technical Details

### Terminal Dashboard (TUI) & CLI

The `nexus` binary ships inside the macOS `.app` bundle and in all CLI archives:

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
nexus trace record --seconds 5                # Record a .nexustrace capture
nexus export --format csv --last 24h          # Full-range SQLite export (supports d/h/m/s, up to 100k rows)
nexus prometheus --port 9182                  # Serve provenance-preserving /metrics endpoint
nexus prometheus --grafana                    # Print Grafana dashboard JSON
nexus prometheus --telegraf                   # Print Telegraf TOML config
nexus remote --port 51843                     # Run ChaCha20-Poly1305 encrypted Bonjour server
nexus doctor                                  # Audit sensors, WGSL shaders, and bundled skins
nexus --mcp                                   # Run read-only stdio MCP server
```

Override the SQLite telemetry history path at runtime with `NEXUS_TELEMETRY_DB_PATH`, or redirect preferences and custom pages with `NEXUS_PREFS_PATH`.

### Privacy & Security

- **Zero telemetry and zero crash reporting:** Outbound requests happen only when you run a network benchmark, configure an alert webhook, start the companion remote server, or check for updates.
- **Zero bundled kernel drivers:** Ships no `.sys` or `.kext` drivers, avoiding anti-cheat conflicts and driver-signing hazards.
- **Windows DLL-hijack mitigation:** Windows MSVC GUI and CLI binaries link with `/DEPENDENTLOADFLAG:0x800` so dependent system DLLs load only from `System32`.
- **Single-instance IPC isolation:** Windows IPC uses a per-user Named Pipe (`\\.\pipe\NexusSystemMonitor.<sid>`) protected by a current-user SID SDDL DACL and `PIPE_REJECT_REMOTE_CLIENTS`. macOS and Linux bind Unix domain sockets with `0600` permissions.
- **Minisign-verified updates:** In-app updates verify both the release feed and downloaded archive against an embedded minisign public key before replacing files (`nexus-update`).
- **Encrypted companion remote:** Uses X25519 key exchange, HKDF-SHA256, and ChaCha20-Poly1305 AEAD over `_nexus-remote._tcp` Bonjour/mDNS.
- **Privacy-safe documentation captures:** `--screenshot-redact` (`NEXUS_SCREENSHOT_REDACT=1`) scrubs hostnames, local IPs, usernames, home paths, Wi-Fi/LAN tables, and non-system process/app/service names without changing normal runtime behavior.
- **License:** Released under the [MIT License](LICENSE). See [SECURITY.md](SECURITY.md) for vulnerability reporting.

<details>
<summary><strong>Platform Capability Matrix (macOS, Windows, Linux)</strong></summary>

<br>

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| **CPU, Memory, Process Table & Disk I/O** | Unprivileged (Mach, `libproc`, `sysctl`) | Unprivileged (Win32 Toolhelp32, `GetSystemTimes`, `IOCTL_DISK_PERFORMANCE`) | Unprivileged (`/proc`, `/sys`, `statvfs`) |
| **CPU Topology & Package Power** | Unprivileged (`libIOReport` E/P clusters & Watts) | Unprivileged (P/E/LP-E topology + EMI RAPL via PDH) | Unprivileged (`/sys` hybrid topology + powercap RAPL, `EACCES` reported plainly) |
| **GPU Telemetry** | Unprivileged (`IOAccelerator` / `libIOReport`) | Unprivileged (NVML with D3 sleep guard + DXGI/PDH fallback) | Unprivileged (`/sys/class/drm`, `hwmon`, `nvidia-smi`) |
| **Disk SMART & SSD Temps** | Unprivileged (`ioreg` NVMe / block devices) | Unprivileged (`DeviceIoControl` for `stornvme`/`storahci`/`atapi`, proprietary RAID/VMD skipped) | Unprivileged (`/sys/block` + `hwmon` / NVMe sysfs) |
| **Board / VRM / Fan / DIMM Sensors** | Unprivileged (`AppleSMC` channels where exposed) | Opt-in Layer 2 bridge (HWiNFO64 SM2 or LibreHardwareMonitor HTTP) | Unprivileged (`/sys/class/hwmon` where kernel exposes sensors) |
| **File Lock Finder** | Unprivileged (`lsof -F pcn`) | Unprivileged (Restart Manager API with binary-split batching) | Unprivileged (`/proc/*/fd`, root-owned processes hidden without elevation) |
| **Efficiency Mode & Affinity** | `PRIO_DARWIN_BG` (affinity unsupported by XNU) | `ProcessPowerThrottling` EcoQoS + `SetProcessAffinityMask` | `nice +19` fallback + `sched_setaffinity` |
| **Wi-Fi SSID & Disk Root Scan** | Requires Location Services (SSID) and Full Disk Access (protected paths), guided permission cards shown | Unprivileged (`netsh wlan`), protected system dirs need elevation | Unprivileged (`nmcli` / `iw` / `/proc/net/wireless`) |
| **Window Backdrop (`NexusGlass`)** | `NSGlassEffectView` (macOS 26+) / Vibrancy + Reduced Transparency probe | DXGI Desktop Duplication or DWM Acrylic + Reduced Transparency probe | Compositor translucency / solid fallback + KDE/GNOME Reduced Transparency probe |
| **Live Automation & `nexus --mcp`** | Opt-in (`false` by default) | Opt-in (`false` by default) | Opt-in (`false` by default) |

</details>

<details>
<summary><strong>Rust Architecture & Telemetry Internals</strong></summary>

<br>

- **Workspace layout:** 10-crate Rust 2024 workspace (`nexus-core`, `nexus-collectors-macos`, `nexus-collectors-linux`, `nexus-collectors-windows`, `nexus-disk`, `nexus-automation`, `nexus-glass`, `nexus-ui`, `nexus-cli`, `nexus-update`) built on `egui`, `wgpu`, `winit`, and `ratatui`. `nexus-ui` splits cleanly into `shell/`, `widgets/`, and `views/`.
- **Typed provenance envelope:** Every reading travels inside `Metric<T>` carrying an 8-state `ValueState`, a 4-tier `MetricQuality`, and an interned `SourceId`. Cross-sensor coherence checks prevent contradictory display states.
- **PID-reuse safety:** Every process action carries a `ProcessKey(pid, creation_token_us, uid)` verified twice against the kernel around every signal, priority, affinity, or termination call. Critical OS processes and PIDs are blocked by `check_critical_process_for_os`.
- **Two-layer Windows telemetry:** Layer 1 (default, user-mode) reads `GetLogicalProcessorInformationEx` + `CPUID.1A.0` for hybrid P/E/LP-E topology, EMI RAPL package power via PDH, NVML or DXGI/PDH GPU load and VRAM with SetupAPI D3 power-state checks so sleeping dGPUs stay asleep, `GetIfTable2`, `IOCTL_DISK_PERFORMANCE`, `GetExtendedTcpTable` / `GetExtendedUdpTable`, Windows SCM services, and allowlisted `DeviceIoControl` SMART telemetry. Layer 2 (opt-in) connects to `Global\HWiNFO_SENS_SM2` or `http://127.0.0.1:8085/data.json`.
- **Read-only MCP server:** `nexus --mcp` (or `nexus mcp`) runs a local stdio JSON-RPC 2.0 server supporting MCP protocol versions `2024-11-05` through `2025-11-25` with 8 read-only tools (`get_overview`, `list_processes`, `get_process`, `query_history`, `get_history_processes`, `list_services`, `list_startup_items`, `list_disks`) and automatic redaction of hostnames, binary paths, accounts, socket endpoints, and local home directories.
- **NexusGlass & pop-out rendering:** The pop-out HUD shares the primary `wgpu` device, and all three built-in WGSL shaders are `naga`-validated at test time.

</details>

---

## Install

Download builds from the [latest release](https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest) (replace `<version>` with the release tag):

| Platform | Installer / Package | Portable | CLI Only |
| :--- | :--- | :--- | :--- |
| macOS (ARM64) | `Nexus-Mac-Apple-Silicon-<version>.dmg` | `Nexus-Mac-Apple-Silicon-Portable-<version>.tar.gz` | `Nexus-Mac-Apple-Silicon-CLI-<version>.tar.gz` |
| macOS (Intel) | `Nexus-Mac-Intel-<version>.dmg` | `Nexus-Mac-Intel-Portable-<version>.tar.gz` | `Nexus-Mac-Intel-CLI-<version>.tar.gz` |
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

See [TESTING.md](TESTING.md) for CLI checks and screenshot harnesses, the [Wiki](https://github.com/joshuadsutcliff/nexus-system-monitor/wiki) for full user documentation, and [CONTRIBUTING.md](CONTRIBUTING.md) for contributor guidelines.

---

## Requirements & Keyboard Shortcuts

| Platform | Minimum |
| :--- | :--- |
| macOS | macOS 13.0, ARM64 or Intel |
| Windows | Windows 10 version 1809 (build 17763) or later, x64 or ARM64 |
| Linux (`.deb`) | `libc6`, `libx11-6`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libwayland-client0`, `libvulkan1` |

On Windows and Linux, use `Ctrl` where the shortcut lists `Cmd`.

| Keys | Scope | Action |
| :--- | :--- | :--- |
| `Cmd+K` | Anywhere | Open or close the command palette |
| `Cmd+,` | Anywhere | Open Settings |
| `F12` | Anywhere | Toggle the full-screen WGSL screensaver |
| `Esc` | Anywhere | Close command palette, modal, slideover, or screensaver |
| `Cmd+Z` / `Cmd+Shift+Z` | Page edit mode | Undo / Redo |
| `Up` / `Down` | Processes | Move selection |
| `Cmd+A` | Processes | Select all |
| `Enter` | Processes | Inspect selected process |
| `Delete` / `Backspace` | Processes | Quit selected process (with confirmation) |
| `Shift+Delete` / `Shift+Backspace` | Processes | Force quit selected process (with confirmation) |

---

## Credits

Built with [egui](https://github.com/emilk/egui), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [ratatui](https://github.com/ratatui/ratatui), and [minisign-verify](https://github.com/jedisct1/rust-minisign-verify). Bundled fonts (`Inter`, `JetBrains Mono`, `Michroma`, `Silkscreen`) are licensed under SIL OFL 1.1. KDE Breeze theme colors are adapted from the KDE Breeze color scheme files (LGPL-2.0-or-later, KDE contributors).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- MARKDOWN LINKS & IMAGES -->
[release-shield]: https://img.shields.io/github/v/release/joshuadsutcliff/nexus-system-monitor?label=latest%20release
[release-url]: https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest
[license-shield]: https://img.shields.io/badge/license-MIT-green
[license-url]: LICENSE
[platforms-shield]: https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-0A84FF
[install-anchor]: #install
[rust-shield]: https://img.shields.io/badge/rust-1.100.0-orange
[build-anchor]: #build-from-source
