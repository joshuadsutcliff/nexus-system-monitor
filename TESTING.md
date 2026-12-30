# Testing & Verification Guide (`nexus-system-monitor`)

This document covers unit testing, static analysis, cross-target checks, CLI verification, headless TUI testing, privacy-redacted GUI screenshot verification, and resource/redraw measurement across **macOS**, **Linux**, and **Windows**.

---

## 1. Automated Test Suite & Static Gates

Run formatting, zero-warning Clippy, Windows cross-target `nexus-glass` lint, and the full workspace test suite:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p nexus-glass --target x86_64-pc-windows-gnu -- -D warnings
cargo test --workspace
```

### Key Invariants Verified by `cargo test --workspace`

- **Provenance & Cryptography (`nexus-core`):** Rejects `NaN`, `+Inf`, and `-Inf`; normalizes `-0.0` to `+0.0`; enforces severity-ranked aggregation (`UnavailableReason`); verifies RFC 8439 ChaCha20-Poly1305, X25519, HKDF-SHA256, MCP user-path redaction, and 7 `.nexusskin` security validators.
- **Collector Parsers & Live Host Telemetry (`nexus-collectors-{macos,linux,windows}`):** Verifies `libIOReport` DVFS and residency decoding, macOS `launchctl`/`lsof`/`system_profiler`/`diskutil`/`kmutil` parsers, Linux `/proc` and `/sys` parsers, Windows `GetSystemTimes` kernel-idle subtraction and `netstat`/`sc` parsers, and live host snapshot coherence.
- **Disk Scanner, SQLite Stores & Activity Recorder (`nexus-disk`):** Verifies streaming directory scans, WGSL hit-testing parity, 2-pass SHA-256 duplicate grouping, SQLite `SnapshotDatabase` / `DiskSnapshotStore` / `MetricsHistoryStore`, and 32 MiB `.nexustrace` preflight safety.
- **PID-Reuse-Safe Automation (`nexus-automation`):** Verifies `ActionCoordinator` double `ProcessKey` checks, `RulesEngine` staleness refusal, and crash-safe `GamingModeService` journal recovery.
- **Style Contrast, Ergonomics & UI Idle Scheduling (`nexus-ui`):**
  - Enforces `#![forbid(unsafe_code)]`.
  - Contrast & focus scope: `style_contrast_matrix_299_combinations` checks all `13 x 23 = 299` style-by-theme token combinations against WCAG 2.2 AA (`>= 4.5:1` text floor including muted text), and `solve_focus_ring_color_guarantees_3_to_1` / `toggle_thumb_clears_wcag_3_to_1_across_all_23_presets` verify `>= 3.0:1` UI component contrast. These tests verify computed color tokens and layout metrics (`14 px` body, `12 px` caption, `24 px` compact row targets); they are not a full manual WCAG audit or screen-reader certification.
  - UI idle redraw scope: `all_13_styles_dashboard_settle_to_zero_hz_idle_and_batch_c_visuals`, `all_13_styles_settings_and_chrome_settle_to_zero_hz_idle`, and `reduced_motion_snaps_immediately_and_zero_idle_repaints` verify that no style schedules continuous `egui` repaint loops when idle. This measures UI rendering cadence only, not OS background telemetry collection or zero total CPU usage.
  - Shaders & redaction: `naga` validation of all 3 embedded WGSL shaders, all 5 `ShellArchetype`s across 18 views, and `--screenshot-redact` allowlist scrubbing.
- **Optical Glass & Reduced Transparency (`nexus-glass`):** Verifies `GlassMaterialHint::Opaque` gating and OS Reduced Transparency probes on macOS, Windows, and Linux.

---

## 2. Resource & Redraw Measurement Procedure

When measuring real-world CPU, memory, and redraw behavior for release notes or performance comparisons, record every field below so results stay reproducible:

1. **Environment:** Record OS name and exact version, CPU/GPU model, RAM size, display scale factor, power source (AC or battery), and whether OS Reduced Transparency or Reduced Motion is enabled.
2. **Build:** Build the release binary (`cargo build --release -p nexus-ui --bin nexus-monitor`) and record the Git commit SHA and `rustc --version`.
3. **Configuration:** Launch with an isolated preferences file (`NEXUS_PREFS_PATH=/tmp/nexus-bench-prefs.json`), recording the active style, color theme, NexusGlass state (off by default), and telemetry sampling interval (`update_interval_ms`, default `500 ms`).
4. **Window state and duration:** Measure each state separately for at least 60 seconds after a 15-second warm-up:
   - Active focused window on **Dashboard**
   - Unfocused visible window
   - Minimized or hidden window
