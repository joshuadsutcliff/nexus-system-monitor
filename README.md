<a id="readme-top"></a>

<div align="center">
  <img src="Nexus System Monitor.png" width="112" alt="Nexus System Monitor icon">
  <h1>Nexus System Monitor</h1>
  <p><strong>A native Rust system monitor, process controller, disk analyzer, and terminal dashboard for macOS, Windows, and Linux.</strong></p>

[![Latest release][release-shield]][release-url]
[![License][license-shield]][license-url]
[![Platforms][platforms-shield]][install-anchor]
[![Rust][rust-shield]][build-anchor]

  <p>
    <a href="#install"><strong>Download</strong></a>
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
  <img src="docs/screenshots/dashboard-macos.png" alt="Nexus System Monitor main dashboard on macOS in the Modern Glass style with the Instrument Console layout, showing VFD meters, a health summary, and live hardware cards">
  <br>
  <sub>Main dashboard on macOS in the Modern Glass style with the Instrument Console layout.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/style-showcase.gif" alt="Animated tour of the UiStyle presets, Bento Studio layout, and Liquid Settings">
  <br>
  <sub>Animated tour of the UiStyle presets, Bento Studio, and Liquid Settings.</sub>
</p>

<details>
  <summary><strong>Table of Contents</strong></summary>
  <ol>
    <li><a href="#what-nexus-does">What Nexus Does</a></li>
    <li><a href="#why-use-nexus">Why Use Nexus</a></li>
    <li><a href="#core-features-ready-out-of-the-box">Core Features</a></li>
    <li><a href="#v0140-visual-styles--layouts">Visual Styles &amp; Layouts</a></li>
    <li><a href="#themes-visuals--customization">Themes, Visuals &amp; Customization</a></li>
    <li><a href="#opt-in-features-off-by-default">Opt-In Features</a></li>
    <li><a href="#more-views">More Views</a></li>
    <li><a href="#power-users-cli--technical-details">CLI, TUI &amp; Security</a></li>
    <li><a href="#install">Install &amp; Build from Source</a></li>
    <li><a href="#requirements--keyboard-shortcuts">Requirements &amp; Shortcuts</a></li>
    <li><a href="#credits">Credits</a></li>
  </ol>
</details>

---

## What Nexus Does

1. **Live hardware monitoring:** Track CPU, per-core load, memory pressure, GPU/VRAM, network throughput, disk I/O, and unprivileged NVMe/SSD SMART health in one native window.
2. **Safe process control:** Search, sort, inspect, throttle (Efficiency Mode), pin CPU affinity, and find which process locks a file, with double PID-reuse checks and 700 ms hold-to-confirm kills.
3. **On-demand disk analysis:** Map folders with a squarified treemap, find exact SHA-256 duplicates, and diff saved snapshots without slowing down app startup.
4. **Time-travel health history:** Click or drag across local SQLite history to see which processes drove past CPU, memory, GPU, disk, or network spikes.
5. **Customizable workspace & popouts:** Combine 11 UI styles, 23 color themes, 2 layouts (Instrument Console and Bento Studio), composable pages, and transparent `.nexusskin` mini-monitors.
6. **Terminal & automation ready:** Run the 8-pane `nexus tui`, script via CLI, export CSV or Prometheus metrics, or turn on the read-only local `nexus --mcp` server.

## Why Use Nexus

- **Clearer than built-in monitors, lighter than Electron tools:** Activity Monitor and Task Manager hide useful hardware details behind sparse menus, while third-party tools often ship heavy shells or background tracking. Nexus stays fast and native.
- **Works under a standard account:** Core CPU, memory, GPU, network, storage, process, and standard disk SMART views run without admin prompts.
- **No bundled kernel drivers:** Ships zero `.sys` or `.kext` drivers, avoiding anti-cheat conflicts and driver signing issues.
- **Honest sensor readouts:** When a sensor is unsupported, needs an OS permission, or needs a second sample, Nexus labels that state plainly instead of faking zero.
- **Zero tracking, calm defaults:** Sends no analytics, telemetry, or crash reports. Heavy glass effects, process automation, Windows sensor bridges, remote access, and local AI access stay off until you enable them.

---

## Core Features (Ready Out of the Box)

