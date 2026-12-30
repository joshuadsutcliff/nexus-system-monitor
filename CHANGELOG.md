# Changelog

All notable changes to **Nexus System Monitor** are documented in this file.

## [v0.15.0] - 2026-12-29

Nexus now starts with a layout that matches your operating system and preserves your saved preferences when you upgrade. Choose from 13 visual styles, explore the updated dashboard, and find familiar tools under clearer names. Existing command-line aliases still work.

### Added
- **13-Style Slot-Driven Style Kit & 5 Shell Archetypes (`style.rs`, `style_painters.rs`, `shell/archetypes.rs`):** Expanded the orthogonal `UiStyle` system to 13 `StyleManifest`-driven styles across 5 reusable `ShellArchetype` frames (`FloatingSidebar`, `DockedSidebar`, `TopConsoleNav`, `HardwareRack`, `AngledDeck`): 4 modern OS and studio styles (`macOS 27`, `Windows 11`, `KDE Plasma 6.8`, `Nexus Modern`) and 9 classic and custom styles (`Windows 7`, `Windows Vista`, `Minimalist`, `Retro`, `SteamOS`, `JARVIS`, `Anime`, `Sakura`, `SteamPunk`).
- **Host-OS Auto-Matching & Serde Compatibility (`style.rs`, `prefs.rs`):** Fresh launches automatically match the host operating system (`macOS 27` on macOS, `Windows 11` on Windows, `KDE Plasma 6.8` on Linux) while preserving saved preferences and backward-compatible serde/CLI aliases for retired style names.
- **Unified `DashboardBlueprint` & `WidgetKit` (`views/dashboard.rs`, `widgets/kit.rs`):** Replaced the separate `InstrumentConsole` and `BentoStudio` layouts with one declarative `DashboardBlueprint` driven by each style's manifest, while keeping opt-in `Custom Pages` available under the sidebar. Added `WidgetKit` with 8 style-driven primitives including `AnalogDial`, `ArcRing`, and `SegmentedVfd`, plus a frosted Settings `Live Preview` glass card.
- **Cross-OS Reduced Transparency & `GlassMaterialHint::Opaque` (`nexus-glass`, `linux_probe.rs`):** Added explicit opaque material gating for styles that mandate solid surfaces and cross-OS Reduced Transparency probes on macOS, Windows, and Linux.
- **Hardened `--screenshot-redact` Privacy Mode (`views/redact.rs`, `views/platform_cache.rs`, `desktop.rs`):** Expanded `--screenshot-redact` (`NEXUS_SCREENSHOT_REDACT=1`) to scrub live process lists, services, startup items, sockets, user sessions, installed apps, drivers, mounted volumes, disk scans, process details, and wireless/LAN radar reports to RFC 5737 (`192.0.2.x`) and generic workstation identifiers without altering normal execution.

### Changed
- **Modular `nexus-ui` Architecture (`shell/`, `widgets/`, `views/`):** Split the monolithic desktop views into modular `shell/`, `widgets/`, and `views/` modules while keeping `#![forbid(unsafe_code)]` across `nexus-ui`, `nexus-core`, `nexus-disk`, `nexus-automation`, and `nexus-cli`.
- **Plain-English View Names & Redesigned Screens (`views/`):** Renamed tabs to `Network Radar` (with a concentric dotted-canvas latency ring layout), `Sensors`, `Power` (60/40 layout), `Activity Recorder` (stacked multi-track timeline), and `Data Accuracy`, while retaining permanent CLI `--view` aliases for all legacy slugs. Streamlined `Processes` to a single-row toolbar.
- **100% SIL OFL 1.1 Bundled Font Suite (`assets/fonts/`):** Replaced `LED Dot-Matrix.ttf` with SIL OFL 1.1 `Silkscreen-Regular.ttf` alongside `Inter`, `JetBrains Mono`, and `Michroma` with bundled license texts.
- **Accessibility & Idle-Power Guarantees (`style.rs`, `theme/spacing.rs`):** Verified all `299` (`13 x 23`) style-by-theme combinations against WCAG 2.2 AA (`4.5:1` muted text floor), raised ergonomics floors (`14 px` body, `12 px` caption, `24 px` compact row height), and verified 0 Hz idle settling across all 13 styles.

## [v0.14.0] - 2026-12-23