5. **Metrics to capture:**
   - Process CPU % (average and peak via OS profiler such as `ps`, `top`, `Activity Monitor`, Windows Performance Monitor, or `pidstat`)
   - Resident memory (RSS / Working Set in MiB)
   - UI redraw rate (frames per second rendered by `wgpu`/`egui`, distinct from the background collector sampling interval)

Publish performance figures only when backed by a recorded run following this procedure.

---

## 3. CLI & Headless TUI Verification

Run non-interactive CLI subcommands and the headless `ratatui` `TestBackend` harness:

```bash
cargo run --release -p nexus-cli --bin nexus -- status
cargo run --release -p nexus-cli --bin nexus -- processes -n 10
cargo run --release -p nexus-cli --bin nexus -- services
cargo run --release -p nexus-cli --bin nexus -- startup
cargo run --release -p nexus-cli --bin nexus -- connections
cargo run --release -p nexus-cli --bin nexus -- disk scan . --max-depth 3
cargo run --release -p nexus-cli --bin nexus -- health
cargo run --release -p nexus-cli --bin nexus -- benchmark --suite cpu --duration-secs 1.0
cargo run --release -p nexus-cli --bin nexus -- doctor
cargo run --release -p nexus-cli --bin nexus -- tui --frames 5
```

---

## 4. Automated GUI & Pop-Out Screenshot Harness (`nexus-monitor` / `nexus-gui`)

The desktop binary includes built-in visual verification and privacy-redaction flags (`--no-single-instance`, `--screenshot-redact`, `--style <slug>`, `--view <slug>`, `--popout-skin <id>`, `--preset <id>`, `--window-size <WxH>`, `--screenshot-out <path.png>`, and `--auto-exit-ms <ms>`). Set `NEXUS_PREFS_PATH` to a scratch path under `/tmp/` so local user preferences stay untouched:

```bash
# Capture all 13 visual styles on the unified DashboardBlueprint
for style in macos27 windows11 kdeplasma68 nexusmodern \
             windows7 windowsvista minimalist retro steamos jarvis anime sakura steampunk; do
  NEXUS_PREFS_PATH=/tmp/nexus-test-prefs.json \
  ./target/release/nexus-monitor --no-single-instance --screenshot-redact \
    --style "$style" --view dashboard \
    --screenshot-out "/tmp/nexus_style_${style}.png" \
    --auto-exit-ms 3500
done

# Capture core and updated views (legacy aliases such as wireless, apple-silicon,
# power-and-freq, flight-recorder, and honesty remain permanently supported)
for view in dashboard performance processes services startup connections network-radar \
            disk-space sensors power system-info users installed-apps \
            drivers activity-recorder benchmarks settings data-accuracy; do
  NEXUS_PREFS_PATH=/tmp/nexus-test-prefs.json \
  ./target/release/nexus-monitor --no-single-instance --screenshot-redact \
    --style macos27 --view "$view" \
    --screenshot-out "/tmp/nexus_${view}.png" \
    --auto-exit-ms 4000
done

# Capture the independent native .nexusskin desktop pop-out window
NEXUS_PREFS_PATH=/tmp/nexus-test-prefs.json \
./target/release/nexus-monitor --no-single-instance --screenshot-redact \
  --popout-skin winamp \
  --screenshot-out "/tmp/nexus_popout_winamp.png" \
  --auto-exit-ms 3500
```

### Headless Linux Xvfb + Software Vulkan (Lavapipe)

On a headless Linux host with `xvfb` and `mesa-vulkan-drivers` installed:

```bash
xvfb-run -a -s "-screen 0 1280x820x24" \
  ./target/release/nexus-monitor --no-single-instance --screenshot-redact \
  --style kdeplasma68 --view dashboard \
  --screenshot-out /tmp/linux_dashboard.png \
  --auto-exit-ms 3500
```
