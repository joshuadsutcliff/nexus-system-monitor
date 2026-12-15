use crate::{
    DiskSnapshot, HostPlatform, Metric, MetricReading, NetworkConnectionEntry, ProcessSnapshot,
    ServiceEntry, StartupItem, SystemSnapshot, VolumeSpaceSummary,
};
use serde::{Deserialize, Serialize};

/// Redacts local OS user home directory prefixes (`/Users/<name>`, `/home/<name>`,
/// and `<drive>:\Users\<name>` / `<drive>:/Users/<name>`) to `<user>`.
pub fn redact_user_paths(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < bytes.len() {
        // Windows: `[A-Za-z]:\Users\<name>` or `[A-Za-z]:/Users/<name>` (case-insensitive `Users`)
        if i + 9 <= bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'\\' | b'/')
            && bytes[i + 3..i + 8].eq_ignore_ascii_case(b"users")
            && matches!(bytes[i + 8], b'\\' | b'/')
        {
            let seg_start = i + 9;
            let seg_end = scan_username_end(input, seg_start);
            if seg_end > seg_start {
                out.push_str("<user>");
                i = seg_end;
                continue;
            }
        }

        // Unix: `/Users/<name>` or `/home/<name>`
        let unix_prefix_len = if input[i..].starts_with("/Users/") {
            Some(7)
        } else if input[i..].starts_with("/home/") {
            Some(6)
        } else {
            None
        };
        if let Some(plen) = unix_prefix_len {
            let seg_start = i + plen;
            let seg_end = scan_username_end(input, seg_start);
            if seg_end > seg_start {
                out.push_str("<user>");
                i = seg_end;
                continue;
            }
        }

        let ch = input[i..].chars().next().expect("valid UTF-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn scan_username_end(input: &str, start: usize) -> usize {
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

#[inline]
fn platform_label(platform: HostPlatform) -> &'static str {
    match platform {
        HostPlatform::MacOs => "macOS",
        HostPlatform::Windows => "Windows",
        HostPlatform::Linux => "Linux",
    }
}

#[inline]
fn opt_finite(metric: &Metric<f64>) -> Option<f64> {
    match metric.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => Some(value),
        _ => None,
    }
}

/// Redacted single metric reading with `ValueState` label.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpMetricValue {
    pub value: Option<f64>,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

impl McpMetricValue {
    pub fn from_metric(metric: &Metric<f64>, unit: Option<&str>) -> Self {
        Self {
            value: opt_finite(metric),
            state: metric.state().as_str().to_string(),
            unit: unit.map(str::to_string),
        }
    }
}

/// Redacted system overview DTO (excludes hostname, usernames, and network addresses).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpOverview {
    pub platform: String,
    pub architecture: String,
    pub generation: u64,
    pub sampled_at_ns: u64,
    pub cpu_percent: McpMetricValue,
    pub cpu_user_percent: McpMetricValue,
    pub cpu_kernel_percent: McpMetricValue,
    pub performance_cores: u32,
    pub efficiency_cores: u32,
    pub logical_cores: usize,
    pub load_avg_1m: McpMetricValue,
    pub uptime_seconds: McpMetricValue,
    pub mem_total_bytes: McpMetricValue,
    pub mem_used_bytes: McpMetricValue,
    pub mem_used_percent: McpMetricValue,
    pub swap_used_bytes: McpMetricValue,
    pub system_pressure_percent: McpMetricValue,
    pub gpu_model: String,
    pub gpu_utilization_percent: McpMetricValue,
    pub gpu_in_use_memory_bytes: McpMetricValue,
    pub package_watts: McpMetricValue,
    pub cpu_watts: McpMetricValue,
    pub gpu_watts: McpMetricValue,
    pub max_die_celsius: McpMetricValue,
    pub thermal_warning_level: McpMetricValue,
    pub process_count: usize,
    pub disk_count: usize,
    pub network_interface_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health_score: Option<u32>,
}

impl McpOverview {
    pub fn from_snapshot(snap: &SystemSnapshot) -> Self {
        Self::from_snapshot_with_platform(snap, HostPlatform::current(), None)
    }

