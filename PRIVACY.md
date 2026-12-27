# Nexus System Monitor Privacy Contract

Nexus System Monitor is a local-first system monitor. It collects zero silent analytics, zero usage telemetry, and zero automatic crash uploads.

## Default Mode (Local-Only)
- All CPU, GPU, NPU/ANE, memory, disk, network, process, and sensor telemetry is read locally from OS APIs and never transmitted off the machine.
- Settings, custom presets, and history remain in OS-native local application storage.

## Optional Network Features
Outbound or listening network activity occurs only when enabled by the user:
- **Update checks (`nexus-update`):** Fetches signed release metadata from `https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest/download/latest.json` and verifies downloads with `minisign` (Ed25519) against the embedded public key before applying. Opt-out: disable automatic update checks in Settings.
- **Automation alert webhooks (`nexus-automation`):** Sends JSON POST requests only to user-configured `http://` or `https://` webhook URLs when an alert rule fires. Off by default. Opt-out: remove or disable webhook actions in automation rules.
- **Prometheus metrics and remote monitoring (`nexus-core`):** Optional local metrics endpoint (default `http://localhost:9182/metrics`) and optional remote monitoring TCP listener (`0.0.0.0`, with optional Bonjour/mDNS advertisement via `dns-sd`). Off by default. Opt-out: leave Prometheus export and remote monitoring disabled in Settings.
- **Local network and loopback probes:** User-initiated LAN discovery probes local-subnet hosts only, and Windows sensor builds may query a local loopback LibreHardwareMonitor HTTP endpoint (`127.0.0.1`).

## Diagnostics
- Diagnostic logs and crash records remain local on disk and are never uploaded automatically.
