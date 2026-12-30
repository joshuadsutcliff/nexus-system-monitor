# Security Policy

## Supported Versions

Security fixes target the latest minor release on `main` (currently `0.15.x`).

## Reporting a Vulnerability

Please do not open a public GitHub issue for security vulnerabilities.

Report security issues privately via GitHub Security Advisories on this repository:
`https://github.com/joshuadsutcliff/nexus-system-monitor/security/advisories/new`

Include:
- Affected OS, architecture, and Nexus version.
- Steps to reproduce or proof of concept.
- Potential impact (for example, privilege escalation, process identity mismatch, or remote companion server exposure).

You will receive an acknowledgment within 72 hours.

## Security Architecture Summary

- **Memory safety boundary:** `nexus-ui`, `nexus-core`, `nexus-disk`, `nexus-automation`, and `nexus-cli` enforce `#![forbid(unsafe_code)]`. Platform FFI stays quarantined inside `nexus-glass` and `nexus-collectors-{macos,windows,linux}`.
- **Zero bundled kernel drivers:** Nexus ships no `.sys` or `.kext` kernel drivers.
- **Process identity verification (`ProcessKey`):** Before signaling, throttling, changing priority/affinity, or terminating a process, Nexus verifies `(pid, creation_token_us, uid)` twice against the OS kernel to prevent recycled-PID races. Critical OS processes are blocked by `check_critical_process_for_os`.
- **Windows DLL-hijack mitigation:** Windows MSVC GUI and CLI binaries link with `/DEPENDENTLOADFLAG:0x800` so dependent system DLLs load only from `System32`.
- **Single-instance IPC isolation:** Windows IPC uses a per-user Named Pipe (`\\.\pipe\NexusSystemMonitor.<sid>`) protected by a current-user SID SDDL DACL and `PIPE_REJECT_REMOTE_CLIENTS`. macOS and Linux bind Unix domain sockets with `0600` permissions.
- **Signed in-app updates:** `nexus-update` verifies `latest.json` and downloaded update archives against an embedded Ed25519 minisign public key before replacing files. Portable updates touch only entries listed in the shipped manifest. See [docs/signing-setup.md](docs/signing-setup.md).
- **Encrypted companion remote:** When explicitly enabled, the companion remote server authenticates and seals telemetry using X25519 key exchange, HKDF-SHA256, and ChaCha20-Poly1305 AEAD over `_nexus-remote._tcp` (port `51843`).
- **Read-only local MCP server:** `nexus --mcp` runs over local stdio with no network listener, exposes 8 read-only tools, and redacts hostnames, home directories, binary paths, accounts, and socket endpoints.

For full crate boundaries and design notes, see [docs/architecture/README.md](docs/architecture/README.md).