### Added
- **UiStyle Engine:** 11-style `UiStyle` engine with orthogonal composition across all 23 themes, backed by a WCAG 2.2 AA contrast solver.
- **Workspace Layouts:** Concept A (Instrument Console) as the default layout, plus opt-in Concept B (Bento Studio).
- **Quick Style/Theme Popover:** Toolbar popover for fast Style and Theme switching.
- **Liquid Settings:** Two-column searchable Settings with a live widget preview strip and per-card reset.
- **Accessibility:** Full AccessKit screen-reader support.
- **Process Table:** Dense process bar with 700 ms hold-to-confirm kill.

### Changed
- **Glass:** Cross-OS frameless, edge-to-edge glass.
- **Preferences:** 400 ms debounced atomic writes (preferences schema v7).
- **Performance:** Zero-idle rendering with AC/battery frame pacing (macOS and Linux; Windows defaults to 60 Hz), and reduced-motion gating.
- **Dialogs:** Converted dialogs to `egui::Modal`.

## [v0.13.0] - 2026-12-17

### Added
- **Modern Live Meters & Opt-In Retro VFD Mode (`tokens.rs`, `theme.rs`, `prefs.rs`, `desktop_views.rs`):** Added `InstrumentStyle` (`Modern` default, `RetroVfd` opt-in) persisted in `preferences.json` and exposed in both **Colors / Themes -> Meter Style** and **Settings -> Appearance -> Meter & Instrument Style**. Modern mode renders live meters with clean rounded sub-cards, semantic status dots, monospace tabular readouts, and smooth pill progress bars across dark and light themes while keeping the classic 16-segment phosphor VFD look one click away.
- **Native OS Typography & Bundled Font Suite (`assets.rs`, `desktop.rs`, `spacing.rs`):** Added `load_ui_font_bundle()` to load native OS UI fonts (`SFNS.ttf` on macOS, `SegUIVar.ttf`/`segoeui.ttf` + `seguisb.ttf` + `CascadiaMono.ttf` on Windows) with bundled `Inter` (Regular, Medium, SemiBold) and `JetBrains Mono` (SIL OFL 1.1) as cross-platform weights and fallbacks. Upgraded headings, card titles, KPI values, and live numeric table columns with distinct Medium/SemiBold and tabular monospace hierarchy.

### Changed
- **Single-Sidebar Settings with Top Segmented Tabs (`desktop_views.rs`, `liquid.rs`):** Replaced the inner vertical Settings sidebar with a top `Settings` + inline search header and a horizontal segmented tab bar (`Appearance`, `Popout & Display`, `Automation & Alerts`, `Remote & Updates`). Converted **Curated Theme Presets** from a narrow scrolling list into a 230 px dropdown menu with color swatches.
- **Layered Card Surfaces, Inset Hairlines & Glass Floor (`liquid.rs`, `desktop_views.rs`, `desktop.rs`):** Upgraded cards to `12 px` corners with subtle luminance separation instead of heavy wireframe strokes, inset internal hairlines by 14 px, raised the NexusGlass content-card opacity floor so background text does not bleed through Settings or Dashboard cards, removed repeated slider row icons, and upgraded Settings typography (20 px title, 16 px headers, 14 px labels, 12.5 px descriptions).
- **Comfortable Sidebar Layout (`desktop.rs`):** Updated main sidebar rows to 14 px comfortable spacing with a 3 px left-edge accent pill on the active item and fixed bottom scroll clearance so `Honesty & Provenance` no longer clips behind the footer.

## [v0.12.2] - 2026-12-15

### Fixed
- **Windows Embedded EXE Icons (`crates/nexus-ui/build.rs`, `release.yml`, `package-windows.sh`):** Embedded `nexus-icon.ico` directly into `nexus-monitor.exe`, `NexusMonitor.exe`, and `nexus-gui.exe` via Windows SDK `rc.exe` (fail-closed in release builds) and staged `Resources/nexus-icon.ico` so Start Menu, Taskbar, Explorer, and Apps & Features display the Nexus icon instead of the blank default icon.
- **Windows Silent Install Desktop Shortcut (`installer/windows/NexusMonitor.iss`):** Enabled the `desktopicon` task by default so `/VERYSILENT` installs create the Desktop shortcut.

## [v0.12.1] - 2026-12-15

