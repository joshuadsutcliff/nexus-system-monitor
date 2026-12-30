# Testing & Verification Guide (`nexus-system-monitor`)

This document covers unit testing, static analysis, cross-target checks, CLI verification, headless TUI testing, and privacy-redacted GUI screenshot verification across **macOS**, **Linux**, and **Windows**.

---

## 1. Automated Test Suite & Static Gates

Run formatting, zero-warning Clippy, Windows cross-target `nexus-glass` lint, and the full 10-crate workspace test suite (`539` passing tests):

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
- **13-Style Kit, WCAG 2.2 AA & 0 Hz Idle (`nexus-ui`):** Verifies `#![forbid(unsafe_code)]`, all `299` (`13 x 23`) style-by-theme WCAG 2.2 AA contrast combinations (`>= 4.5:1` muted floor), `14 px` body / `12 px` caption / `24 px` compact row ergonomics floors, all 5 `ShellArchetype`s across 18 views, 0 Hz idle settling across all 13 styles, `naga` validation of all 3 embedded WGSL shaders, and `--screenshot-redact` allowlist scrubbing.
- **Optical Glass & Reduced Transparency (`nexus-glass`):** Verifies `GlassMaterialHint::Opaque` gating and OS Reduced Transparency probes on macOS, Windows, and Linux.

---

## 2. CLI & Headless TUI Verification

Run all non-interactive CLI subcommands and the headless `ratatui` `TestBackend` harness:

```bash
cargo run --release -p nexus-cli --bin nexus -- status
cargo run --release -p nexus-cli --bin nexus -- processes -n 10
cargo run --release -p nexus-cli --bin nexus -- services
cargo run --release -p nexus-cli --bin nexus -- startup
cargo run --release -p nexus-cli --bin nexus -- connections
cargo run --release -p nexus-cli --bin nexus -- disk-usage --path . --max-depth 3
cargo run --release -p nexus-cli --bin nexus -- health
cargo run --release -p nexus-cli --bin nexus -- benchmark --suite cpu --duration-secs 1.0
cargo run --release -p nexus-cli --bin nexus -- doctor
cargo run --release -p nexus-cli --bin nexus -- dashboard --frames 5
```

---

## 3. Automated GUI & Pop-Out Screenshot Harness (`nexus-gui` / `nexus-monitor`)

The desktop binary includes built-in visual verification and privacy-redaction flags (`--no-single-instance`, `--screenshot-redact`, `--style <slug>`, `--view <slug>`, `--popout-skin <id>`, `--preset <id>`, `--window-size <WxH>`, `--screenshot-out <path.png>`, and `--auto-exit-ms <ms>`). Set `NEXUS_PREFS_PATH` to a scratch path under `/tmp/` so local user preferences stay untouched:

```bash
# Capture all 13 visual styles on the unified DashboardBlueprint
for style in macos27 windows11 kdeplasma68 nexusmodern \
             windows7 windowsvista minimalist retro steamos jarvis anime sakura steampunk; do
  NEXUS_PREFS_PATH=/tmp/nexus-test-prefs.json \
  ./target/release/nexus-gui --no-single-instance --screenshot-redact \
    --style "$style" --view dashboard \
    --screenshot-out "/tmp/nexus_style_${style}.png" \
    --auto-exit-ms 3500
done

# Capture core and redesigned views (legacy aliases such as wireless, apple-silicon,
# power-and-freq, flight-recorder, and honesty remain permanently supported)
for view in dashboard performance processes services startup connections network-radar \
            disk-space sensors power system-info users installed-apps \
            drivers activity-recorder benchmarks settings data-accuracy; do
  NEXUS_PREFS_PATH=/tmp/nexus-test-prefs.json \
  ./target/release/nexus-gui --no-single-instance --screenshot-redact \
    --style macos27 --view "$view" \
    --screenshot-out "/tmp/nexus_${view}.png" \
    --auto-exit-ms 4000
done

# Capture the independent native .nexusskin desktop pop-out window
NEXUS_PREFS_PATH=/tmp/nexus-test-prefs.json \
./target/release/nexus-gui --no-single-instance --screenshot-redact \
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