### Live Hardware Monitoring & Health Summary

Watch CPU load, per-core activity, memory pressure, GPU usage and VRAM, network throughput, and storage I/O from one dashboard. A live health summary calls out current bottlenecks at a glance, while smooth scrolling graphs and 16-segment VFD meters update in real time.

### Process Manager, Efficiency Mode & File Lock Finder

Inspect every running process in a sortable list or tree view with live search, filters, and a details pane.

- **Safe process control:** Before terminating, signaling, or changing priority on a process, Nexus verifies its identity twice against the OS so a recycled PID cannot be hit by mistake. Critical system processes stay protected.
- **Efficiency Mode & CPU affinity:** Throttle background apps into low-power Efficiency Mode straight from the toolbar or context menu on all three platforms. On Windows and Linux, you can also assign per-process CPU core affinity.
- **Dense action bar and hold-to-confirm kills:** A compact action bar keeps process actions in one row. Destructive kills require a 700 ms hold to confirm.
- **Drag-and-drop File Lock Finder:** Drop any locked file or folder onto the Nexus window, or click **File Locks...** from Processes or Disk Space, to see which process holds it open. End the locking process right inside the modal and click **Recheck** to confirm it released.

<p align="center">
  <img src="docs/screenshots/processes-macos.png" alt="Processes view showing live search, List and Tree toggle, sortable columns, and a process details pane">
  <br>
  <sub>Processes view with search, List and Tree modes, filters, and a live details pane.</sub>
</p>

### Disk Space Analyzer

Find what is filling your drive without waiting through background scans at startup. Disk Space scans only when you open the view.

- **Visual breakdown:** Explore folders with an interactive squarified treemap and a 7-category storage breakdown.
- **Duplicate file finder:** Locate exact duplicates using a 2-pass SHA-256 check.
- **Snapshot diffs:** Compare saved local snapshots to see which directories grew since your last scan.

<p align="center">
  <img src="docs/screenshots/disk-space-macos.png" alt="Disk Space view displaying folder analysis, guided permission status, and the Ocean Metaballs GPU visualizer">
  <br>
  <sub>Disk Space Analyzer with guided permission status and a built-in GPU visualizer.</sub>
</p>

### Historical Health Trends & Unprivileged Disk SMART

- **Health Trends time-travel:** Open **System Info & Health** and click any point on the Health Trends chart (within ±120 seconds) or drag across a time window. Nexus queries local SQLite history and shows which processes drove past CPU, memory, GPU, disk, or network spikes.
- **Unprivileged Disk SMART & SSD temperatures:** Read physical drive health and NVMe/SSD temperatures without admin rights across macOS, Linux, and standard Windows NVMe and SATA controllers. Proprietary RAID and VMD controllers are skipped rather than probed unsafely.

<p align="center">
  <img src="docs/screenshots/system-info-macos.png" alt="System Info and Health view showing hardware specifications, subsystem VFD cards, and the interactive Health Trends chart">
  <br>
  <sub>System Info and Health view with hardware specs, subsystem status cards, and historical Health Trends.</sub>
</p>

---

## v0.14.0 Visual Styles & Layouts

- **11 UiStyle presets:** Modern Glass, macOS, KDE Plasma, Windows 11, Windows 7, Windows Vista, Windows XP, Retro, Futuristic, Minimalist, and Fancy. Styles are orthogonal to color and compose with all 23 Color Themes. An automated WCAG 2.2 AA contrast solver keeps text at 4.5:1 or higher.
- **Two workspace layouts:** Choose Instrument Console (default) or Bento Studio in Settings or in the top-bar quick popover.
- **Automatic InstrumentStyle:** Each style picks an InstrumentStyle for you. Retro defaults to Retro VFD and the others default to Modern. A toggle lets you override the choice.
- **Liquid Settings:** A two-column searchable Settings view that collapses the main sidebar to a 56 px vector icon rail. It includes a live widget preview strip and a "Reset to defaults" button on every tunable card.
- **Accessibility and performance:** Full AccessKit screen-reader support, 2.0 px keyboard focus rings, and reduced-motion gating. The window is frameless and edge-to-edge with cross-OS glass. Preferences (v7) save as 400 ms debounced atomic writes. Rendering has zero idle cost, with separate frame pacing on AC power and battery (macOS and Linux). The process view has a dense action bar with 700 ms hold-to-confirm kills. The core, UI, disk, automation, and CLI crates enforce `#![forbid(unsafe_code)]`.