### Changed
- **Application Icon Suite (`crates/nexus-ui/assets/`, `Nexus System Monitor.png`):** Replaced the application icon across macOS (`AppIcon.png`, `nexus-icon.icns`), Windows (`nexus-icon.ico`), Linux (`nexus-icon-16.png` through `nexus-icon-1024.png`), and the repository README with the new beveled obsidian-and-cyan telemetry "N" icon.

## [v0.12.0] - 2026-12-15

### Added
- **First-Launch Welcome Tour & Screenshot Privacy Flag (`desktop_views.rs`, `desktop.rs`, `update_ui.rs`):** Added a dismissible 4-step welcome tour for fresh installs (`welcome_seen: false` on new profiles, `true` on migrated profiles) with a live **Try NexusGlass** toggle and replay actions in Settings and `Cmd+K`. Added `--screenshot-redact` (`NEXUS_SCREENSHOT_REDACT=1`) to mask local IPs, hostnames, and user paths during documentation captures.
- **NexusGlass Optical Backdrop (`nexus-glass`, `nexusglass.wgsl`, `liquid.rs`):** Added real-time optical glass window refraction backed by `NSGlassEffectView` / vibrancy on macOS, DXGI Desktop Duplication capture or DWM Acrylic on Windows, and compositor translucency on Linux. Added frameless Windows chrome, liquid Settings controls, 5 optical sliders (`Frost`, `Tint`, `Edge refraction`, `Color saturation`, `Surface wash`), and **Freeze glass while not in front** ("Freeze Behind") to hold the backdrop frame and clear `WDA_EXCLUDEFROMCAPTURE` for clean screenshots.
- **Read-Only MCP Server (`nexus --mcp`, `nexus mcp`):** Added a local stdio JSON-RPC 2.0 Model Context Protocol server (`crates/nexus-cli/src/mcp.rs`, `crates/nexus-core/src/mcp.rs`) supporting MCP protocol versions `2024-11-05` through `2025-11-25` with 8 read-only tools (`get_overview`, `list_processes`, `get_process`, `query_history`, `get_history_processes`, `list_services`, `list_startup_items`, `list_disks`). Added strict DTO privacy redaction (`redact_user_paths`) and an **AI Access** card in Settings > Remote & Updates with one-click JSON config copy.
- **File Lock Finder (`file_locks.rs`, `system_ops.rs`, `nexus-collectors-linux`):** Added a drag-and-drop and picker-driven File Lock Finder modal querying Windows Restart Manager (with binary-split batching), macOS `lsof -F pcn`, and Linux `/proc/*/fd`, with inline `ProcessKey`-verified End Process and recheck support.
- **Health Trends Historical Time-Travel (`desktop_views.rs`, `stores.rs`):** Added click-to-pin (`query_process_moment` within ±120s) and drag-to-select range (`query_process_range`) historical process inspection backed by SQLite process rollups in `telemetry.db`.
- **Unprivileged Disk SMART & SSD Temperatures (`smart.rs`, `system_ops.rs`, `nexus-collectors-linux`):** Added unprivileged physical disk SMART health and NVMe/SSD temperature reporting on Windows (`DeviceIoControl` with an explicit `stornvme` / `storahci` / `atapi` controller allowlist that skips proprietary RAID/VMD drivers), Linux sysfs/`hwmon`, and macOS `ioreg`.
- **Opt-In Layer 2 Windows Sensor Bridges (`hwinfo.rs`):** Added opt-in read-only bridges for HWiNFO64 shared memory (`Global\HWiNFO_SENS_SM2`) and LibreHardwareMonitor local HTTP JSON (`http://127.0.0.1:8085/data.json`) to surface CPU die, RAM DIMM, VRM, voltage, and fan RPM sensors without bundling kernel drivers.
- **Efficiency Mode (EcoQoS) & Cross-Platform Process Control (`nexus-automation`, OS collectors):** Added Efficiency Mode toggling across Windows (`SetProcessInformation(ProcessPowerThrottling)` + `IDLE_PRIORITY_CLASS`), macOS (`setpriority(PRIO_DARWIN_BG)`), and Linux (`nice +19`), Windows CPU affinity (`SetProcessAffinityMask` / `GetProcessAffinityMask`), Win32 priority class mapping, and unified `check_critical_process_for_os` critical-PID protection.
- **Native Windows Topology, Power, Connections & Services (`nexus-collectors-windows`):** Added hybrid P/E/LP-E core classification (`GetLogicalProcessorInformationEx` + `CPUID.1A.0`), Windows EMI RAPL package power via PDH, SetupAPI GPU D3 power-state checks so sleeping Optimus/MUXless dGPUs stay asleep, native `GetExtendedTcpTable` / `GetExtendedUdpTable` socket listing, and Win32 SCM service enumeration (`OpenSCManagerW` / `EnumServicesStatusExW`).
- **Full-Range SQLite Export & DB Path Override (`nexus-cli`, `nexus-disk`):** Updated `nexus export` to query full-range SQLite history (`query_range` up to 100,000 rows, supporting `d`/`h`/`m`/`s` durations) and added `NEXUS_TELEMETRY_DB_PATH` environment override.

