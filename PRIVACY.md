# Nexus System Monitor Privacy Policy

Nexus System Monitor is a local-first system monitor. It collects no usage analytics, requires no account, and sends no automatic crash reports.

## Local Data

- CPU, GPU, NPU/ANE, memory, disk, network, process, service, and sensor metrics are read locally from OS APIs and stored only on your machine.
- Preferences (`preferences.json`), custom pages (`pages/`), telemetry history (`telemetry.db`), diagnostic logs, and crash records remain in OS-native local application storage and are never uploaded automatically.

## Network and Local Interface Activity

The table below lists every network request, local listener, loopback probe, and local IPC interface in Nexus, along with its default state, trigger, and destination.

| Feature | Default | Trigger | Destination or Bind Address | How to Disable or Control |
| :--- | :--- | :--- | :--- | :--- |
| **Automatic update checks** (`nexus-update`) | **On** (desktop app) | On launch, at most once every 24 hours (`auto_check: true`), or when clicking **Check for Updates...** | `GET https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest/download/latest.json` and `latest.json.minisig` (plus release archive download only if you approve an update) | Turn off automatic update checks in **Settings > Remote & Updates** |
| **Internet benchmark** | Manual | Only when you run the Internet suite in **Benchmarks** or `nexus benchmark --suite internet` / `all` | `https://speed.cloudflare.com/__down?bytes=25000000` and `https://speed.cloudflare.com/__up` | Do not run the Internet benchmark suite |
| **LAN discovery** (Network Radar) | Manual / view-triggered | Runs when you open the **Network Radar** view, click **Rescan**, or run `nexus wireless` | Local subnet hosts only (TCP connect probes and local ARP/interface lookup) | Do not open Network Radar or run `nexus wireless`; use `nexus wireless --wifi-only` in CLI |
| **Windows loopback sensor bridges** | Off (`false`) | Only when enabled in **Settings > Remote & Updates** on Windows | HWiNFO64 local shared memory (`Global\HWiNFO_SENS_SM2`) or LibreHardwareMonitor loopback HTTP (`http://127.0.0.1:8085/data.json`; non-loopback URLs are rejected) | Leave both bridges disabled in Settings |
| **Automation alert webhooks** (`nexus-automation`) | Off (`None`) | Only when a user-configured threshold alert fires | User-configured `http://` or `https://` URL (JSON POST) | Clear the webhook URL or disable automation in **Settings > Automation & Alerts** |
| **Prometheus metrics exporter** | Off | Only when started via `nexus prometheus` | Local HTTP listener on `127.0.0.1:9182` by default (custom `--bind` address optional) | Do not run `nexus prometheus` |
| **Companion remote server** | Off | Only when started in Settings or via `nexus remote` | Encrypted TCP listener on `0.0.0.0:51843` (ChaCha20-Poly1305 AEAD, X25519 + HKDF-SHA256) with optional Bonjour/mDNS advertisement (`_nexus-remote._tcp`, disable with `--no-bonjour`) | Leave remote monitoring off in Settings and do not run `nexus remote` |
| **Local AI access (MCP)** | Manual CLI launch (`ai_mcp_enabled: false` only hides the Settings config snippet) | Only when invoked via `nexus --mcp` or `nexus mcp` | Local standard input/output (stdio JSON-RPC 2.0) only; opens no network ports; read-only 8 tools with automatic redaction of hostnames, home paths, service binary paths, and socket endpoints | Do not launch `nexus --mcp` or configure an MCP client to run it (the Settings **AI Access** toggle only shows or hides the setup JSON snippet) |

## Screenshot Privacy Mode

Running the desktop binary with `--screenshot-redact` (or `NEXUS_SCREENSHOT_REDACT=1`) scrubs hostnames, local IPs (replaced with RFC 5737 `192.0.2.x`), usernames, home paths, Wi-Fi/LAN tables, and non-system process, app, and service names for safe public captures without changing normal monitoring behavior.
