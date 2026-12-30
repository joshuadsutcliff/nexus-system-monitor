//! Screenshot privacy redaction helpers (`--screenshot-redact` / `NEXUS_SCREENSHOT_REDACT=1`).
//!
//! Pure, deterministic scrubbing applied strictly when screenshot redaction mode is active.
//! Uses a strict allowlist for processes, services, apps, and drivers so any private tool,
//! local username, local hostname, or user-path binary is guaranteed to be masked without
//! hardcoding personal identifiers in source code.
//! Normal (non-redacted) execution never invokes these helpers.
#![forbid(unsafe_code)]

use crate::process_details::ProcessDetails;
use compact_str::CompactString;
use nexus_collectors_macos::system_ops::StorageInspectorEntry;
use nexus_core::{
    DriverEntry, DriverScope, InstalledAppEntry, LanHostEntry, LanPortEntry, LanRadarReport,
    Metric, MetricProvenance, MetricQuality, NetworkConnectionEntry, ServiceEntry, SourceId,
    StartupItem, SystemSnapshot, UserSessionEntry, VolumeSpaceSummary, WifiBand, WifiNetworkEntry,
    WirelessScanReport,
};
use nexus_disk::{DiskNode, DiskScanOmissions, DiskScanReport};

pub const DEMO_HOSTNAME: &str = "workstation-demo";
pub const DEMO_USER: &str = "demo";
pub const DEMO_PRIMARY_IP: &str = "192.0.2.10";
pub const DEMO_SUBNET: &str = "192.0.2.0/24";

const GENERIC_WORKSTATION_PROCS: [&str; 14] = [
    "StudioEditor",
    "CompilerDaemon",
    "BrowserRenderer",
    "TerminalHost",
    "AssetIndexer",
    "AudioEngine",
    "BuildWorker",
    "ShaderCacheWorker",
    "MediaEncoder",
    "CodeAnalyzer",
    "DesignStudio",
    "PackageManager",
    "DatabaseEngine",
    "VideoRenderer",
];

/// Standard OS and Nexus process names preserved verbatim during `--screenshot-redact`.
/// Any other process name (including private tools, editors, agents, or user-path binaries)
/// is deterministically replaced with a clean generic workstation entry.
const SAFE_PROCESS_ALLOWLIST: &[&str] = &[
    "kernel_task",
    "launchd",
    "WindowServer",
    "Finder",
    "Dock",
    "SystemUIServer",
    "ControlCenter",
    "NotificationCenter",
    "Spotlight",
    "Safari",
    "Terminal",
    "Activity Monitor",
    "loginwindow",
    "coreaudiod",
    "corebrightnessd",
    "mds",
    "mds_stores",
    "mdworker",
    "mdworker_shared",
    "cfprefsd",
    "distnoted",
    "UserEventAgent",
    "notifyd",
    "logd",
    "trustd",
    "bluetoothd",
    "airportd",
    "mDNSResponder",
    "configd",
    "fseventsd",
    "syslogd",
    "diskarbitrationd",
    "powerd",
    "thermald",
    "runningboardd",
    "locationd",
    "opendirectoryd",
    "securityd",
    "CoreServicesUIAgent",
    "nexus-monitor",
    "nexus-gui",
    "nexus",
    "Nexus System Monitor",
    "cargo",
    "rustc",
    "systemd",
    "Xorg",
    "explorer.exe",
    "dwm.exe",
    "svchost.exe",
];

fn is_safe_process_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return false;
    }
    SAFE_PROCESS_ALLOWLIST
        .iter()
        .any(|allowed| trimmed.eq_ignore_ascii_case(allowed))
}

fn current_os_username() -> Option<String> {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "root" && s != DEMO_USER)
}