### Changed
- **Standard Visuals Default & Reduced-Transparency Clamp (`theme.rs`, `prefs.rs`):** Fresh installs now default to Standard visuals (`nexusglass_enabled = false`) while preserving existing users' NexusGlass preference on upgrade and clamping glass effects when OS Reduced Transparency is enabled.
- **Opt-In Live Automation Gate (`prefs.rs`, `desktop.rs`):** Added `automation_auto_execute` (default `false`, `SCHEMA_REVISION = 6`) so background priority and EcoQoS automation only runs when explicitly enabled, paired with bounded action deduplication (`BoundedAppliedActions`).
- **Release Signing Targets (`.github/workflows/release.yml`):** Added `nexus-gui.exe` and `nexus-cli.exe` aliases to Windows Authenticode signing targets.

### Fixed
- **Visual Clipping & Legend Overlaps (`desktop.rs`, `desktop_views.rs`):** Fixed `SoC & Thermals` scrolled thread labels overflowing onto adjacent cards (`shrink_clip_rect`), moved the `Health Trends` legend above the plot area so high curves never cross text, and clipped `Disk Space` treemap labels inside each tile.

### Security
- **Windows DLL-Hijack Mitigation (`nexus-ui/build.rs`, `nexus-cli/build.rs`):** Linked MSVC binaries with `/DEPENDENTLOADFLAG:0x800`.
- **Single-Instance IPC Isolation (`ipc_pipe.rs`, `ipc.rs`):** Replaced Windows localhost TCP single-instance IPC with a per-user Named Pipe (`\\.\pipe\NexusSystemMonitor.<sid>`) protected by a current-user SID SDDL DACL and `PIPE_REJECT_REMOTE_CLIENTS`, and enforced `0600` permissions on Unix domain sockets.

## [v0.11.1] - 2026-12-10

### Changed
- **Release packaging:** Simplified release filenames to plain-English `Nexus-*` names (`Nexus-Mac-Apple-Silicon-0.11.1.dmg`, `Nexus-Windows-Installer-0.11.1.exe`, `Nexus-Linux-0.11.1.AppImage`, with `-Portable-` and `-CLI-` sorted below installers).
- **macOS DMG layout:** Removed the top-level `nexus` CLI symlink and `INSTALL-CLI.txt` from the DMG root so users only see `Nexus System Monitor.app` and `Applications`. The `nexus` CLI binary remains inside the app bundle and in the CLI archives.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.11.0...v0.11.1

## [v0.11.0] - 2026-12-09

### Highlights
- **macOS collector & IOReport:** Improved cluster clock noise filtering, measured MHz deduplication, energy channel resolution, and macOS app bundle integration.
- **Core cadence & health:** Refined collector cadence and health reporting in `nexus-core`.
- **Desktop UI & themes:** Polished desktop views, faces, preferences, process details, theme tokens, and in-app updater UI.
- **Docs & repository:** Refreshed README and screenshots, and added `SECURITY.md` and `CONTRIBUTING.md`.

### Fixed
- **Cross-platform CI:** Fixed non-macOS compilation of `nexus-collectors-macos` IOReport helpers and tests on Linux and Windows.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.10.0...v0.11.0

## [v0.10.0] - 2026-11-23