<p align="center">
  <img src="docs/screenshots/bento-studio-macos.png" alt="Bento Studio layout with a 56 px expanding icon rail and a 50/50 hero">
  <br>
  <sub>Bento Studio, the opt-in layout, with a 56 px expanding icon rail and a 50/50 hero.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/settings-macos.png" alt="Liquid Settings with two searchable columns, a live 11-style visual picker, and a widget preview">
  <br>
  <sub>Liquid Settings with a live 11-style visual picker and widget preview.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/live-telemetry.gif" alt="Animated preview of a live Catmull-Rom chart and rolling odometer digits">
  <br>
  <sub>Live Catmull-Rom chart and rolling odometer motion.</sub>
</p>

| | |
| :---: | :---: |
| <img src="docs/screenshots/style-macos.png" width="400" alt="Dashboard in the macOS UiStyle preset"><br>**macOS** | <img src="docs/screenshots/style-retro.png" width="400" alt="Dashboard in the Retro UiStyle preset with Retro VFD instruments"><br>**Retro** |
| <img src="docs/screenshots/style-futuristic.png" width="400" alt="Dashboard in the Futuristic UiStyle preset"><br>**Futuristic** | <img src="docs/screenshots/style-windows7.png" width="400" alt="Dashboard in the Windows 7 UiStyle preset"><br>**Windows 7** |
| <img src="docs/screenshots/style-windows11.png" width="400" alt="Dashboard in the Windows 11 UiStyle preset"><br>**Windows 11** | <img src="docs/screenshots/style-windowsxp.png" width="400" alt="Dashboard in the Windows XP UiStyle preset"><br>**Windows XP** |

---

## Themes, Visuals & Customization

### 23 Built-In Themes & Custom Color Wheel

Pick from 23 presets, including `Nexus Default` (follows your OS Light or Dark mode), `Crystal Glass`, `Clean Light`, `Dracula`, `Nord`, `Solarized Dark`, `Solarized Light`, `KDE Breeze Dark`, `KDE Breeze Light`, and `KDE System Scheme` (reads `~/.config/kdeglobals`). An interactive HSV color wheel lets you build and save custom color presets. Themes now compose with the 11 UiStyle presets described in the section above.

<p align="center">
  <img src="docs/screenshots/theme-presets-macos.png" alt="Grid of six Nexus themes: Nexus Default, Clean Light, Cherry Blossom, Neon, Outer Space, and Solarized Light">
  <br>
  <sub>Six of the 23 built-in themes: Nexus Default, Clean Light, Cherry Blossom, Neon, Outer Space, and Solarized Light.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/theme-switch.gif" alt="Animated preview of live theme switching">
  <br>
  <sub>Live theme switching.</sub>
</p>

### Composable Dashboard Pages

Arrange rows, columns, and tiles across 14 tile faces, including scrolling charts, gauges, and 16-segment VFD meters. Drag rows to reorder them, undo or redo changes with `Cmd+Z` / `Ctrl+Z`, add extra pages to the sidebar from templates, and export or import `.nexuspage` files.

<p align="center">
  <img src="docs/screenshots/pages-macos.png" alt="Custom Thermals dashboard page built with composable rows and sensor tiles">
  <br>
  <sub>A custom Thermals page created in the Pages sidebar.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/page-edit.gif" alt="Animated preview of page edit mode adding a new row and discarding the change">
  <br>
  <sub>Page edit mode adding and discarding a row.</sub>
</p>

### Transparent Popout Mini-Monitors & GPU Visualizers

- **Popout mini-monitors (`.nexusskin`):** Detach a borderless HUD with 5 bundled skins: `Winamp`, `Windows Media Player`, `Windows Task Manager`, `Console`, and `Traces`. Set the window level (`TopMost`, `Normal`, or `Desktop`), adjust opacity, or keep it translucent until you hover over it.
- **Built-in GPU visualizers:** Switch between three hardware-accelerated WGSL visualizers (`Ocean Metaballs`, `48x26 Defrag Blocks`, and `Tempest Vector Tunnel`) in Disk Space or full-screen with `F12`.