    pub fn from_snapshot_with_platform(
        snap: &SystemSnapshot,
        platform: HostPlatform,
        health_score: Option<u32>,
    ) -> Self {
        let sp = &snap.hardware_telemetry.soc_power;
        let th = &snap.hardware_telemetry.thermals;
        Self {
            platform: platform_label(platform).to_string(),
            architecture: std::env::consts::ARCH.to_string(),
            generation: snap.generation,
            sampled_at_ns: snap.sampled_at_ns,
            cpu_percent: McpMetricValue::from_metric(&snap.system.cpu_percent, Some("%")),
            cpu_user_percent: McpMetricValue::from_metric(&snap.system.cpu_user_percent, Some("%")),
            cpu_kernel_percent: McpMetricValue::from_metric(
                &snap.system.cpu_kernel_percent,
                Some("%"),
            ),
            performance_cores: snap.system.performance_core_count,
            efficiency_cores: snap.system.efficiency_core_count,
            logical_cores: snap.system.cores.len(),
            load_avg_1m: McpMetricValue::from_metric(&snap.system.load_avg_1m, None),
            uptime_seconds: McpMetricValue::from_metric(&snap.system.uptime_seconds, Some("s")),
            mem_total_bytes: McpMetricValue::from_metric(&snap.system.mem_total_bytes, Some("B")),
            mem_used_bytes: McpMetricValue::from_metric(&snap.system.mem_used_bytes, Some("B")),
            mem_used_percent: McpMetricValue::from_metric(&snap.system.mem_used_percent, Some("%")),
            swap_used_bytes: McpMetricValue::from_metric(&snap.system.swap_used_bytes, Some("B")),
            system_pressure_percent: McpMetricValue::from_metric(
                &snap.system.system_pressure_percent,
                Some("%"),
            ),
            gpu_model: redact_user_paths(snap.system.gpu_model.as_str()),
            gpu_utilization_percent: McpMetricValue::from_metric(
                &snap.system.gpu_utilization_percent,
                Some("%"),
            ),
            gpu_in_use_memory_bytes: McpMetricValue::from_metric(
                &snap.system.gpu_in_use_memory_bytes,
                Some("B"),
            ),
            package_watts: McpMetricValue::from_metric(&sp.package_watts, Some("W")),
            cpu_watts: McpMetricValue::from_metric(&sp.cpu_watts, Some("W")),
            gpu_watts: McpMetricValue::from_metric(&sp.gpu_watts, Some("W")),
            max_die_celsius: McpMetricValue::from_metric(&th.max_die_celsius, Some("C")),
            thermal_warning_level: McpMetricValue::from_metric(&th.warning_level, None),
            process_count: snap.processes.len(),
            disk_count: snap.disks.len(),
            network_interface_count: snap.networks.len(),
            health_score,
        }
    }
}

/// Redacted process list entry DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProcessEntry {
    pub pid: i32,
    pub ppid: i32,
    pub name: String,
    pub cpu_percent: Option<f64>,
    pub cpu_state: String,
    pub memory_bytes: Option<f64>,
    pub memory_state: String,
    pub gpu_percent: Option<f64>,
    pub disk_read_bytes: Option<f64>,
    pub disk_write_bytes: Option<f64>,
    pub state: String,
}

impl McpProcessEntry {
    pub fn from_process(proc: &ProcessSnapshot) -> Self {
        let footprint = opt_finite(&proc.phys_footprint_bytes);
        let (memory_bytes, memory_state) = if footprint.is_some() {
            (footprint, proc.phys_footprint_bytes.state().as_str())
        } else {
            (
                opt_finite(&proc.resident_bytes),
                proc.resident_bytes.state().as_str(),
            )
        };
        let state = if proc.exited_at_ns.is_some() {
            "exited"
        } else {
            "running"
        };
        Self {
            pid: proc.key.pid,
            ppid: proc.ppid,
            name: redact_user_paths(proc.name.as_str()),
            cpu_percent: opt_finite(&proc.cpu_percent),
            cpu_state: proc.cpu_percent.state().as_str().to_string(),
            memory_bytes,
            memory_state: memory_state.to_string(),
            gpu_percent: None,
            disk_read_bytes: opt_finite(&proc.disk_read_bytes),
            disk_write_bytes: opt_finite(&proc.disk_write_bytes),
            state: state.to_string(),
        }
    }
}

/// Redacted detailed single-process DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProcessDetail {
    pub pid: i32,
    pub ppid: i32,
    pub creation_token_us: u64,
    pub name: String,
    pub state: String,
    pub cpu: McpMetricValue,
    pub phys_footprint_bytes: McpMetricValue,
    pub resident_bytes: McpMetricValue,
    pub disk_read_bytes: McpMetricValue,
    pub disk_write_bytes: McpMetricValue,
}