/// Replaces OS home directory prefixes (`/Users/<name>`, `/home/<name>`, `<drive>:\Users\<name>`)
/// with `/Users/demo` / `/home/demo` / `C:\Users\demo`, and masks optional live hostname/username.
pub fn redact_demo_paths_with_host(input: &str, live_hostname: Option<&str>) -> String {
    if input.is_empty() {
        return String::new();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if i + 9 <= bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'\\' | b'/')
            && bytes[i + 3..i + 8].eq_ignore_ascii_case(b"users")
            && matches!(bytes[i + 8], b'\\' | b'/')
        {
            let seg_start = i + 9;
            let seg_end = scan_segment_end(input, seg_start);
            if seg_end > seg_start {
                let sep = bytes[i + 2] as char;
                out.push('C');
                out.push(':');
                out.push(sep);
                out.push_str("Users");
                out.push(sep);
                out.push_str(DEMO_USER);
                i = seg_end;
                continue;
            }
        }

        if input[i..].starts_with("/Users/") {
            let seg_start = i + 7;
            let seg_end = scan_segment_end(input, seg_start);
            if seg_end > seg_start {
                out.push_str("/Users/");
                out.push_str(DEMO_USER);
                i = seg_end;
                continue;
            }
        } else if input[i..].starts_with("/home/") {
            let seg_start = i + 6;
            let seg_end = scan_segment_end(input, seg_start);
            if seg_end > seg_start {
                out.push_str("/home/");
                out.push_str(DEMO_USER);
                i = seg_end;
                continue;
            }
        }

        let ch = input[i..].chars().next().expect("valid UTF-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }

    if let Some(host) = live_hostname
        .map(str::trim)
        .filter(|h| h.len() >= 3 && !h.eq_ignore_ascii_case(DEMO_HOSTNAME))
    {
        out = replace_case_insensitive_token(&out, &host.to_ascii_lowercase(), DEMO_HOSTNAME);
    }
    if let Some(user) = current_os_username() {
        out = replace_word_case_insensitive(&out, &user, DEMO_USER);
    }
    out
}

/// Convenience wrapper replacing OS home directory prefixes and current OS username.
pub fn redact_demo_paths(input: &str) -> String {
    redact_demo_paths_with_host(input, None)
}

fn scan_segment_end(input: &str, start: usize) -> usize {
    let mut end = start;
    for (offset, ch) in input[start..].char_indices() {
        if matches!(
            ch,
            '/' | '\\' | ' ' | '\t' | '\n' | '\r' | '"' | '\'' | ':' | ',' | ')' | ']' | '}' | ';'
        ) {
            break;
        }
        end = start + offset + ch.len_utf8();
    }
    end
}

fn replace_case_insensitive_token(input: &str, needle_lower: &str, replacement: &str) -> String {
    let lower = input.to_ascii_lowercase();
    if needle_lower.is_empty() || !lower.contains(needle_lower) {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let nlen = needle_lower.len();
    while let Some(pos) = lower[cursor..].find(needle_lower) {
        let abs = cursor + pos;
        out.push_str(&input[cursor..abs]);
        out.push_str(replacement);
        cursor = abs + nlen;
    }
    out.push_str(&input[cursor..]);
    out
}

fn replace_word_case_insensitive(input: &str, needle: &str, replacement: &str) -> String {
    let needle_lower = needle.to_ascii_lowercase();
    if needle_lower.is_empty() {
        return input.to_string();
    }
    let lower = input.to_ascii_lowercase();
    if !lower.contains(&needle_lower) {
        return input.to_string();
    }
    let bytes = lower.as_bytes();
    let nlen = needle_lower.len();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(pos) = lower[cursor..].find(&needle_lower) {
        let abs = cursor + pos;
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let after_idx = abs + nlen;
        let after_ok = after_idx == bytes.len() || !bytes[after_idx].is_ascii_alphanumeric();
        out.push_str(&input[cursor..abs]);
        if before_ok && after_ok {
            out.push_str(replacement);
        } else {
            out.push_str(&input[abs..after_idx]);
        }
        cursor = after_idx;
    }
    out.push_str(&input[cursor..]);
    out
}

/// Scrubs a single process name for redacted screenshots while keeping allowlisted OS/Nexus
/// process names intact.
pub fn sanitize_process_name(name: &str, pid: i32) -> CompactString {
    if is_safe_process_name(name) {
        CompactString::from(name.trim())
    } else {
        let idx = (pid.unsigned_abs() as usize) % GENERIC_WORKSTATION_PROCS.len();
        CompactString::const_new(GENERIC_WORKSTATION_PROCS[idx])
    }
}

/// Scrubs all process names inside a live `SystemSnapshot` for screenshot capture.
pub fn sanitize_snapshot(snap: &mut SystemSnapshot) {
    for p in &mut snap.processes {
        p.name = sanitize_process_name(p.name.as_str(), p.key.pid);
    }
    for p in &mut snap.exited_processes {
        p.name = sanitize_process_name(p.name.as_str(), p.key.pid);
    }
}

/// Maps non-loopback / private IP addresses to RFC 5737 test documentation ranges.
pub fn sanitize_ip(ip: &str, idx: usize, remote: bool) -> CompactString {
    let trimmed = ip.trim();
    if trimmed.is_empty()
        || trimmed == "*"
        || trimmed == "0.0.0.0"
        || trimmed == "::"
        || trimmed == "127.0.0.1"
        || trimmed == "::1"
    {
        return CompactString::from(trimmed);
    }
    if remote {
        let host = 10 + (idx % 200);
        CompactString::from(format!("198.51.100.{host}"))
    } else {
        CompactString::const_new(DEMO_PRIMARY_IP)
    }
}

fn is_safe_system_service(svc: &ServiceEntry) -> bool {
    let name = svc.name.as_str();
    name.starts_with("com.apple.")
        || name.starts_with("systemd-")
        || name.starts_with("com.joshsutcliff.nexusmonitor")
        || svc.binary_path.starts_with("/System/")
        || svc.binary_path.starts_with("/usr/libexec/")
        || svc.binary_path.starts_with("/usr/sbin/")
}

/// Scrubs services list to standard OS/Nexus services with redacted paths and accounts.
pub fn sanitize_services(services: &mut Vec<ServiceEntry>) {
    services.retain(is_safe_system_service);
    for s in services.iter_mut() {
        s.binary_path = CompactString::from(redact_demo_paths(s.binary_path.as_str()));
        s.description = CompactString::from(redact_demo_paths(s.description.as_str()));
        if !s.user_account.is_empty()
            && !matches!(
                s.user_account.as_str(),
                "root" | "SYSTEM" | "LocalService" | "NetworkService"
            )
            && !s.user_account.starts_with('_')
        {
            s.user_account = CompactString::const_new(DEMO_USER);
        }
    }
}

fn is_safe_startup_item(item: &StartupItem) -> bool {
    item.name.starts_with("com.apple.")
        || item.name.starts_with("com.joshsutcliff.nexusmonitor")
        || item.command.starts_with("/System/")
        || item.command.starts_with("/usr/")
}

/// Scrubs startup items to standard OS/Nexus entries and normalizes paths.
pub fn sanitize_startup_items(items: &mut Vec<StartupItem>) {
    items.retain(is_safe_startup_item);
    for item in items.iter_mut() {
        item.command = CompactString::from(redact_demo_paths(item.command.as_str()));
        item.location = CompactString::from(redact_demo_paths(item.location.as_str()));
        item.publisher = CompactString::from(redact_demo_paths(item.publisher.as_str()));
    }
}

/// Scrubs active sockets to RFC 5737 addresses and allowlisted/generic process names.
pub fn sanitize_connections(conns: &mut [NetworkConnectionEntry]) {
    for (idx, c) in conns.iter_mut().enumerate() {
        let pid = c.pid.unwrap_or(idx as i32);
        c.process_name = sanitize_process_name(c.process_name.as_str(), pid);
        c.local_address = sanitize_ip(c.local_address.as_str(), idx, false);
        c.remote_address = sanitize_ip(c.remote_address.as_str(), idx, true);
    }
}

/// Scrubs logged-in user sessions so real usernames and remote hostnames never appear.
pub fn sanitize_users(users: &mut [UserSessionEntry]) {
    for u in users.iter_mut() {
        if !matches!(u.username.as_str(), "root" | "_windowserver") {
            u.username = CompactString::const_new(DEMO_USER);
        }
        if !u.host.is_empty() && u.host.as_str() != "local" {
            u.host = CompactString::const_new(DEMO_HOSTNAME);
        }
    }
}

/// Scrubs installed applications to standard OS apps and Nexus, normalizing paths.
pub fn sanitize_installed_apps(apps: &mut Vec<InstalledAppEntry>) {
    apps.retain(|a| {
        a.path.starts_with("/System/Applications/")
            || a.bundle_id.starts_with("com.apple.")
            || a.bundle_id == "com.joshsutcliff.nexusmonitor"
    });
    for a in apps.iter_mut() {
        a.path = CompactString::from(redact_demo_paths(a.path.as_str()));
    }
}

/// Scrubs drivers list to standard system extensions and normalizes bundle paths.
pub fn sanitize_drivers(drivers: &mut Vec<DriverEntry>) {
    drivers.retain(|d| {
        d.scope == DriverScope::AppleSystem
            || d.name.starts_with("com.apple.")
            || d.bundle_path
                .as_deref()
                .is_some_and(|p| p.starts_with("/System/"))
    });
    for d in drivers.iter_mut() {
        if let Some(ref mut bp) = d.bundle_path {
            *bp = CompactString::from(redact_demo_paths(bp.as_str()));
        }
    }
}

/// Scrubs mounted volumes to hide personal external drive names and user paths.
pub fn sanitize_volumes(volumes: &mut [VolumeSpaceSummary]) {
    let mut external_idx = 0usize;
    for v in volumes.iter_mut() {
        let mp = redact_demo_paths(v.mount_point.as_str());
        if mp.starts_with("/Volumes/") && mp != "/Volumes/Macintosh HD" {
            external_idx += 1;
            v.mount_point = CompactString::from(format!("/Volumes/Workstation-{external_idx}"));
        } else {
            v.mount_point = CompactString::from(mp);
        }
        v.filesystem = CompactString::from(redact_demo_paths(v.filesystem.as_str()));
    }
}

/// Scrubs physical storage inspector entries for redacted screenshots.
pub fn sanitize_storage_inspector(entries: &mut [StorageInspectorEntry]) {
    let mut external_idx = 0usize;
    for e in entries.iter_mut() {
        if let Some(ref mut mp) = e.mount_point {
            let cleaned = redact_demo_paths(mp.as_str());
            if cleaned.starts_with("/Volumes/") && cleaned != "/Volumes/Macintosh HD" {
                external_idx += 1;
                *mp = CompactString::from(format!("/Volumes/Workstation-{external_idx}"));
            } else {
                *mp = CompactString::from(cleaned);
            }
        }
        if let Some(ref mut vn) = e.volume_name
            && vn.as_str() != "Macintosh HD"
            && !e.is_internal
        {
            *vn = CompactString::from("Workstation Data");
        }
    }
}

/// Scrubs a `DiskScanReport` tree and summaries so no local username or personal folder leaks.
pub fn sanitize_disk_report(report: &mut DiskScanReport) {
    report.root_path = CompactString::from(redact_demo_paths(report.root_path.as_str()));
    sanitize_disk_node(&mut report.root_node);
    for entry in &mut report.top_directories {
        entry.name = CompactString::from(redact_demo_paths(entry.name.as_str()));
        entry.full_path = CompactString::from(redact_demo_paths(entry.full_path.as_str()));
    }
    for entry in &mut report.largest_files {
        entry.name = CompactString::from(redact_demo_paths(entry.name.as_str()));
        entry.full_path = CompactString::from(redact_demo_paths(entry.full_path.as_str()));
    }
}

fn sanitize_disk_node(node: &mut DiskNode) {
    node.name = CompactString::from(redact_demo_paths(node.name.as_str()));
    node.full_path = CompactString::from(redact_demo_paths(node.full_path.as_str()));
    for child in &mut node.children {
        sanitize_disk_node(child);
    }
}

/// Scrubs omitted scan paths in `DiskScanOmissions`.
pub fn sanitize_disk_omissions(omissions: &mut DiskScanOmissions) {
    for p in &mut omissions.sample_omitted_paths {
        let s = p.display().to_string();
        *p = std::path::PathBuf::from(redact_demo_paths(&s));
    }
}

/// Synthesizes clean redacted process details without spawning `ps`.
pub fn redacted_process_details(name: &str) -> ProcessDetails {
    let clean = sanitize_process_name(name, 1);
    ProcessDetails {
        user: Some(DEMO_USER.to_string()),
        started: Some("Mon Dec 28 09:00:00 2026".to_string()),
        command: Some(format!("/Applications/{clean}.app/Contents/MacOS/{clean}")),
        open_files: None,
        ended: false,
    }
}

fn demo_prov() -> MetricProvenance {
    MetricProvenance {
        source: SourceId(1),
        unit_tag: None,
        sampled_at_ns: 1_000_000_000,
        window_ns: 1_000_000_000,
        quality: MetricQuality::Authoritative,
        contributed_by_stale: false,
    }
}

/// Deterministic, privacy-safe Wi-Fi spectrum report for `--screenshot-redact`.
pub fn demo_wifi_report() -> WirelessScanReport {
    let prov = demo_prov();
    WirelessScanReport {
        interface: CompactString::const_new("en0"),
        connected_ssid: Some(CompactString::const_new("Studio-5G")),
        networks: vec![
            WifiNetworkEntry {
                ssid: CompactString::const_new("Studio-5G"),
                bssid: Some(CompactString::const_new("02:00:00:00:00:21")),
                rssi_dbm: Metric::measured(-48.0, prov),
                noise_dbm: Metric::measured(-92.0, prov),
                snr_db: Metric::measured(44.0, prov),
                channel: 36,
                channel_width_mhz: Some(80),
                band: WifiBand::Band5GHz,
                phy_mode: CompactString::const_new("802.11ax"),
                security: CompactString::const_new("WPA3 Personal"),
                is_connected: true,
                redacted: false,
            },
            WifiNetworkEntry {
                ssid: CompactString::const_new("Workstation-6E"),
                bssid: Some(CompactString::const_new("02:00:00:00:00:22")),
                rssi_dbm: Metric::measured(-55.0, prov),
                noise_dbm: Metric::measured(-94.0, prov),
                snr_db: Metric::measured(39.0, prov),
                channel: 133,
                channel_width_mhz: Some(160),
                band: WifiBand::Band6GHz,
                phy_mode: CompactString::const_new("802.11ax"),
                security: CompactString::const_new("WPA3 Personal"),
                is_connected: false,
                redacted: false,
            },
            WifiNetworkEntry {
                ssid: CompactString::const_new("Lab-IoT-2G"),
                bssid: Some(CompactString::const_new("02:00:00:00:00:23")),
                rssi_dbm: Metric::measured(-67.0, prov),
                noise_dbm: Metric::measured(-91.0, prov),
                snr_db: Metric::measured(24.0, prov),
                channel: 6,
                channel_width_mhz: Some(20),
                band: WifiBand::Band2_4GHz,
                phy_mode: CompactString::const_new("802.11n"),
                security: CompactString::const_new("WPA2 Personal"),
                is_connected: false,
                redacted: false,
            },
        ],
        notes: CompactString::const_new("Redacted demo wireless spectrum"),
    }
}

/// Deterministic, RFC 5737 LAN radar report for `--screenshot-redact`.
pub fn demo_lan_report() -> LanRadarReport {
    let prov = demo_prov();
    let mk_port = |port: u16, service: &'static str| LanPortEntry {
        port,
        protocol: CompactString::const_new("tcp"),
        state: CompactString::const_new("open"),
        service: CompactString::const_new(service),
        version: CompactString::new(""),
    };
    LanRadarReport {
        subnet: CompactString::const_new(DEMO_SUBNET),
        scanner_backend: CompactString::const_new("native-probe"),
        elapsed_ms: 18,
        hosts: vec![
            LanHostEntry {
                ip: CompactString::const_new("192.0.2.1"),
                hostname: CompactString::const_new("gateway.local"),
                mac: Some(CompactString::const_new("02:00:00:00:00:01")),
                vendor: Some(CompactString::const_new("Network Gateway")),
                latency_ms: Metric::measured(0.6, prov),
                open_ports: vec![mk_port(53, "dns"), mk_port(443, "https")],
                os_guess: Some(CompactString::const_new("Router OS")),
            },
            LanHostEntry {
                ip: CompactString::const_new("192.0.2.35"),
                hostname: CompactString::const_new("ap-studio.local"),
                mac: Some(CompactString::const_new("02:00:00:00:00:23")),
                vendor: Some(CompactString::const_new("Wireless AP")),
                latency_ms: Metric::measured(9.4, prov),
                open_ports: vec![mk_port(443, "https")],
                os_guess: None,
            },
            LanHostEntry {
                ip: CompactString::const_new("192.0.2.20"),
                hostname: CompactString::const_new("nas-demo.local"),
                mac: Some(CompactString::const_new("02:00:00:00:00:14")),
                vendor: Some(CompactString::const_new("Storage Appliance")),
                latency_ms: Metric::measured(2.8, prov),
                open_ports: vec![mk_port(445, "smb"), mk_port(2049, "nfs")],
                os_guess: Some(CompactString::const_new("Linux")),
            },
            LanHostEntry {
                ip: CompactString::const_new("192.0.2.52"),
                hostname: CompactString::const_new("build-node.local"),
                mac: Some(CompactString::const_new("02:00:00:00:00:34")),
                vendor: Some(CompactString::const_new("Compute Node")),
                latency_ms: Metric::measured(28.5, prov),
                open_ports: vec![mk_port(22, "ssh"), mk_port(9182, "metrics")],
                os_guess: Some(CompactString::const_new("Linux")),
            },
            LanHostEntry {
                ip: CompactString::const_new(DEMO_PRIMARY_IP),
                hostname: CompactString::const_new("workstation-demo.local"),
                mac: Some(CompactString::const_new("02:00:00:00:00:0a")),
                vendor: Some(CompactString::const_new("Apple Workstation")),
                latency_ms: Metric::measured(1.4, prov),
                open_ports: vec![mk_port(22, "ssh")],
                os_guess: Some(CompactString::const_new("macOS")),
            },
        ],
        notes: CompactString::const_new("Redacted RFC 5737 demo subnet"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::{
        ConnectionProtocol, ProcessKey, ProcessSnapshot, ServiceStartType, ServiceState,
        StartupItemType, TcpState,
    };

    #[test]
    fn screenshot_redact_scrubs_personal_processes_usernames_hostnames_and_paths() {
        assert_eq!(
            redact_demo_paths("/Users/alice/Projects/note.md"),
            "/Users/demo/Projects/note.md"
        );
        assert_eq!(
            redact_demo_paths("/home/bob/.config/nexus"),
            "/home/demo/.config/nexus"
        );
        assert_eq!(
            redact_demo_paths(r"C:\Users\carol\AppData\Local\Nexus"),
            r"C:\Users\demo\AppData\Local\Nexus"
        );
        assert_eq!(
            redact_demo_paths_with_host("Host office-box.local", Some("office-box")),
            "Host workstation-demo.local"
        );

        let prov = demo_prov();
        let mut snap = SystemSnapshot::new_empty(1, 100);
        for (pid, name) in [
            (101, "private-agent-daemon"),
            (102, "NotesApp Helper (Renderer)"),
            (103, "custom-chat-client"),
            (104, "/Users/alice/bin/custom-tool"),
            (105, "WindowServer"),
            (106, "nexus-monitor"),
        ] {
            snap.processes.push(ProcessSnapshot {
                key: ProcessKey {
                    pid,
                    creation_token_us: 1,
                    uid: Some(501),
                },
                ppid: 1,
                name: CompactString::from(name),
                cpu_percent: Metric::measured(1.0, prov),
                phys_footprint_bytes: Metric::measured(1024.0, prov),
                resident_bytes: Metric::measured(1024.0, prov),
                disk_read_bytes: Metric::measured(0.0, prov),
                disk_write_bytes: Metric::measured(0.0, prov),
                exited_at_ns: None,
            });
        }
        sanitize_snapshot(&mut snap);
        for p in &snap.processes[..4] {
            assert!(
                GENERIC_WORKSTATION_PROCS.contains(&p.name.as_str()),
                "non-allowlisted process must map to generic entry, got {}",
                p.name
            );
            assert!(!p.name.contains("/Users/alice"));
        }
        assert_eq!(snap.processes[4].name.as_str(), "WindowServer");
        assert_eq!(snap.processes[5].name.as_str(), "nexus-monitor");

        let mut users = vec![
            UserSessionEntry {
                username: CompactString::from("alice"),
                tty: CompactString::from("console"),
                host: CompactString::from("private-host.lan"),
                login_time: CompactString::from("09:00"),
                state: CompactString::from("active"),
                pid: Some(10),
            },
            UserSessionEntry {
                username: CompactString::from("root"),
                tty: CompactString::from("ttys000"),
                host: CompactString::from("local"),
                login_time: CompactString::from("09:00"),
                state: CompactString::from("active"),
                pid: Some(1),
            },
        ];
        sanitize_users(&mut users);
        assert_eq!(users[0].username.as_str(), DEMO_USER);
        assert_eq!(users[0].host.as_str(), DEMO_HOSTNAME);
        assert_eq!(users[1].username.as_str(), "root");
        assert_eq!(users[1].host.as_str(), "local");

        let mut services = vec![
            ServiceEntry {
                name: CompactString::from("com.private.user.agent"),
                display_name: CompactString::from("Private Agent"),
                description: CompactString::new(""),
                state: ServiceState::Running,
                start_type: ServiceStartType::Automatic,
                pid: Some(200),
                binary_path: CompactString::from("/Users/alice/.local/bin/agent"),
                user_account: CompactString::from("alice"),
            },
            ServiceEntry {
                name: CompactString::from("com.apple.WindowServer"),
                display_name: CompactString::from("WindowServer"),
                description: CompactString::new(""),
                state: ServiceState::Running,
                start_type: ServiceStartType::Automatic,
                pid: Some(100),
                binary_path: CompactString::from("/Users/alice/bin/helper"),
                user_account: CompactString::from("alice"),
            },
        ];
        sanitize_services(&mut services);
        assert_eq!(services.len(), 1);
        assert_eq!(services[0].name.as_str(), "com.apple.WindowServer");
        assert_eq!(services[0].binary_path.as_str(), "/Users/demo/bin/helper");
        assert_eq!(services[0].user_account.as_str(), DEMO_USER);

        let mut startup = vec![
            StartupItem {
                name: CompactString::from("com.private.notes.sync"),
                command: CompactString::from("/Applications/PrivateNotes.app"),
                publisher: CompactString::new(""),
                location: CompactString::from("/Users/alice/Library/LaunchAgents/private.plist"),
                is_enabled: true,
                run_at_load: true,
                item_type: StartupItemType::LaunchAgent,
                user_writable: true,
            },
            StartupItem {
                name: CompactString::from("com.apple.system.agent"),
                command: CompactString::from("/Users/alice/bin/studio"),
                publisher: CompactString::from("System"),
                location: CompactString::from("/Users/alice/Library/LaunchAgents/sys.plist"),
                is_enabled: true,
                run_at_load: true,
                item_type: StartupItemType::LaunchAgent,
                user_writable: false,
            },
        ];
        sanitize_startup_items(&mut startup);
        assert_eq!(startup.len(), 1);
        assert_eq!(startup[0].command.as_str(), "/Users/demo/bin/studio");

        let mut conns = vec![NetworkConnectionEntry {
            protocol: ConnectionProtocol::Tcp4,
            local_address: CompactString::from("192.168.1.42"),
            local_port: 54321,
            remote_address: CompactString::from("10.0.0.5"),
            remote_port: 443,
            state: TcpState::Established,
            pid: Some(101),
            process_key: None,
            process_name: CompactString::from("private-agent"),
            rx_bytes: Some(100),
            tx_bytes: Some(50),
        }];
        sanitize_connections(&mut conns);
        assert_eq!(conns[0].local_address.as_str(), DEMO_PRIMARY_IP);
        assert!(conns[0].remote_address.starts_with("198.51.100."));
        assert!(GENERIC_WORKSTATION_PROCS.contains(&conns[0].process_name.as_str()));

        let wifi = demo_wifi_report();
        assert_eq!(wifi.connected_ssid.as_deref(), Some("Studio-5G"));
        assert!(!wifi.networks.is_empty());

        let lan = demo_lan_report();
        assert_eq!(lan.subnet.as_str(), DEMO_SUBNET);
        assert!(lan.hosts.iter().all(|h| h.ip.starts_with("192.0.2.")));
        assert!(
            lan.hosts
                .iter()
                .all(|h| h.mac.as_deref().is_some_and(|m| m.starts_with("02:00:00:")))
        );

        let det = redacted_process_details("private-agent");
        assert_eq!(det.user.as_deref(), Some(DEMO_USER));
        assert!(
            !det.command
                .as_deref()
                .unwrap_or("")
                .contains("private-agent")
        );
    }
}