<p align="center">
  <img src="docs/screenshots/popout-winamp-macos.png" width="290" alt="Winamp-styled transparent popout mini-monitor showing CPU, GPU, Memory, and Thermal VFD readouts">
  <br>
  <sub>The Winamp popout mini-monitor skin detached from the main window.</sub>
</p>

---

## Opt-In Features (Off by Default)

Every feature below stays switched off on a fresh install. Nothing runs in the background or opens a port until you turn it on in **Settings**. (Existing users upgrading from an earlier release keep their saved preferences.)

- **NexusGlass translucent window backdrop:** Off by default to keep idle GPU and RAM overhead low, and clamped automatically when OS Reduced Transparency is active. Turn it on in Settings (or preview it live in the welcome tour) for real-time optical refraction with five live sliders (**Frost**, **Tint**, **Edge refraction**, **Color saturation**, **Surface wash**) and **Freeze glass while not in front** so screenshots and screen recordings stay clean.
- **Automatic Process Rules & Background Automation:** Wildcard priority rules, auto-balancing, and idle Efficiency Mode throttling never modify your processes until you enable **Execute automation actions automatically** in Settings. Quiet Hours can also mute alert notifications on a local schedule.
- **Windows Layer 2 Sensor Bridges:** Pull CPU die, RAM DIMM, VRM, voltage, and fan RPM sensors on Windows from **HWiNFO64** shared memory or **LibreHardwareMonitor** local HTTP without Nexus bundling any kernel drivers.
- **Local AI Access (`nexus --mcp`):** A read-only local stdio Model Context Protocol server with 8 inspection tools, zero network listeners, and strict redaction of hostnames, user home paths, service binary paths, and socket endpoints. Enable it in **Settings > Remote & Updates > AI Access** to copy a ready-to-paste client config.
- **Encrypted Companion Remote Server & Alert Webhooks:** Nexus opens zero network listeners and sends no outbound alerts unless you explicitly configure a webhook or start the companion remote server.

---

## More Views

Nexus includes 18 views in the desktop sidebar: Summary (Dashboard), Composable Pages, Processes, Performance, Apple Silicon / SoC & Thermals, Power & Freq, Disk Space, Connections, Wireless & LAN Radar, Services, Startup Apps, Drivers, Installed Apps, Users, System Info & Health, Benchmarks, Flight Recorder, Honesty & Provenance, and Settings.

| | |
| :---: | :---: |
| <img src="docs/screenshots/performance-macos.png" width="400" alt="Performance view displaying total, user, and kernel CPU curves and per-core sparklines"><br>**Performance:** total, user, and kernel CPU curves plus per-core sparklines | <img src="docs/screenshots/apple-silicon-macos.png" width="400" alt="Apple Silicon and Thermals view displaying cluster residency, GPU telemetry, and die sensors"><br>**SoC & Thermals:** cluster residency, GPU telemetry, and die sensors |
| <img src="docs/screenshots/benchmarks-macos.png" width="400" alt="Benchmarks view with CPU, GPU, disk, and internet benchmark suites"><br>**Benchmarks:** CPU, offscreen GPU, uncached disk, and internet suites | <img src="docs/screenshots/honesty-macos.png" width="400" alt="Honesty and Provenance view auditing live sensor states, quality tiers, and data sources"><br>**Honesty & Provenance:** live sensor state, quality tier, and data source audit |
| <img src="docs/screenshots/drivers-macos.png" width="400" alt="Drivers view listing loaded system drivers and extensions"><br>**Drivers:** kernel extensions, DriverKit, and loaded system drivers | <img src="docs/screenshots/settings-macos.png" width="400" alt="Settings view for themes, NexusGlass, automation, Layer 2 bridges, AI Access, and updates"><br>**Settings:** two-column searchable Liquid Settings for styles, themes, NexusGlass, automation, sensor bridges, AI Access, and updates |

<p align="center">
  <img src="docs/screenshots/live-graphs.gif" alt="Animated preview of live scrolling graphs">
  <br>
  <sub>Live scrolling graphs updating in real time.</sub>
</p>