impl McpProcessDetail {
    pub fn from_process(proc: &ProcessSnapshot) -> Self {
        Self {
            pid: proc.key.pid,
            ppid: proc.ppid,
            creation_token_us: proc.key.creation_token_us,
            name: redact_user_paths(proc.name.as_str()),
            state: if proc.exited_at_ns.is_some() {
                "exited".to_string()
            } else {
                "running".to_string()
            },
            cpu: McpMetricValue::from_metric(&proc.cpu_percent, Some("%")),
            phys_footprint_bytes: McpMetricValue::from_metric(
                &proc.phys_footprint_bytes,
                Some("B"),
            ),
            resident_bytes: McpMetricValue::from_metric(&proc.resident_bytes, Some("B")),
            disk_read_bytes: McpMetricValue::from_metric(&proc.disk_read_bytes, Some("B")),
            disk_write_bytes: McpMetricValue::from_metric(&proc.disk_write_bytes, Some("B")),
        }
    }
}

/// Redacted OS service DTO (strictly omits `binary_path`, `user_account`, and `description`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServiceEntry {
    pub name: String,
    pub display_name: String,
    pub state: String,
    pub start_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
}

impl McpServiceEntry {
    pub fn from_service(entry: &ServiceEntry) -> Self {
        Self {
            name: redact_user_paths(entry.name.as_str()),
            display_name: redact_user_paths(entry.display_name.as_str()),
            state: entry.state.as_str().to_string(),
            start_type: entry.start_type.as_str().to_string(),
            pid: entry.pid,
        }
    }
}

/// Redacted startup item DTO (strictly omits `command`, arguments, and `location`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStartupItem {
    pub name: String,
    pub scope: String,
    pub enabled: bool,
    pub run_at_load: bool,
    pub publisher: String,
}

impl McpStartupItem {
    pub fn from_startup_item(item: &StartupItem) -> Self {
        Self::from_startup_item_for(item, HostPlatform::current())
    }

    pub fn from_startup_item_for(item: &StartupItem, platform: HostPlatform) -> Self {
        Self {
            name: redact_user_paths(item.name.as_str()),
            scope: item.item_type.as_str_for(platform).to_string(),
            enabled: item.is_enabled,
            run_at_load: item.run_at_load,
            publisher: redact_user_paths(item.publisher.as_str()),
        }
    }
}

/// Redacted disk / volume DTO with user profile paths stripped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDiskDrive {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount_point: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filesystem: Option<String>,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smart_status: Option<String>,
    pub state: String,
}

impl McpDiskDrive {
    pub fn from_volume(vol: &VolumeSpaceSummary) -> Self {
        let total = opt_finite(&vol.total_bytes).map(|v| v.max(0.0) as u64);
        let used = opt_finite(&vol.used_bytes).map(|v| v.max(0.0) as u64);
        let available = opt_finite(&vol.available_bytes).map(|v| v.max(0.0) as u64);
        let used_pct = opt_finite(&vol.used_percent);
        let redacted_mount = redact_user_paths(vol.mount_point.as_str());
        Self {
            name: redacted_mount.clone(),
            mount_point: Some(redacted_mount),
            filesystem: Some(redact_user_paths(vol.filesystem.as_str())),
            total_bytes: total,
            used_bytes: used,
            available_bytes: available,
            used_percent: used_pct,
            smart_status: None,
            state: vol.total_bytes.state().as_str().to_string(),
        }
    }

    pub fn from_disk_snapshot(disk: &DiskSnapshot) -> Self {
        let total = opt_finite(&disk.root_total_bytes).map(|v| v.max(0.0) as u64);
        let available = opt_finite(&disk.root_available_bytes).map(|v| v.max(0.0) as u64);
        let used = match (total, available) {
            (Some(t), Some(a)) => Some(t.saturating_sub(a)),
            _ => None,
        };
        Self {
            name: redact_user_paths(disk.bsd_name.as_str()),
            mount_point: None,
            filesystem: None,
            total_bytes: total,
            used_bytes: used,
            available_bytes: available,
            used_percent: opt_finite(&disk.root_used_percent),
            smart_status: None,
            state: disk.root_total_bytes.state().as_str().to_string(),
        }
    }

    pub fn from_parts(
        name: &str,
        mount_point: Option<&str>,
        filesystem: Option<&str>,
        total_bytes: u64,
        available_bytes: u64,
        smart_status: Option<&str>,
    ) -> Self {
        let used_bytes = total_bytes.saturating_sub(available_bytes);
        let used_percent = if total_bytes > 0 {
            Some(((used_bytes as f64) / (total_bytes as f64) * 100.0).clamp(0.0, 100.0))
        } else {
            None
        };
        let state = if total_bytes > 0 {
            "valid"
        } else {
            "unsupported"
        };
        Self {
            name: redact_user_paths(name),
            mount_point: mount_point.map(redact_user_paths),
            filesystem: filesystem.map(redact_user_paths),
            total_bytes: (total_bytes > 0).then_some(total_bytes),
            used_bytes: (total_bytes > 0).then_some(used_bytes),
            available_bytes: (total_bytes > 0).then_some(available_bytes),
            used_percent,
            smart_status: smart_status.map(redact_user_paths),
            state: state.to_string(),
        }
    }
}

