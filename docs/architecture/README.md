# Nexus System Monitor Architecture

This document holds the internal workspace layout, UI style taxonomy, telemetry provenance pipeline, security boundaries, and platform capability matrix for contributors.

For the visual UI style and shell architecture diagram, open [`nexus-ui-style-system.drawio`](nexus-ui-style-system.drawio).

## Workspace Layout

`Cargo.toml` defines an 11-member Rust 2024 workspace: 10 runtime crates under `crates/` plus the release feed signer under `tools/update-feed`:

| Member | Role | `unsafe` Policy |
| :--- | :--- | :--- |
| `crates/nexus-core` | Shared telemetry models, `Metric<T>` provenance envelope, health scoring, benchmarks, Prometheus, encrypted remote server, MCP DTOs | `#![forbid(unsafe_code)]` |
| `crates/nexus-collectors-macos` | Unprivileged Mach, `libproc`, `sysctl`, `libIOReport`, `IOAccelerator`, `AppleSMC`, `ioreg`, `lsof`, and `launchd` collectors | Quarantined OS FFI |
| `crates/nexus-collectors-windows` | Layer 1 Win32/PDH/NVML/DXGI/SetupAPI/Restart Manager/SCM/SMART collectors + opt-in Layer 2 HWiNFO64/LibreHardwareMonitor bridges | Quarantined OS FFI |
| `crates/nexus-collectors-linux` | `/proc`, `/sys`, `statvfs`, `hwmon`, `powercap`, DRM, `nvidia-smi`, `nmcli`/`iw`, and `systemd` collectors | Quarantined OS FFI |
| `crates/nexus-disk` | Parallel directory scanner, squarified treemap, 2-pass SHA-256 duplicate finder, SQLite history/snapshot stores, `.nexustrace` codec | `#![forbid(unsafe_code)]` |
| `crates/nexus-automation` | `ActionCoordinator`, double `ProcessKey` verification, `RulesEngine`, alert evaluation, webhook delivery, Gaming Mode journal | `#![forbid(unsafe_code)]` |
| `crates/nexus-glass` | Platform optical window backdrops (`NSGlassEffectView`/vibrancy, DXGI Desktop Duplication/DWM Acrylic, Linux compositor) and cross-OS Reduced Transparency probes | Quarantined OS FFI |
| `crates/nexus-ui` | `egui` + `wgpu` + `winit` desktop GUI and pop-out mini-monitor, split into `shell/`, `widgets/`, and `views/` | `#![forbid(unsafe_code)]` |
| `crates/nexus-cli` | Unified `nexus` CLI, 8-pane `ratatui` TUI, and local stdio MCP server | `#![forbid(unsafe_code)]` |
| `crates/nexus-update` | Signed `latest.json` updater verifying Ed25519 minisign signatures against embedded public key | Rust + minimal Win32 FFI (`apply.rs`) |
| `tools/update-feed` | CI tool that builds and signs `latest.json` and per-asset `.minisig` files | Pure Rust |

## UI Style System & Shell Taxonomy

Nexus separates visual chrome from color palettes. Each of the 13 `UiStyle` variants is declared by a const `StyleManifest` and `StyleSpec` driving `SurfacePainter`, `WidgetKit`, and the unified `DashboardBlueprint` across 5 `ShellArchetype` frames:

| Shell Archetype | Navigation Pattern | Styles |
| :--- | :--- | :--- |
| `FloatingSidebar` | Rounded floating sidebar inset over the window canvas | `macOS 27`, `Nexus Modern`, `Sakura` |
| `DockedSidebar` | Flush edge-docked navigation sidebar | `Windows 11`, `KDE Plasma 6.8`, `Windows 7`, `Windows Vista`, `Minimalist` |
| `TopConsoleNav` | Top 4-hub console bar with secondary sub-tab strip | `SteamOS`, `JARVIS` |
| `HardwareRack` | Machined hardware rack selector bank | `Retro`, `SteamPunk` |
| `AngledDeck` | Angled cyber-deck rail with chamfered markers | `Anime` |

### Widget Primitives (`WidgetKit`) & Rendering

- **Primary hero gauges (`GaugeMetaphor`):** `SmoothBar` (`macOS 27`, `Windows 11`, `KDE Plasma 6.8`, `Nexus Modern`, `SteamOS`, `Sakura`), `GlossBar` (`Windows 7`), `AnalogDial` (`Windows Vista`, `SteamPunk`), `ArcRing` (`JARVIS`), `SegmentedVfd` (`Retro`, `Anime`), and `HairlineBar` (`Minimalist`).
- **Glass policy:** Interior data cards stay opaque (`CardSurfacePolicy::OpaqueCards`). Styles declaring `GlassMaterialHint::Opaque` (`Minimalist`, `Retro`, `SteamOS`, `Anime`, `SteamPunk`) override NexusGlass to solid surfaces, and OS Reduced Transparency clamps glass across macOS, Windows, and Linux.
- **Pop-out & shaders:** The detached `.nexusskin` mini-monitor shares the primary `wgpu` device and queue. All three embedded WGSL visualizers (`Ocean Metaballs`, `48x26 Defrag Blocks`, `Tempest Vector Tunnel`) are `naga`-validated in unit tests.
- **Accessibility & typography:** Automated tests check all `13 x 23 = 299` style-by-theme combinations against WCAG 2.2 AA (`>= 4.5:1` text floor including muted text, `>= 3.0:1` focus rings), enforce `14 px` body / `12 px` caption / `24 px` compact row (`28 px` comfortable) floors, and expose native AccessKit trees (`NSAccessibility`, Windows UI Automation, Linux AT-SPI). Bundled fonts (`Inter`, `JetBrains Mono`, `Michroma`, `Silkscreen`) are 100% SIL OFL 1.1.