### Highlights
- **Composable pages:** The Dashboard is now a page. A page has rows, columns, sections and tiles. Page files are versioned. The old dashboard layout moves to a page on first start.
- **Face registry:** Each tile picks a face from a registry. The registry includes a real gauge face.
- **Edit mode:** Edit mode has Save, Discard, Add Row, Add Title and Configure Page. You can drag rows to reorder them.
- **Tile drawer:** The tile drawer finds sensors with patterns. Each sensor can have its own color.
- **Multiple pages:** The sidebar has a Pages section. You can add pages from templates.
- **Export and import:** You can export a page to a `.nexuspage` file and import it back. Import checks the file first.
- **Density setting:** A Density setting offers Comfortable and Compact.
- **Includes 0.9.2:** Version 0.9.2 was never published. This release includes all of it. That covers the Dashboard declutter, the KDE Breeze theme and the process table work.

### Changed
- **Process rows:** The top-5 process row buttons are removed from the Dashboard.

### Fixed
- **Missing sensors:** A tile with a missing sensor shows Missing sensor. It no longer falls back to CPU.
- **Page safety:** A saved page is not migrated again. A page from a newer version is kept. An import is refused while a Save or Discard prompt is open. Export does not overwrite a file without asking.
- **VFD row strip:** A VFD row no longer overflows a narrow tile. A meter title that does not fit truncates and the value moves below it. The strip wraps to a second line when meters get too narrow.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.9.1...v0.10.0

## [v0.9.2] - 2026-11-23

### Highlights
- **Dashboard declutter:** The Dashboard has one Edit toggle. Quick Actions moved to Cmd+K and the ... menu.
- **KDE Breeze theme:** There is a new KDE Breeze theme preset.
- **Process table:** The process table has a new header, a sort label, a header menu, a column catalog and a Show filter.
- **Process dialogs and keyboard:** Send Signal, priority and affinity have dialogs. The process table works from the keyboard. Keyboard actions and Send Signal always ask for confirmation. The affinity read is asynchronous.
- **Process views:** A List/Tree toggle, a CPU history column and a details pane are added. The details pane checks the process start time before it shows details.
- **Earlier UX steps:** Spacing tokens, a global egui style, a Density preference, a `--window-size` flag, global chrome declutter, a selection toolbar, a context menu and real process actions with a confirm dialog.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.9.1...v0.9.2

## [v0.9.1] - 2026-11-23

### Highlights
- **Linux NVIDIA GPU sensors:** NVIDIA GPU sensors now work on Linux through `nvidia-smi`.
- **CPU temperature:** CPU temperature comes from k10temp Tdie/Tctl or coretemp.
- **Per-disk used percent:** Each disk shows its used percent. The root disk is first.
- **Suspend/Resume fix:** The Linux Suspend/Resume signal now works correctly.
- **TUI version:** The TUI header shows the real version.
- **Updater hardening:** The updater uses a private download folder and a safer hand-off. Portable updates touch only shipped files.
- **Portable feed keys:** The portable feed keys are renamed.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.9.0...v0.9.1

## [v0.9.0] - 2026-11-22

### Highlights
- **In-app updater:** Nexus can check for, download and install updates from inside the app.
- **Signed update feed:** The update feed is signed and the app checks the signature before it installs anything.
- **macOS signing hardening:** The macOS release build uses stricter signing.
- **Fail-closed release preflight:** The release workflow stops when a signing or feed check fails.
- **Helper logging:** The Windows update helper writes a log of every run, shows errors, and deletes its temp copy. It no longer shows a console window.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.8.3...v0.9.0

## [v0.8.3] - 2026-11-21

### Highlights
- **Much faster graphs:** The Summary/Dashboard and Performance graphs are much faster. Graph mapping went from about 6 µs to about 34 ns per point. Idle CPU on macOS dropped from about 97% to about 28% at about 58 fps.
- **Smooth graph scrolling:** Graphs on every data tab now scroll smoothly in real time.
- **Capped redraws:** Redraws are capped and run slower when the window is unfocused.

### Fixed
- **Windows startup crash:** Fixed a startup crash when another app's `dxcompiler.dll` is on PATH.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.8.2...v0.8.3

## [v0.8.2] - 2026-11-20

### Highlights
- **Sortable Processes and Installed Apps columns:** Column headers are now clickable. Click a header to sort by that column. Click again to reverse the order. The active column shows a ▼ or ▲ marker.
- **Per-core process CPU%:** Process CPU% is now divided by the logical core count, so a fully busy process shows at most 100%.
- **Lower Windows memory use:** The Windows build uses the wgpu DX12 backend with low-power and memory hints, trims its working set with `K32EmptyWorkingSet`, loads the popout font once, and keeps 64 flight recorder snapshots (was 300).
- **User and system process classification:** Windows processes are classified as user or system through `ProcessIdToSessionId`. The Inspector shows sizes in MiB and GiB.