/// Redacted network connection DTO (strictly omits `local_address` and `remote_address`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpNetworkConnection {
    pub protocol: String,
    pub local_port: u16,
    pub remote_port: u16,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
    pub process_name: String,
}

impl McpNetworkConnection {
    pub fn from_connection(conn: &NetworkConnectionEntry) -> Self {
        Self {
            protocol: conn.protocol.as_str().to_string(),
            local_port: conn.local_port,
            remote_port: conn.remote_port,
            state: conn.state.as_str().to_string(),
            pid: conn.pid,
            process_name: redact_user_paths(conn.process_name.as_str()),
        }
    }
}

/// Redacted historical telemetry point DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpHistoryPoint {
    pub sampled_at_unix_ms: i64,
    pub generation: u64,
    pub cpu_percent: Option<f64>,
    pub mem_used_bytes: Option<f64>,
    pub mem_used_percent: Option<f64>,
    pub gpu_percent: Option<f64>,
    pub package_watts: Option<f64>,
    pub max_die_celsius: Option<f64>,
    pub disk_read_bps: Option<f64>,
    pub disk_write_bps: Option<f64>,
    pub net_rx_bps: Option<f64>,
    pub net_tx_bps: Option<f64>,
}

/// Redacted historical process rollup row DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProcessRollupRow {
    pub bucket_ts: i64,
    pub pid: i32,
    pub process_name: String,
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    pub gpu_percent: f64,
    pub disk_bps: u64,
    pub net_bps: u64,
}

impl McpProcessRollupRow {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        bucket_ts: i64,
        pid: i32,
        process_name: &str,
        cpu_percent: f64,
        memory_bytes: u64,
        gpu_percent: f64,
        disk_bps: u64,
        net_bps: u64,
    ) -> Self {
        Self {
            bucket_ts,
            pid,
            process_name: redact_user_paths(process_name),
            cpu_percent,
            memory_bytes,
            gpu_percent,
            disk_bps,
            net_bps,
        }
    }
}

/// Redacted aggregated historical process range summary DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProcessRangeSummary {
    pub process_name: String,
    pub sample_count: u32,
    pub avg_cpu_percent: f64,
    pub peak_cpu_percent: f64,
    pub peak_memory_bytes: u64,
    pub avg_gpu_percent: f64,
    pub peak_disk_bps: u64,
    pub peak_net_bps: u64,
}