## Telemetry Provenance & Process Safety

- **Typed provenance envelope:** Every reading travels inside `Metric<T>` carrying an 8-state `ValueState`, a 4-tier `MetricQuality`, and an interned `SourceId`. Cross-sensor coherence checks prevent contradictory display states and refuse to fabricate zeros for missing or permission-gated hardware readings.
- **PID-reuse safety:** Every process action carries `ProcessKey(pid, creation_token_us, uid)`, verified twice against the OS kernel around every signal, priority, affinity, Efficiency Mode, or termination call. Critical OS processes are blocked by `check_critical_process_for_os`.
- **Two-layer Windows telemetry:**
  - **Layer 1 (default, user-mode):** `GetLogicalProcessorInformationEx` + `CPUID.1A.0` hybrid P/E/LP-E topology, EMI RAPL package power via PDH, NVML or DXGI/PDH GPU telemetry with SetupAPI D3 sleep guards so sleeping dGPUs stay asleep, `GetIfTable2`, `IOCTL_DISK_PERFORMANCE`, `GetExtendedTcpTable`/`GetExtendedUdpTable`, Windows SCM services, and allowlisted `DeviceIoControl` SMART queries (`stornvme`, `storahci`, `atapi`).
  - **Layer 2 (opt-in):** Read-only bridges to `Global\HWiNFO_SENS_SM2` shared memory or `http://127.0.0.1:8085/data.json` (LibreHardwareMonitor, non-loopback URLs rejected).
- **Read-only local MCP server:** `nexus --mcp` (`nexus mcp`) serves JSON-RPC 2.0 over local stdio supporting MCP protocol versions `2024-11-05` through `2025-11-25` with 8 read-only tools (`get_overview`, `list_processes`, `get_process`, `query_history`, `get_history_processes`, `list_services`, `list_startup_items`, `list_disks`) and automatic redaction of hostnames, binary paths, accounts, socket endpoints, and local home directories.

## Platform Capability Matrix

| Capability | macOS | Windows | Linux |
| :--- | :--- | :--- | :--- |
| **CPU, Memory, Process Table & Disk I/O** | Unprivileged (Mach, `libproc`, `sysctl`; UID 0 daemons require elevation) | Unprivileged (Win32 Toolhelp32, `GetSystemTimes`, `IOCTL_DISK_PERFORMANCE`) | Unprivileged (`/proc`, `/sys`, `statvfs`) |
| **CPU Topology & Package Power** | Unprivileged (`libIOReport` E/P clusters and Watts) | Unprivileged (P/E/LP-E topology + EMI RAPL via PDH) | Unprivileged (`/sys` hybrid topology + powercap RAPL; `EACCES` reported plainly) |
| **GPU Telemetry** | Unprivileged (`IOAccelerator` / `libIOReport`) | Unprivileged (NVML with D3 sleep guard + DXGI/PDH fallback) | Unprivileged (`/sys/class/drm`, `hwmon`, `nvidia-smi`) |
| **Disk SMART & SSD Temps** | Unprivileged (`ioreg` NVMe / block devices) | Unprivileged (`DeviceIoControl` for `stornvme`/`storahci`/`atapi`; proprietary RAID/VMD skipped) | Unprivileged (`/sys/block` + `hwmon` / NVMe sysfs) |
| **Board / VRM / Fan / DIMM Sensors** | Unprivileged (`AppleSMC` channels where exposed) | Opt-in Layer 2 bridge (HWiNFO64 SM2 or LibreHardwareMonitor loopback HTTP) | Unprivileged (`/sys/class/hwmon` where kernel exposes sensors) |
| **File Lock Finder** | Unprivileged (`lsof -F pcn`) | Unprivileged (Restart Manager API with binary-split batching) | Unprivileged (`/proc/*/fd`; root-owned processes hidden without elevation) |
| **Efficiency Mode & Affinity** | `PRIO_DARWIN_BG` (per-core affinity unsupported by XNU) | `ProcessPowerThrottling` EcoQoS + `SetProcessAffinityMask` | `nice +19` fallback + `sched_setaffinity` |
| **Wi-Fi SSID & Disk Root Scan** | Requires Location Services (SSID) and Full Disk Access (protected paths); guided permission cards shown | Unprivileged (`netsh wlan`); protected system dirs need elevation | Unprivileged (`nmcli` / `iw` / `/proc/net/wireless`) |
| **Window Backdrop (`NexusGlass`)** | `NSGlassEffectView` (macOS 26+) / Vibrancy + Reduced Transparency probe | DXGI Desktop Duplication or DWM Acrylic + Reduced Transparency probe | Compositor translucency / solid fallback + KDE/GNOME Reduced Transparency probe |
| **Live Automation & `nexus --mcp`** | Opt-in (`false` by default) | Opt-in (`false` by default) | Opt-in (`false` by default) |