<p align="center">
  <img src="docs/screenshots/vfd-meters.gif" alt="Animated preview of 16-segment VFD meters updating for CPU Load, Memory Used, and GPU Active">
  <br>
  <sub>16-segment VFD meters updating live for CPU Load, Memory Used, and GPU Active.</sub>
</p>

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
nexus trace record --seconds 5                # Record a .nexustrace flight recorder capture
nexus export --format csv --last 24h          # Full-range SQLite export (supports d/h/m/s, up to 100k rows)
nexus prometheus --port 9182                  # Serve honesty-preserving /metrics endpoint
nexus prometheus --grafana                    # Print Grafana dashboard JSON
nexus prometheus --telegraf                   # Print Telegraf TOML config
nexus remote --port 51843                     # Run ChaCha20-Poly1305 encrypted Bonjour server
nexus doctor                                  # Audit sensors, WGSL shaders, and bundled skins
nexus --mcp                                   # Run read-only stdio MCP server
```

Override the SQLite telemetry history path at runtime with `NEXUS_TELEMETRY_DB_PATH`.

### Privacy & Security

- **Zero telemetry and zero crash reporting:** Nexus makes no background analytics, telemetry, or crash-upload connections. Outbound requests occur only when you run a network benchmark, configure an alert webhook, start the companion remote server, or check for updates.
- **Zero bundled kernel drivers:** Nexus ships no `.sys` or `.kext` drivers, avoiding kernel-level anti-cheat conflicts and driver signing risks.
- **Windows DLL-hijack mitigation:** Windows MSVC GUI and CLI binaries link with `/DEPENDENTLOADFLAG:0x800` so dependent system DLLs resolve exclusively from `System32`.
- **Single-instance IPC isolation:** Windows IPC uses a per-user Named Pipe (`\\.\pipe\NexusSystemMonitor.<sid>`) protected by a current-user SID SDDL DACL and `PIPE_REJECT_REMOTE_CLIENTS` instead of localhost TCP. Unix domain sockets on macOS and Linux bind with `0600` permissions.
- **Minisign-verified updates:** In-app updates verify both the release feed and the downloaded archive against an embedded minisign public key before replacing files (`nexus-update`).
- **Encrypted companion remote:** The optional companion server uses X25519 key exchange, HKDF-SHA256, and ChaCha20-Poly1305 AEAD over `_nexus-remote._tcp` Bonjour/mDNS.
- **License:** Released under the [MIT License](LICENSE). See [SECURITY.md](SECURITY.md) for vulnerability reporting.

<details>
<summary><strong>Honest Platform Capability Matrix (macOS, Windows, Linux)</strong></summary>

<br>

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| **CPU, Memory, Process Table & Disk I/O** | Unprivileged (Mach, `libproc`, `sysctl`) | Unprivileged (Win32 Toolhelp32, `GetSystemTimes`, `IOCTL_DISK_PERFORMANCE`) | Unprivileged (`/proc`, `/sys`, `statvfs`) |
| **CPU Topology & Package Power** | Unprivileged (`libIOReport` E/P clusters & Watts) | Unprivileged (P/E/LP-E topology + EMI RAPL via PDH) | Unprivileged (`/sys` hybrid topology + powercap RAPL, `EACCES` reported honestly if restricted) |
| **GPU Telemetry** | Unprivileged (`IOAccelerator` / `libIOReport`) | Unprivileged (NVML with D3 sleep guard + DXGI/PDH fallback) | Unprivileged (`/sys/class/drm`, `hwmon`, `nvidia-smi`) |
| **Disk SMART & SSD Temps** | Unprivileged (`ioreg` NVMe / block devices) | Unprivileged (`DeviceIoControl` for `stornvme`/`storahci`/`atapi`, proprietary RAID/VMD skipped) | Unprivileged (`/sys/block` + `hwmon` / NVMe sysfs) |
| **Board / VRM / Fan / DIMM Sensors** | Unprivileged (`AppleSMC` channels where exposed) | Opt-in Layer 2 bridge (HWiNFO64 SM2 or LibreHardwareMonitor HTTP) | Unprivileged (`/sys/class/hwmon` where kernel exposes sensors) |
| **File Lock Finder** | Unprivileged (`lsof -F pcn`) | Unprivileged (Restart Manager API with binary-split batching) | Unprivileged (`/proc/*/fd`, root-owned processes hidden without elevation) |
| **Efficiency Mode & Affinity** | `PRIO_DARWIN_BG` (affinity unsupported by XNU) | `ProcessPowerThrottling` EcoQoS + `SetProcessAffinityMask` | `nice +19` fallback + `sched_setaffinity` |
| **Wi-Fi SSID & Disk Root Scan** | Requires Location Services (SSID) and Full Disk Access (protected paths), guided permission cards shown | Unprivileged (`netsh wlan`), protected system dirs need elevation | Unprivileged (`nmcli` / `iw` / `/proc/net/wireless`) |
| **Window Backdrop (`NexusGlass`)** | `NSGlassEffectView` (macOS 26+) / Vibrancy | DXGI Desktop Duplication capture or DWM Acrylic | Compositor translucency / solid fallback |
| **Live Automation & `nexus --mcp`** | Opt-in (`false` by default) | Opt-in (`false` by default) | Opt-in (`false` by default) |

</details>

<details>
<summary><strong>Rust Architecture & Telemetry Internals</strong></summary>

<br>

- **Workspace layout:** 10-crate Rust 2024 workspace (`nexus-core`, `nexus-collectors-macos`, `nexus-collectors-linux`, `nexus-collectors-windows`, `nexus-disk`, `nexus-automation`, `nexus-glass`, `nexus-ui`, `nexus-cli`, `nexus-update`) built on `egui`, `wgpu`, `winit`, and `ratatui`. Core, disk, automation, UI, and CLI crates enforce `#![forbid(unsafe_code)]`, while OS collector crates isolate native platform calls.
- **Typed honesty envelope:** Every reading travels inside `Metric<T>` carrying an 8-state `ValueState`, a 4-tier `MetricQuality`, and an interned `SourceId`. Cross-sensor coherence checks prevent inconsistent display states.
- **PID-reuse safety:** Every process action carries a `ProcessKey(pid, creation_token_us, uid)` verified twice against the kernel around every signal, priority, affinity, or termination call. Critical OS processes and PIDs are blocked by `check_critical_process_for_os`.
- **Efficiency Mode & automation:** Uses `SetProcessInformation(ProcessPowerThrottling)` paired with `IDLE_PRIORITY_CLASS` on Windows, `setpriority(PRIO_DARWIN_BG)` on macOS, and `nice +19` on Linux. When enabled in Settings, `RulesEngine`, `AutoBalanceService`, and `IdleThrottleService` run with bounded per-process deduplication.
- **Two-layer Windows telemetry:** Layer 1 (default, user-mode) reads `GetLogicalProcessorInformationEx` + `CPUID.1A.0` for hybrid P/E/LP-E topology, EMI RAPL package power via PDH, NVML or DXGI/PDH GPU load and VRAM with SetupAPI D3 power-state checks so sleeping Optimus/MUXless dGPUs stay asleep, `GetIfTable2`, `IOCTL_DISK_PERFORMANCE`, `GetExtendedTcpTable` / `GetExtendedUdpTable`, Windows SCM services, and allowlisted `DeviceIoControl` SMART telemetry. Layer 2 (opt-in) connects to `Global\HWiNFO_SENS_SM2` or `http://127.0.0.1:8085/data.json`.
- **Read-only MCP server:** `nexus --mcp` (or `nexus mcp`) runs a local stdio JSON-RPC 2.0 server supporting MCP protocol versions `2024-11-05` through `2025-11-25` with 8 read-only tools (`get_overview`, `list_processes`, `get_process`, `query_history`, `get_history_processes`, `list_services`, `list_startup_items`, `list_disks`) and automatic redaction of hostnames, binary paths, accounts, socket endpoints, and local home directories (`/Users/<name>`, `/home/<name>`, `<drive>:\Users\<name>` -> `<user>`).
- **NexusGlass & popout rendering:** The popout HUD shares the primary `wgpu` device, and all three built-in WGSL shaders are `naga`-validated at compile/test time. On Windows, **Freeze glass while not in front** holds the last captured frame and clears `WDA_EXCLUDEFROMCAPTURE` for clean screen capture.

</details>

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