impl McpProcessRangeSummary {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        process_name: &str,
        sample_count: u32,
        avg_cpu_percent: f64,
        peak_cpu_percent: f64,
        peak_memory_bytes: u64,
        avg_gpu_percent: f64,
        peak_disk_bps: u64,
        peak_net_bps: u64,
    ) -> Self {
        Self {
            process_name: redact_user_paths(process_name),
            sample_count,
            avg_cpu_percent,
            peak_cpu_percent,
            peak_memory_bytes,
            avg_gpu_percent,
            peak_disk_bps,
            peak_net_bps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ConnectionProtocol, MetricProvenance, MetricQuality, ProcessKey, ServiceStartType,
        ServiceState, SourceId, StartupItemType, TcpState, UnitTag,
    };
    use compact_str::CompactString;

    fn sample_prov() -> MetricProvenance {
        MetricProvenance {
            source: SourceId(0),
            unit_tag: Some(UnitTag::PERCENT),
            sampled_at_ns: 1_000_000,
            window_ns: 250_000_000,
            quality: MetricQuality::Authoritative,
            contributed_by_stale: false,
        }
    }

    #[test]
    fn redacts_unix_and_windows_user_paths() {
        assert_eq!(
            redact_user_paths("/Users/alice/Library/Application Support/Nexus"),
            "<user>/Library/Application Support/Nexus"
        );
        assert_eq!(
            redact_user_paths("/home/alice/.config/app"),
            "<user>/.config/app"
        );
        assert_eq!(
            redact_user_paths(r"C:\Users\bob\AppData\Local\Temp"),
            r"<user>\AppData\Local\Temp"
        );
        assert_eq!(
            redact_user_paths("D:/users/carol/Desktop"),
            "<user>/Desktop"
        );
        assert_eq!(
            redact_user_paths("/Applications/Safari.app"),
            "/Applications/Safari.app"
        );
    }

    #[test]
    fn mcp_dtos_strip_secrets_credentials_paths_and_network_addresses() {
        let secret_cmd_token = "SECRET_CMD_TOKEN_998877";
        let secret_user_acct = "CORP\\svc_secret_account";
        let secret_bin_path = "/Users/secretuser/bin/daemon --api-key=SUPERSECRET";
        let secret_hostname = "macbook-secret-host.local";
        let secret_remote_ip = "203.0.113.42";
        let secret_local_ip = "192.168.1.99";

        let mut snap = SystemSnapshot::new_empty(42, 1_000_000);
        snap.system.cpu_percent = Metric::measured(31.5, sample_prov());
        snap.system.gpu_model = CompactString::from("Apple M4 Pro");
        snap.processes.push(ProcessSnapshot {
            key: ProcessKey {
                pid: 1234,
                creation_token_us: 99,
                uid: Some(501),
            },
            ppid: 1,
            name: CompactString::from("/Users/secretuser/app-helper"),
            cpu_percent: Metric::measured(12.5, sample_prov()),
            phys_footprint_bytes: Metric::measured(64_000_000.0, sample_prov()),
            resident_bytes: Metric::measured(80_000_000.0, sample_prov()),
            disk_read_bytes: Metric::measured(1024.0, sample_prov()),
            disk_write_bytes: Metric::measured(512.0, sample_prov()),
            exited_at_ns: None,
        });

        let svc = ServiceEntry {
            name: CompactString::from("com.example.worker"),
            display_name: CompactString::from("Example Worker"),
            description: CompactString::from(format!("Runs on {secret_hostname}")),
            state: ServiceState::Running,
            start_type: ServiceStartType::Automatic,
            pid: Some(1234),
            binary_path: CompactString::from(secret_bin_path),
            user_account: CompactString::from(secret_user_acct),
        };

        let startup = StartupItem {
            name: CompactString::from("ExampleAgent"),
            command: CompactString::from(format!(
                "/Users/secretuser/agent --token={secret_cmd_token}"
            )),
            publisher: CompactString::from("Example Corp"),
            location: CompactString::from("/Users/secretuser/Library/LaunchAgents/agent.plist"),
            is_enabled: true,
            run_at_load: true,
            item_type: StartupItemType::LaunchAgent,
            user_writable: true,
        };

        let conn = NetworkConnectionEntry {
            protocol: ConnectionProtocol::Tcp4,
            local_address: CompactString::from(secret_local_ip),
            local_port: 54321,
            remote_address: CompactString::from(secret_remote_ip),
            remote_port: 443,
            state: TcpState::Established,
            pid: Some(1234),
            process_key: None,
            process_name: CompactString::from("curl"),
            rx_bytes: Some(100),
            tx_bytes: Some(200),
        };

        let disk = McpDiskDrive::from_parts(
            "Macintosh HD",
            Some("/Users/secretuser/MountedVault"),
            Some("apfs"),
            1_000_000_000,
            400_000_000,
            Some("Verified"),
        );

        let payload = serde_json::json!({
            "overview": McpOverview::from_snapshot(&snap),
            "process": McpProcessEntry::from_process(&snap.processes[0]),
            "processDetail": McpProcessDetail::from_process(&snap.processes[0]),
            "service": McpServiceEntry::from_service(&svc),
            "startup": McpStartupItem::from_startup_item(&startup),
            "connection": McpNetworkConnection::from_connection(&conn),
            "disk": disk,
        });
        let serialized = serde_json::to_string(&payload).expect("serialize mcp dto");

        assert!(!serialized.contains(secret_cmd_token));
        assert!(!serialized.contains(secret_user_acct));
        assert!(!serialized.contains(secret_bin_path));
        assert!(!serialized.contains("SUPERSECRET"));
        assert!(!serialized.contains(secret_hostname));
        assert!(!serialized.contains(secret_remote_ip));
        assert!(!serialized.contains(secret_local_ip));
        assert!(!serialized.contains("secretuser"));
        assert!(!serialized.contains("hostname"));
        assert!(!serialized.contains("binaryPath"));
        assert!(!serialized.contains("userAccount"));
        assert!(!serialized.contains("remoteAddress"));
        assert!(!serialized.contains("\"command\""));
        assert!(serialized.contains("<user>/app-helper"));
        assert!(serialized.contains("<user>/MountedVault"));
        assert!(serialized.contains("\"state\":\"valid\""));
    }
}