### Fixed
- **Disk write burn:** Removed an excess disk write loop.
- **Duplicate popout font load:** Removed the second font load in the popout window.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.8.1...v0.8.2

## [v0.8.1] - 2026-11-20

### Highlights
- **Windows & Linux CPU/RAM Footprint Remediation:** Eliminated the unthrottled 60 FPS idle redraw loop and startup full-drive `C:\` / `C:\Program Files` recursive scan storms, cutting idle CPU load to `< 2%` and physical memory usage to `< 80 MiB`.
- **Native Windows Dedicated GPU Telemetry (NVIDIA NVML + DXGI/PDH Fallback):** Added dynamic runtime `nvml.dll` FFI for NVIDIA GPUs (`windows.nvml.gpu`) and universal DXGI + PDH GPU Engine / VRAM fallback (`windows.d3dkmt.gpu`) for AMD, Intel, and NVIDIA adapters.
- **Native Windows Disk & Network I/O Throughput:** Added live physical/logical volume read/write `MB/s` and `IOPS` via `DeviceIoControl(IOCTL_DISK_PERFORMANCE)` + PDH fallback (`windows.ioctl.disk_performance`), per-process `GetProcessIoCounters`, and hardware NIC `Mbps` throughput via `GetIfTable2` (`windows.iphlpapi.if_table2`).
- **Native Windows & Linux Thermal Sensors, Clocks & Package Power:** Added `CallNtPowerInformation(ProcessorInformation)` CPU clock frequency, PDH ACPI thermal zone sensors (`windows.wmi.thermal`) with static-stub rejection, NVML GPU core temperature and board power, and Linux `/sys/class/drm` + `hwmon` GPU load, VRAM, and wattage (`linux.sysfs.drm`, `linux.sysfs.hwmon`).
- **Cross-Platform Terminology & 4-Card Hardware Architecture View:** Eliminated all leaked macOS/Apple strings on Windows and Linux and added the 4-card `"Processor, GPU & Thermal Architecture"` view (`CPU Core & Thread Topology`, `Dedicated & Integrated GPU Telemetry`, `Compute & Media Engines`, and `Hardware Thermal Sensors`).

### Fixed
- **Event Loop Pacing (`crates/nexus-ui/src/desktop.rs`):** Replaced unconditional per-frame `window.request_redraw()` with cadence-paced `ControlFlow::WaitUntil` deadlines and `StartCause::ResumeTimeReached` wakeups, running at 60 Hz only when an active WGSL shader view (`DiskSpace::Visualizer`, `F12` screensaver, or custom shader tile) or streaming disk scan is active.
- **Lazy Disk Space Scanning (`crates/nexus-ui/src/desktop.rs`, `crates/nexus-disk/src/lib.rs`):** Removed unconditional startup disk scanning from `GuiApp::new` so directory tree walks only start when the user opens the `Disk Space` view. Capped retained directory children per node to `64` and bounded parallel scanning to a 4-thread Rayon pool.
- **O(1) Windows Installed Apps Registry Enumeration (`crates/nexus-collectors-macos/src/system_ops.rs`):** Replaced recursive `C:\Program Files` directory walking with `HKLM` (`KEY_WOW64_64KEY` and `KEY_WOW64_32KEY`) and `HKCU` `...\CurrentVersion\Uninstall` registry reads (`DisplayName`, `DisplayVersion`, `Publisher`, `InstallLocation`, `EstimatedSize` KiB -> bytes).
- **Windows Process Working Set & Handle Hygiene (`crates/nexus-collectors-windows/src/lib.rs`):** Consolidated process sampling to a single `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` handle per PID, using `K32GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX` `WorkingSetSize` / `PrivateUsage`) and `GetProcessIoCounters`.
- **Hardware NIC Filtering (`crates/nexus-collectors-windows/src/lib.rs`):** Fixed `should_include_windows_if_row` to test `InterfaceAndOperStatusFlags` bit 1 (`0x02`, `FilterInterface`) and bit 0 (`0x01`, `HardwareInterface`) so physical Ethernet and Wi-Fi adapters (`0x05`, `HardwareInterface | ConnectorPresent`) are retained while NDIS lightweight filter rows (`0x02`, `0x03`), loopback (`24`), and tunnels (`131`) are excluded.
- **8-Byte Aligned PDH Counter Buffer (`crates/nexus-collectors-windows/src/lib.rs`):** Backed `PdhSession::scratch_buf` with `Vec<u64>` to guarantee 8-byte alignment for `PDH_FMT_COUNTERVALUE_ITEM_W`.

### Added
- **`HostPlatform` Cross-Platform UI Abstraction (`crates/nexus-core/src/platform.rs`, `crates/nexus-ui/`, `crates/nexus-cli/`):** Platform-aware headings, action labels (`Show in Explorer` / `Move to Recycle Bin` on Windows, `Show in File Manager` / `Move to Trash` on Linux, `Reveal in Finder` / `Move to Trash` on macOS), service/startup/driver terminology (`Windows SCM` / `systemd` / `launchd`), and sensor provenance descriptions.
- **Cross-Platform Parity Regression Tests (`crates/nexus-ui/src/lib.rs`, `crates/nexus-collectors-windows/src/lib.rs`):** Unit tests verifying NVML FFI struct layouts, `GetIfTable2` hardware NIC bitmasks, monotonic Disk/Network I/O delta calculations, PDH GPU Engine aggregation, and zero Apple/macOS strings when rendering Windows and Linux UI views.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.8.0...v0.8.1

---

## [v0.8.0] - 2026-11-20

### Highlights
- **Complete 8-Crate Native Rust Rewrite (`v0.8.0`):** Rebuilt Nexus System Monitor as an 8-crate Rust 2024 workspace (`nexus-core`, `nexus-collectors-macos`, `nexus-collectors-linux`, `nexus-collectors-windows`, `nexus-disk`, `nexus-automation`, `nexus-ui`, `nexus-cli`) powered by `winit` + `wgpu` + `egui` + `ratatui`.
- **18-View Apple HIG Desktop Application & 8-Pane TUI:** Delivered progressive-disclosure cards, guided permission unlock cards, 20 Crystal-Glass themes, an interactive HSV color wheel studio, 3 custom `naga`-validated WGSL shaders (`Ocean Metaballs`, `48x26 Defrag Blocks`, `Tempest Vector Tunnel`), and an independent native `.nexusskin` desktop popout mini-monitor (`Console`, `Traces`, `Winamp`, `Media Player`, `Win2000 Task Manager`).
- **Honesty & Provenance Engine (`Metric<T>`):** Typed 8-state `ValueState` and 4-tier `MetricQuality` envelope with interned `SourceId` provenance and automatic cross-sensor coherence validation (`repair_snapshot_coherence`).
- **PID-Reuse-Safe Automation & Encrypted Companion Remote:** Double-verified `ProcessKey(pid, creation_token_us, uid)` process controls, crash-journaled `GamingModeService`, wildcard `RulesEngine`, `AutoBalanceService`, SQLite `SnapshotDatabase` & `.nexustrace` flight recorder, 4-suite hardware benchmark studio, Prometheus `/metrics` exporter, and RFC-verified X25519 + HKDF-SHA256 + ChaCha20-Poly1305 companion remote server.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.7.0...v0.8.0

---

## [v0.7.0] - 2026-07-14

### What's Changed
- **Platform Symmetry (Sym-2):** Added macOS CPU/GPU die temperatures (`AppleSMC`) and `IOAccelerator` GPU load telemetry.
- **Process Name & Lifecycle Fixes:** Fixed macOS process name resolution and reliable application shutdown cleanup.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.6.0...v0.7.0

---

## [v0.6.0] - 2026-07-13

### What's Changed
- **Cross-Platform Collector Foundations:** Added multi-platform process, memory, storage, and service monitoring across Windows, macOS, and Linux.
- **Disk Space Analyzer & Duplicate Finder:** Added directory tree scanning, category breakdown, and SHA-256 duplicate file detection.

**Full Changelog**: https://github.com/joshuadsutcliff/nexus-system-monitor/compare/v0.5.2...v0.6.0

---

## [v0.5.2] - 2026-06-25

### What's Changed
- **Initial Public Multi-Platform Release:** Core system telemetry dashboard, process table, performance graphs, and desktop installer packaging.
