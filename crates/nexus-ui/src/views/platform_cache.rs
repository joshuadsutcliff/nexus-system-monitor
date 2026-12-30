#![forbid(unsafe_code)]

use crate::faces::{TableColumnConfig, default_app_columns, default_process_columns};
use crate::prefs::default_telemetry_db_path;
use crate::views::{Destination, GuiView};
use crate::widgets::sparklines::ProcessSparklineHistory;
use compact_str::CompactString;
use nexus_automation::{AlertNotification, RuleTriggerEvent};
use nexus_collectors_macos::system_ops::{
    collect_drivers, collect_installed_apps, collect_mounted_volumes, collect_system_hardware,
    collect_users, detect_local_subnet, detect_primary_ip, list_network_connections, list_services,
    list_startup_items, measure_path_size_bytes, scan_lan_radar, scan_wifi,
};
use nexus_core::{
    DriverEntry, HostPlatform, InstalledAppEntry, LanRadarReport, MetricReading,
    NetworkConnectionEntry, ProcessKey, RelatedFileEntry, ServiceEntry, ServiceState, StartupItem,
    SystemHardwareSummary, SystemHealthTracker, SystemSnapshot, UserSessionEntry,
    VolumeSpaceSummary, WirelessScanReport,
};
use nexus_disk::{MetricsHistoryStore, ProcessRangeSummary, ProcessRollupRow};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiskSubTab {
    Visualizer,
    #[default]
    Treemap,
    Duplicates,
    Snapshots,
    Volumes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SysInfoGroup {
    #[default]
    Hardware,
    Network,
    Software,
}

impl SysInfoGroup {
    pub const ALL: [Self; 3] = [Self::Hardware, Self::Network, Self::Software];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Hardware => "Hardware",
            Self::Network => "Network",
            Self::Software => "Software",
        }
    }

    pub const fn categories(self) -> &'static [SysInfoCategory] {
        match self {
            Self::Hardware => &[
                SysInfoCategory::HardwareOverview,
                SysInfoCategory::Memory,
                SysInfoCategory::GraphicsDisplays,
                SysInfoCategory::Storage,
                SysInfoCategory::PowerThermals,
            ],
            Self::Network => &[SysInfoCategory::Wifi, SysInfoCategory::EthernetInterfaces],
            Self::Software => &[
                SysInfoCategory::OsHealthDiagnosis,
                SysInfoCategory::StartupServices,
                SysInfoCategory::Applications,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SysInfoCategory {
    #[default]
    HardwareOverview,
    Memory,
    GraphicsDisplays,
    Storage,
    PowerThermals,
    Wifi,
    EthernetInterfaces,
    OsHealthDiagnosis,
    StartupServices,
    Applications,
}

impl SysInfoCategory {
    pub const ALL: [Self; 10] = [
        Self::HardwareOverview,
        Self::Memory,
        Self::GraphicsDisplays,
        Self::Storage,
        Self::PowerThermals,
        Self::Wifi,
        Self::EthernetInterfaces,
        Self::OsHealthDiagnosis,
        Self::StartupServices,
        Self::Applications,
    ];

    pub const fn group(self) -> SysInfoGroup {
        match self {
            Self::HardwareOverview
            | Self::Memory
            | Self::GraphicsDisplays
            | Self::Storage
            | Self::PowerThermals => SysInfoGroup::Hardware,
            Self::Wifi | Self::EthernetInterfaces => SysInfoGroup::Network,
            Self::OsHealthDiagnosis | Self::StartupServices | Self::Applications => {
                SysInfoGroup::Software
            }
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::HardwareOverview => "Hardware Overview",
            Self::Memory => "Memory",
            Self::GraphicsDisplays => "Graphics / Displays",
            Self::Storage => "Storage",
            Self::PowerThermals => "Power & Thermals",
            Self::Wifi => "Wi-Fi",
            Self::EthernetInterfaces => "Ethernet / Interfaces",
            Self::OsHealthDiagnosis => "OS & Health Diagnosis",
            Self::StartupServices => "Startup & Services",
            Self::Applications => "Applications",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::HardwareOverview => "hardware-overview",
            Self::Memory => "memory",
            Self::GraphicsDisplays => "graphics-displays",
            Self::Storage => "storage",
            Self::PowerThermals => "power-thermals",
            Self::Wifi => "wifi",
            Self::EthernetInterfaces => "ethernet-interfaces",
            Self::OsHealthDiagnosis => "os-health-diagnosis",
            Self::StartupServices => "startup-services",
            Self::Applications => "applications",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysInfoExportMode {
    SelectedCategory,
    AllCategories,
    NexusDiagnostics,
}

impl SysInfoExportMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SelectedCategory => "Selected category...",
            Self::AllCategories => "All categories...",
            Self::NexusDiagnostics => "Nexus diagnostics...",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WirelessRadarTab {
    WifiSpectrum,
    #[default]
    LanRadar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupFilterMode {
    #[default]
    All,
    Enabled,
    UserManageable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsersFilterMode {
    #[default]
    All,
    Console,
    TerminalSsh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DriversFilterMode {
    #[default]
    All,
    System,
    ThirdParty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionsFilterMode {
    #[default]
    All,
    Established,
    Listening,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationActionRecord {
    pub succeeded: bool,
    pub pid: i32,
    pub process_name: String,
    pub action: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default)]
pub struct AutomationRuntimeState {
    pub active_rule_triggers: Vec<RuleTriggerEvent>,
    pub recent_alerts: Vec<AlertNotification>,
    pub quiet_hours_active: bool,
    pub sleep_preventing: bool,
    pub autobalance_throttled_count: usize,
    pub idle_throttled_count: usize,
    pub storage_rows_written: usize,
    pub recent_automation_actions: Vec<AutomationActionRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionProjection {
    AllSockets,
    ByProcess,
    ByRemoteHost,
}

#[derive(Debug, Clone)]
pub struct ConnectionTrafficRecord {
    pub prev_rx: u64,
    pub prev_tx: u64,
    pub last_sampled_at: Instant,
    pub last_seen_at: Instant,
    pub history_bps: VecDeque<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct AppLiveUsage {
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    pub cpu_history: VecDeque<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppSortColumn {
    #[default]
    Name,
    Version,
    Size,
    Cpu,
    Memory,
    BundleId,
}

impl AppSortColumn {
    pub fn from_column_id(id: &str) -> Option<Self> {
        match id {
            "name" => Some(Self::Name),
            "version" => Some(Self::Version),
            "size" => Some(Self::Size),
            "cpu" => Some(Self::Cpu),
            "mem" => Some(Self::Memory),
            "bundle_id" => Some(Self::BundleId),
            _ => None,
        }
    }

    pub const fn default_descending(self) -> bool {
        match self {
            Self::Size | Self::Cpu | Self::Memory => true,
            Self::Name | Self::Version | Self::BundleId => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HealthTimeTravelSelection {
    Live,
    PinnedMoment {
        target_ts: i64,
        resolved_bucket_ts: Option<i64>,
    },
    Range {
        from_ts: i64,
        to_ts: i64,
    },
}

#[derive(Debug, Clone)]
pub struct HealthTimeTravelState {
    pub selection: HealthTimeTravelSelection,
    pub drag_anchor_ts: Option<i64>,
    pub drag_current_ts: Option<i64>,
    pub request_seq: u64,
    pub loading: bool,
    pub moment_rows: Vec<ProcessRollupRow>,
    pub range_rows: Vec<ProcessRangeSummary>,
    pub range_sort_by: &'static str,
}

impl Default for HealthTimeTravelState {
    fn default() -> Self {
        Self {
            selection: HealthTimeTravelSelection::Live,
            drag_anchor_ts: None,
            drag_current_ts: None,
            request_seq: 0,
            loading: false,
            moment_rows: Vec::new(),
            range_rows: Vec::new(),
            range_sort_by: "cpu",
        }
    }
}

impl HealthTimeTravelState {
    pub fn pin_moment(&mut self, target_ts: i64) -> u64 {
        self.request_seq = self.request_seq.saturating_add(1);
        self.selection = HealthTimeTravelSelection::PinnedMoment {
            target_ts,
            resolved_bucket_ts: None,
        };
        self.drag_anchor_ts = None;
        self.drag_current_ts = None;
        self.loading = true;
        self.moment_rows.clear();
        self.range_rows.clear();
        self.request_seq
    }

    pub fn select_range(&mut self, ts_a: i64, ts_b: i64) -> u64 {
        self.request_seq = self.request_seq.saturating_add(1);
        let (from_ts, to_ts) = if ts_a <= ts_b {
            (ts_a, ts_b)
        } else {
            (ts_b, ts_a)
        };
        self.selection = HealthTimeTravelSelection::Range { from_ts, to_ts };
        self.drag_anchor_ts = None;
        self.drag_current_ts = None;
        self.loading = true;
        self.moment_rows.clear();
        self.range_rows.clear();
        self.request_seq
    }

    pub fn return_to_live(&mut self) {
        self.request_seq = self.request_seq.saturating_add(1);
        self.selection = HealthTimeTravelSelection::Live;
        self.drag_anchor_ts = None;
        self.drag_current_ts = None;
        self.loading = false;
        self.moment_rows.clear();
        self.range_rows.clear();
    }

    pub fn apply_moment_response(
        &mut self,
        request_id: u64,
        resolved_bucket_ts: Option<i64>,
        rows: Vec<ProcessRollupRow>,
    ) {
        if request_id != self.request_seq {
            return;
        }
        if let HealthTimeTravelSelection::PinnedMoment {
            resolved_bucket_ts: ref mut slot,
            ..
        } = self.selection
        {
            *slot = resolved_bucket_ts;
            self.moment_rows = rows;
            self.loading = false;
        }
    }

    pub fn apply_range_response(&mut self, request_id: u64, summaries: Vec<ProcessRangeSummary>) {
        if request_id != self.request_seq {
            return;
        }
        if matches!(self.selection, HealthTimeTravelSelection::Range { .. }) {
            self.range_rows = summaries;
            self.loading = false;
        }
    }
}

#[derive(Debug, Clone)]
pub enum TelemetryQueryRequest {
    HealthTrends {
        window: usize,
        since_ms: i64,
    },
    ProcessMoment {
        request_id: u64,
        target_ts: i64,
        limit: usize,
    },
    ProcessRange {
        request_id: u64,
        from_ts: i64,
        to_ts: i64,
        sort_by: &'static str,
        limit: usize,
    },
}

#[derive(Debug, Clone)]
pub enum TelemetryQueryResponse {
    HealthTrends {
        window: usize,
        points: Vec<(i64, f64, f64, f64)>,
    },
    ProcessMoment {
        request_id: u64,
        resolved_bucket_ts: Option<i64>,
        rows: Vec<ProcessRollupRow>,
    },
    ProcessRange {
        request_id: u64,
        summaries: Vec<ProcessRangeSummary>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SensorAndAiSettings {
    pub hwinfo_bridge_enabled: bool,
    pub lhm_bridge_enabled: bool,
    pub lhm_bridge_url: String,
    pub ai_mcp_enabled: bool,
    pub screenshot_redact: bool,
}

impl SensorAndAiSettings {
    pub fn with_defaults() -> Self {
        Self {
            hwinfo_bridge_enabled: false,
            lhm_bridge_enabled: false,
            lhm_bridge_url: "http://127.0.0.1:8085/data.json".to_string(),
            ai_mcp_enabled: false,
            screenshot_redact: false,
        }
    }
}

pub fn redacted_mcp_executable() -> String {
    if cfg!(windows) {
        r"C:\Program Files\Nexus\nexus-cli.exe".to_string()
    } else {
        "/usr/local/bin/nexus".to_string()
    }
}

pub fn resolve_nexus_mcp_executable_for(redact: bool) -> String {
    if redact {
        redacted_mcp_executable()
    } else {
        resolve_nexus_mcp_executable()
    }
}

pub fn resolve_nexus_mcp_executable() -> String {
    let candidates: &[&str] = if cfg!(windows) {
        &["nexus.exe", "nexus-cli.exe"]
    } else {
        &["nexus", "nexus-cli"]
    };

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in candidates {
            let p = dir.join(name);
            if p.is_file() {
                return p.display().to_string();
            }
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in candidates {
                let p = dir.join(name);
                if p.is_file() {
                    return p.display().to_string();
                }
            }
        }
    }

    candidates[0].to_string()
}

pub fn build_mcp_json_config(executable_path: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "nexus": {
                "command": executable_path,
                "args": ["--mcp"],
            }
        }
    }))
    .unwrap_or_else(|_| {
        format!(
            "{{\"mcpServers\":{{\"nexus\":{{\"command\":{},\"args\":[\"--mcp\"]}}}}}}",
            serde_json::to_string(executable_path).unwrap_or_else(|_| "\"nexus\"".to_string())
        )
    })
}

pub struct PlatformDataCache {
    pub services: Vec<ServiceEntry>,
    pub service_filter: String,
    pub service_state_filter: Option<ServiceState>,
    pub service_selection: crate::selection::SelectionSet<String>,
    pub startup_items: Vec<StartupItem>,
    pub startup_filter: String,
    pub startup_filter_mode: StartupFilterMode,
    pub connections: Vec<NetworkConnectionEntry>,
    pub connection_filter: String,
    pub connection_filter_mode: ConnectionsFilterMode,
    pub connection_projection: ConnectionProjection,
    pub connection_traffic: HashMap<String, ConnectionTrafficRecord>,
    pub wifi_report: Option<WirelessScanReport>,
    pub wifi_scanning: bool,
    pub lan_report: Option<LanRadarReport>,
    pub lan_scanning: bool,
    pub wireless_radar_tab: WirelessRadarTab,
    pub selected_lan_host_ip: Option<String>,
    pub radar_zoom: f32,
    pub subnet_input: String,
    pub primary_ip: Option<String>,
    pub volumes: Vec<VolumeSpaceSummary>,
    pub hardware: Option<std::borrow::Cow<'static, SystemHardwareSummary>>,
    pub screenshot_redact: bool,
    pub users: Vec<UserSessionEntry>,
    pub users_filter_mode: UsersFilterMode,
    pub installed_apps: Vec<InstalledAppEntry>,
    pub apps_slot: Arc<Mutex<Option<Vec<InstalledAppEntry>>>>,
    pub apps_size_slot: Arc<Mutex<Vec<(String, u64)>>>,
    pub apps_loading: bool,
    pub apps_filter: String,
    pub selected_app_idx: Option<usize>,
    pub selected_app_related: Vec<(RelatedFileEntry, bool)>,
    pub app_uninstall_status: String,
    pub drivers: Vec<DriverEntry>,
    pub drivers_slot: Arc<Mutex<Option<Vec<DriverEntry>>>>,
    pub drivers_loading: bool,
    pub drivers_filter: String,
    pub drivers_filter_mode: DriversFilterMode,
    pub driver_refusal_status: String,
    pub banner_dismissed_connections: bool,
    pub banner_dismissed_wifi: bool,
    pub banner_dismissed_disk_fda: bool,
    pub banner_dismissed_drivers: bool,
    pub health_tracker: SystemHealthTracker,
    pub health_trend_window: usize,
    pub health_trend_points: Vec<(i64, f64, f64, f64)>,
    pub health_trend_loaded_at: Option<Instant>,
    pub health_trend_loaded_window: usize,
    pub health_trend_in_flight_window: Option<usize>,
    pub health_time_travel: HealthTimeTravelState,
    telemetry_req_tx: Option<std::sync::mpsc::Sender<TelemetryQueryRequest>>,
    telemetry_resp_rx: Option<std::sync::mpsc::Receiver<TelemetryQueryResponse>>,
    telemetry_wake_cb: Option<Arc<dyn Fn() + Send + Sync>>,
    pub process_sparklines: HashMap<ProcessKey, ProcessSparklineHistory>,
    pub process_columns: Vec<TableColumnConfig>,
    pub process_columns_open: bool,
    pub column_catalog_open: bool,
    pub app_columns: Vec<TableColumnConfig>,
    pub app_columns_open: bool,
    pub apps_sort_column: AppSortColumn,
    pub apps_sort_descending: bool,
    pub app_live_usage: HashMap<CompactString, AppLiveUsage>,
    pub sysinfo_export_status: Option<(String, bool, Instant)>,
}

impl Default for PlatformDataCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformDataCache {
    pub fn new() -> Self {
        Self {
            services: Vec::new(),
            service_filter: String::new(),
            service_state_filter: None,
            service_selection: crate::selection::SelectionSet::default(),
            startup_items: Vec::new(),
            startup_filter: String::new(),
            startup_filter_mode: StartupFilterMode::All,
            connections: Vec::new(),
            connection_filter: String::new(),
            connection_filter_mode: ConnectionsFilterMode::All,
            connection_projection: ConnectionProjection::AllSockets,
            connection_traffic: HashMap::new(),
            wifi_report: None,
            wifi_scanning: false,
            lan_report: None,
            lan_scanning: false,
            wireless_radar_tab: WirelessRadarTab::default(),
            selected_lan_host_ip: None,
            radar_zoom: 1.0,
            subnet_input: detect_local_subnet(),
            primary_ip: detect_primary_ip(),
            volumes: Vec::new(),
            hardware: None,
            screenshot_redact: false,
            users: Vec::new(),
            users_filter_mode: UsersFilterMode::All,
            installed_apps: Vec::new(),
            apps_slot: Arc::new(Mutex::new(None)),
            apps_size_slot: Arc::new(Mutex::new(Vec::new())),
            apps_loading: false,
            apps_filter: String::new(),
            selected_app_idx: None,
            selected_app_related: Vec::new(),
            app_uninstall_status: String::new(),
            drivers: Vec::new(),
            drivers_slot: Arc::new(Mutex::new(None)),
            drivers_loading: false,
            drivers_filter: String::new(),
            drivers_filter_mode: DriversFilterMode::All,
            driver_refusal_status: String::new(),
            banner_dismissed_connections: false,
            banner_dismissed_wifi: false,
            banner_dismissed_disk_fda: false,
            banner_dismissed_drivers: false,
            health_tracker: SystemHealthTracker::new(180),
            health_trend_window: 0,
            health_trend_points: Vec::new(),
            health_trend_loaded_at: None,
            health_trend_loaded_window: usize::MAX,
            health_trend_in_flight_window: None,
            health_time_travel: HealthTimeTravelState::default(),
            telemetry_req_tx: None,
            telemetry_resp_rx: None,
            telemetry_wake_cb: None,
            process_sparklines: HashMap::new(),
            process_columns: default_process_columns(),
            process_columns_open: false,
            column_catalog_open: false,
            app_columns: default_app_columns(),
            app_columns_open: false,
            apps_sort_column: AppSortColumn::Name,
            apps_sort_descending: false,
            app_live_usage: HashMap::new(),
            sysinfo_export_status: None,
        }
    }

    pub fn update_app_live_usage(&mut self, snap: &SystemSnapshot) {
        if self.installed_apps.is_empty() {
            return;
        }
        let proc_samples: Vec<(String, f64, u64)> = snap
            .processes
            .iter()
            .map(|p| {
                let cpu = match p.cpu_percent.reading {
                    MetricReading::Measured { value, .. } if value.is_finite() => value.max(0.0),
                    _ => 0.0,
                };
                let mem = match p.phys_footprint_bytes.reading {
                    MetricReading::Measured { value, .. } if value.is_finite() => {
                        value.max(0.0) as u64
                    }
                    _ => 0,
                };
                (p.name.as_str().to_ascii_lowercase(), cpu, mem)
            })
            .collect();

        for app in &self.installed_apps {
            let stem = app
                .name
                .strip_suffix(".app")
                .or_else(|| app.name.strip_suffix(".exe"))
                .unwrap_or(app.name.as_str());
            let app_lower = stem.trim().to_ascii_lowercase();
            if app_lower.is_empty() {
                continue;
            }
            let first_word = app_lower
                .split_whitespace()
                .next()
                .unwrap_or(app_lower.as_str());
            let mut sum_cpu = 0.0_f64;
            let mut sum_mem = 0_u64;
            let mut matched = false;
            for (pname, pcpu, pmem) in &proc_samples {
                let p_clean = pname.strip_suffix(".exe").unwrap_or(pname.as_str());
                let is_match = p_clean == app_lower
                    || (app_lower.len() >= 3
                        && (p_clean.starts_with(&format!("{app_lower} "))
                            || p_clean.starts_with(&format!("{app_lower}helper"))
                            || p_clean.starts_with(&format!("{app_lower}-"))
                            || app_lower.starts_with(p_clean) && p_clean.len() >= 4))
                    || (first_word.len() >= 4 && p_clean == first_word);
                if is_match {
                    matched = true;
                    sum_cpu += *pcpu;
                    sum_mem = sum_mem.saturating_add(*pmem);
                }
            }
            let entry = self.app_live_usage.entry(app.path.clone()).or_default();
            entry.cpu_percent = if matched { sum_cpu } else { 0.0 };
            entry.memory_bytes = if matched { sum_mem } else { 0 };
            if entry.cpu_history.len() >= 30 {
                entry.cpu_history.pop_front();
            }
            entry.cpu_history.push_back(entry.cpu_percent);
        }
    }

    pub fn set_telemetry_wake_callback(&mut self, cb: Arc<dyn Fn() + Send + Sync>) {
        self.telemetry_wake_cb = Some(cb);
    }

    fn ensure_telemetry_worker(&mut self) {
        if self.screenshot_redact || self.telemetry_req_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = std::sync::mpsc::channel::<TelemetryQueryRequest>();
        let (resp_tx, resp_rx) = std::sync::mpsc::channel::<TelemetryQueryResponse>();
        let wake_cb = self.telemetry_wake_cb.clone();
        std::thread::Builder::new()
            .name("nexus-telemetry-reader".to_string())
            .spawn(move || {
                let mut db_opt: Option<MetricsHistoryStore> = None;
                while let Ok(req) = req_rx.recv() {
                    if db_opt.is_none() {
                        db_opt = MetricsHistoryStore::open_path(&default_telemetry_db_path()).ok();
                    }
                    let resp = match req {
                        TelemetryQueryRequest::HealthTrends { window, since_ms } => {
                            let points = db_opt
                                .as_ref()
                                .and_then(|db| db.query_health_trend_points(since_ms, 60).ok())
                                .unwrap_or_default();
                            TelemetryQueryResponse::HealthTrends { window, points }
                        }
                        TelemetryQueryRequest::ProcessMoment {
                            request_id,
                            target_ts,
                            limit,
                        } => {
                            let (resolved_bucket_ts, rows) = db_opt
                                .as_ref()
                                .and_then(|db| db.query_process_moment(target_ts, limit).ok())
                                .unwrap_or((None, Vec::new()));
                            TelemetryQueryResponse::ProcessMoment {
                                request_id,
                                resolved_bucket_ts,
                                rows,
                            }
                        }
                        TelemetryQueryRequest::ProcessRange {
                            request_id,
                            from_ts,
                            to_ts,
                            sort_by,
                            limit,
                        } => {
                            let summaries = db_opt
                                .as_ref()
                                .and_then(|db| {
                                    db.query_process_range(from_ts, to_ts, sort_by, limit).ok()
                                })
                                .unwrap_or_default();
                            TelemetryQueryResponse::ProcessRange {
                                request_id,
                                summaries,
                            }
                        }
                    };
                    if resp_tx.send(resp).is_err() {
                        break;
                    }
                    if let Some(ref wake) = wake_cb {
                        wake();
                    }
                }
            })
            .ok();
        self.telemetry_req_tx = Some(req_tx);
        self.telemetry_resp_rx = Some(resp_rx);
    }

    pub fn send_telemetry_query(&mut self, req: TelemetryQueryRequest) {
        self.ensure_telemetry_worker();
        if let Some(ref tx) = self.telemetry_req_tx {
            let _ = tx.send(req);
        }
    }

    pub fn request_process_moment(&mut self, target_ts: i64) {
        let request_id = self.health_time_travel.pin_moment(target_ts);
        self.send_telemetry_query(TelemetryQueryRequest::ProcessMoment {
            request_id,
            target_ts,
            limit: 15,
        });
    }

    pub fn request_process_range(&mut self, ts_a: i64, ts_b: i64) {
        let request_id = self.health_time_travel.select_range(ts_a, ts_b);
        if let HealthTimeTravelSelection::Range { from_ts, to_ts } =
            self.health_time_travel.selection
        {
            let sort_by = self.health_time_travel.range_sort_by;
            self.send_telemetry_query(TelemetryQueryRequest::ProcessRange {
                request_id,
                from_ts,
                to_ts,
                sort_by,
                limit: 15,
            });
        }
    }

    pub fn refresh_health_trends(&mut self) {
        if self.screenshot_redact {
            return;
        }
        let stale = self
            .health_trend_loaded_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(10));
        let window_changed = self.health_trend_loaded_window != self.health_trend_window;
        if (!stale && !window_changed)
            || self.health_trend_in_flight_window == Some(self.health_trend_window)
        {
            return;
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let lookback_ms: i64 = match self.health_trend_window {
            0 => 24 * 3600 * 1000,
            1 => 7 * 24 * 3600 * 1000,
            _ => 30 * 24 * 3600 * 1000,
        };
        let since_ms = now_ms.saturating_sub(lookback_ms);
        let window = self.health_trend_window;
        self.health_trend_in_flight_window = Some(window);
        self.send_telemetry_query(TelemetryQueryRequest::HealthTrends { window, since_ms });
    }

    pub fn record_traffic(&mut self, conns: &[NetworkConnectionEntry]) {
        self.record_traffic_at(conns, Instant::now());
    }

    pub fn record_traffic_at(&mut self, conns: &[NetworkConnectionEntry], now: Instant) {
        for c in conns {
            let Some(rx) = c.rx_bytes else { continue };
            let tx = c.tx_bytes.unwrap_or(0);
            let key = format!(
                "{}:{}:{}->{}:{}",
                c.protocol.as_str(),
                c.local_address,
                c.local_port,
                c.remote_address,
                c.remote_port
            );
            let entry =
                self.connection_traffic
                    .entry(key)
                    .or_insert_with(|| ConnectionTrafficRecord {
                        prev_rx: rx,
                        prev_tx: tx,
                        last_sampled_at: now,
                        last_seen_at: now,
                        history_bps: VecDeque::with_capacity(60),
                    });
            entry.last_seen_at = now;
            let dt = now
                .saturating_duration_since(entry.last_sampled_at)
                .as_secs_f64();
            if dt >= 0.05 {
                let d_rx = rx.saturating_sub(entry.prev_rx);
                let d_tx = tx.saturating_sub(entry.prev_tx);
                let bps = ((d_rx + d_tx) as f64) / dt;
                if entry.history_bps.len() >= 60 {
                    entry.history_bps.pop_front();
                }
                entry.history_bps.push_back(bps);
                entry.prev_rx = rx;
                entry.prev_tx = tx;
                entry.last_sampled_at = now;
            }
        }
        self.prune_connection_traffic_at(now);
    }

    fn prune_connection_traffic_at(&mut self, now: Instant) {
        const CONNECTION_TRAFFIC_TTL: Duration = Duration::from_secs(30);
        const CONNECTION_TRAFFIC_MAX_ENTRIES: usize = 2048;

        self.connection_traffic.retain(|_, rec| {
            now.saturating_duration_since(rec.last_seen_at) <= CONNECTION_TRAFFIC_TTL
        });

        if self.connection_traffic.len() > CONNECTION_TRAFFIC_MAX_ENTRIES {
            let mut entries: Vec<(Instant, String)> = self
                .connection_traffic
                .iter()
                .map(|(k, rec)| (rec.last_seen_at, k.clone()))
                .collect();
            entries.sort_by_key(|(seen, _)| *seen);
            let to_remove = self.connection_traffic.len() - CONNECTION_TRAFFIC_MAX_ENTRIES;
            for (_, key) in entries.into_iter().take(to_remove) {
                self.connection_traffic.remove(&key);
            }
        }

        let len = self.connection_traffic.len();
        if self.connection_traffic.capacity() > len.saturating_mul(4).max(512) {
            self.connection_traffic.shrink_to_fit();
        }
    }

    pub fn poll_async_workers(&mut self) {
        if let Some(mut apps) = self
            .apps_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if self.screenshot_redact {
                crate::views::redact::sanitize_installed_apps(&mut apps);
            }
            self.installed_apps = apps;
            let live_paths: std::collections::HashSet<&str> = self
                .installed_apps
                .iter()
                .map(|a| a.path.as_str())
                .collect();
            self.app_live_usage
                .retain(|path, _| live_paths.contains(path.as_str()));
            if self.app_live_usage.capacity() > self.app_live_usage.len().saturating_mul(4).max(128)
            {
                self.app_live_usage.shrink_to_fit();
            }
            self.apps_loading = false;
            // On macOS, measure .app bundle sizes asynchronously. On Windows, rely on O(1) registry
            // EstimatedSize without walking C:\Program Files.
            if HostPlatform::current().is_macos() {
                let paths: Vec<String> = self
                    .installed_apps
                    .iter()
                    .filter(|a| a.size_bytes.is_none() && !a.path.is_empty())
                    .map(|a| a.path.to_string())
                    .collect();
                if !paths.is_empty() {
                    let size_slot = Arc::clone(&self.apps_size_slot);
                    std::thread::spawn(move || {
                        for p in paths {
                            let sz = measure_path_size_bytes(Path::new(&p));
                            size_slot
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push((p, sz));
                        }
                    });
                }
            }
        }
        let sizes: Vec<(String, u64)> = {
            let mut lock = self
                .apps_size_slot
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *lock)
        };
        if !sizes.is_empty() {
            let map: HashMap<String, u64> = sizes.into_iter().collect();
            for app in &mut self.installed_apps {
                if let Some(&sz) = map.get(app.path.as_str()) {
                    app.size_bytes = Some(sz);
                }
            }
        }
        if let Some(mut drivers) = self
            .drivers_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if self.screenshot_redact {
                crate::views::redact::sanitize_drivers(&mut drivers);
            }
            self.drivers = drivers;
            self.drivers_loading = false;
        }
        let mut telemetry_resps = Vec::new();
        if let Some(ref rx) = self.telemetry_resp_rx {
            while let Ok(resp) = rx.try_recv() {
                telemetry_resps.push(resp);
            }
        }
        for resp in telemetry_resps {
            match resp {
                TelemetryQueryResponse::HealthTrends { window, points } => {
                    if self.health_trend_in_flight_window == Some(window) {
                        self.health_trend_in_flight_window = None;
                    }
                    if window == self.health_trend_window {
                        self.health_trend_points = points;
                        self.health_trend_loaded_at = Some(Instant::now());
                        self.health_trend_loaded_window = window;
                    }
                }
                TelemetryQueryResponse::ProcessMoment {
                    request_id,
                    resolved_bucket_ts,
                    rows,
                } => {
                    self.health_time_travel.apply_moment_response(
                        request_id,
                        resolved_bucket_ts,
                        rows,
                    );
                }
                TelemetryQueryResponse::ProcessRange {
                    request_id,
                    summaries,
                } => {
                    self.health_time_travel
                        .apply_range_response(request_id, summaries);
                }
            }
        }
    }

    pub fn trigger_apps_refresh(&mut self) {
        if self.apps_loading {
            return;
        }
        self.apps_loading = true;
        let slot = Arc::clone(&self.apps_slot);
        std::thread::spawn(move || {
            let apps = collect_installed_apps();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(apps);
        });
    }

    pub fn trigger_drivers_refresh(&mut self) {
        if self.drivers_loading {
            return;
        }
        self.drivers_loading = true;
        let slot = Arc::clone(&self.drivers_slot);
        std::thread::spawn(move || {
            let drivers = collect_drivers();
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(drivers);
        });
    }

    pub fn refresh_services(&mut self) {
        let mut svcs = list_services();
        if self.screenshot_redact {
            crate::views::redact::sanitize_services(&mut svcs);
        }
        self.services = svcs;
    }

    pub fn refresh_startup_items(&mut self) {
        let mut items = list_startup_items();
        if self.screenshot_redact {
            crate::views::redact::sanitize_startup_items(&mut items);
        }
        self.startup_items = items;
    }

    pub fn refresh_connections(&mut self) {
        let mut conns = list_network_connections();
        if self.screenshot_redact {
            crate::views::redact::sanitize_connections(&mut conns);
        }
        self.record_traffic(&conns);
        self.connections = conns;
    }

    pub fn refresh_users(&mut self) {
        let mut users = collect_users();
        if self.screenshot_redact {
            crate::views::redact::sanitize_users(&mut users);
        }
        self.users = users;
    }

    pub fn ensure_volumes(&mut self) {
        if self.volumes.is_empty() {
            let mut vols = collect_mounted_volumes();
            if self.screenshot_redact {
                crate::views::redact::sanitize_volumes(&mut vols);
            }
            self.volumes = vols;
        }
    }

    pub fn ensure_loaded_sync_for_view(&mut self, view: GuiView) {
        self.poll_async_workers();
        match view {
            GuiView::Dest(Destination::Services) if self.services.is_empty() => {
                self.refresh_services();
            }
            GuiView::Dest(Destination::Startup) if self.startup_items.is_empty() => {
                self.refresh_startup_items();
            }
            GuiView::Dest(Destination::Connections) if self.connections.is_empty() => {
                self.refresh_connections();
            }
            GuiView::Dest(Destination::DiskSpace) if self.volumes.is_empty() => {
                self.ensure_volumes();
            }
            GuiView::Dest(Destination::SystemInfo) => {
                let _ = self.ensure_hardware();
                self.ensure_volumes();
                self.refresh_health_trends();
            }
            GuiView::Dest(Destination::Users) if self.users.is_empty() => {
                self.refresh_users();
            }
            GuiView::Dest(Destination::InstalledApps) if self.installed_apps.is_empty() => {
                self.trigger_apps_refresh();
            }
            GuiView::Dest(Destination::Drivers) if self.drivers.is_empty() => {
                self.trigger_drivers_refresh();
            }
            _ => {}
        }
    }

    /// Applies screenshot privacy redaction (`192.0.2.10`, `workstation-demo`, RFC 5737 demo radar,
    /// and allowlist-scrubbed view caches) to cached metadata.
    pub fn apply_screenshot_redaction(&mut self) {
        self.screenshot_redact = true;
        self.primary_ip = Some(crate::views::redact::DEMO_PRIMARY_IP.to_string());
        self.subnet_input = crate::views::redact::DEMO_SUBNET.to_string();
        if let Some(hw) = self.hardware.as_mut() {
            hw.to_mut().hostname = CompactString::const_new(crate::views::redact::DEMO_HOSTNAME);
        }
        self.wifi_report = Some(crate::views::redact::demo_wifi_report());
        self.wifi_scanning = false;
        self.lan_report = Some(crate::views::redact::demo_lan_report());
        self.lan_scanning = false;
        crate::views::redact::sanitize_services(&mut self.services);
        crate::views::redact::sanitize_startup_items(&mut self.startup_items);
        crate::views::redact::sanitize_connections(&mut self.connections);
        crate::views::redact::sanitize_users(&mut self.users);
        crate::views::redact::sanitize_installed_apps(&mut self.installed_apps);
        crate::views::redact::sanitize_drivers(&mut self.drivers);
        crate::views::redact::sanitize_volumes(&mut self.volumes);
    }

    /// Lazily populates `hardware` and applies screenshot redaction if active.
    pub fn ensure_hardware(&mut self) -> &SystemHardwareSummary {
        let redact = self.screenshot_redact;
        let needs_redact = {
            let hw = self
                .hardware
                .get_or_insert_with(|| std::borrow::Cow::Borrowed(collect_system_hardware()));
            redact && hw.hostname.as_str() != "workstation-demo"
        };
        if needs_redact && let Some(hw) = self.hardware.as_mut() {
            hw.to_mut().hostname = CompactString::const_new("workstation-demo");
        }
        self.hardware.as_deref().expect("hardware populated above")
    }

    /// Clears and shrinks only reloadable view caches while preserving user filters,
    /// columns, selections, hardware info, and dismissed banners.
    pub fn evict_reloadable_view_caches(&mut self) {
        self.services.clear();
        self.services.shrink_to_fit();
        self.startup_items.clear();
        self.startup_items.shrink_to_fit();
        self.connections.clear();
        self.connections.shrink_to_fit();
        self.users.clear();
        self.users.shrink_to_fit();
        self.volumes.clear();
        self.volumes.shrink_to_fit();
        if !self.apps_loading {
            self.installed_apps.clear();
            self.installed_apps.shrink_to_fit();
        }
        if !self.drivers_loading {
            self.drivers.clear();
            self.drivers.shrink_to_fit();
        }
        self.selected_app_related.clear();
        self.selected_app_related.shrink_to_fit();
        if !self.wifi_scanning {
            self.wifi_report = None;
        }
        if !self.lan_scanning {
            self.lan_report = None;
        }
        self.health_trend_points.clear();
        self.health_trend_points.shrink_to_fit();
        self.health_trend_loaded_at = None;
        self.app_live_usage.clear();
        self.app_live_usage.shrink_to_fit();
        self.process_sparklines.clear();
        self.process_sparklines.shrink_to_fit();
    }
}

pub fn trigger_wireless_scans(
    wifi_slot: Arc<Mutex<Option<WirelessScanReport>>>,
    lan_slot: Arc<Mutex<Option<LanRadarReport>>>,
    cache: &mut PlatformDataCache,
) {
    if cache.screenshot_redact {
        cache.wifi_report = Some(crate::views::redact::demo_wifi_report());
        cache.lan_report = Some(crate::views::redact::demo_lan_report());
        cache.wifi_scanning = false;
        cache.lan_scanning = false;
        return;
    }
    if !cache.wifi_scanning {
        cache.wifi_scanning = true;
        std::thread::spawn(move || {
            let rep = scan_wifi();
            *wifi_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rep);
        });
    }
    if !cache.lan_scanning {
        cache.lan_scanning = true;
        let cidr = cache.subnet_input.trim().to_string();
        std::thread::spawn(move || {
            let opt_cidr = if cidr.is_empty() {
                None
            } else {
                Some(cidr.as_str())
            };
            let rep = scan_lan_radar(opt_cidr, 120);
            *lan_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rep);
        });
    }
}

#[cfg(test)]
mod platform_cache_tests {
    use super::*;
    use nexus_core::{
        DriverEntry, DriverKind, DriverScope, DriverState, InstalledAppEntry, LanRadarReport,
        Metric, NetworkConnectionEntry, ProcessKey, RelatedFileEntry, ServiceEntry,
        ServiceStartType, ServiceState, StartupItem, StartupItemType, SystemHardwareSummary,
        TcpState, UserSessionEntry, VolumeSpaceSummary, WirelessScanReport,
    };
    use nexus_disk::{ProcessRangeSummary, ProcessRollupRow};
    #[test]
    fn connection_traffic_evicts_after_30s_ttl_and_caps_at_2048() {
        let mk_conn = |port: u16, rx: u64| NetworkConnectionEntry {
            protocol: nexus_core::ConnectionProtocol::Tcp4,
            local_address: CompactString::from("127.0.0.1"),
            local_port: port,
            remote_address: CompactString::from("192.0.2.1"),
            remote_port: 443,
            state: TcpState::Established,
            pid: Some(100),
            process_key: None,
            process_name: CompactString::from("test"),
            rx_bytes: Some(rx),
            tx_bytes: Some(0),
        };

        let mut cache = PlatformDataCache::default();
        let t0 = Instant::now();
        cache.record_traffic_at(&[mk_conn(1000, 100), mk_conn(1001, 200)], t0);
        assert_eq!(cache.connection_traffic.len(), 2);

        // Keep port 1000 fresh even within < 50 ms sample gate; let port 1001 expire past 30s.
        let t1 = t0 + Duration::from_secs(20);
        cache.record_traffic_at(&[mk_conn(1000, 150)], t1);
        let t2 = t1 + Duration::from_millis(10); // dt < 0.05s from t1 sample
        cache.record_traffic_at(&[mk_conn(1000, 160)], t2);
        let t3 = t0 + Duration::from_secs(31);
        cache.record_traffic_at(&[mk_conn(1002, 300)], t3);

        assert!(
            cache
                .connection_traffic
                .contains_key("TCP4:127.0.0.1:1000->192.0.2.1:443"),
            "port 1000 refreshed at t2 should still be within 30s at t3"
        );
        assert!(
            !cache
                .connection_traffic
                .contains_key("TCP4:127.0.0.1:1001->192.0.2.1:443"),
            "port 1001 unseen for 31s should be evicted"
        );

        // Now verify 2048 cap evicts oldest `last_seen_at` entries.
        let t4 = t3 + Duration::from_secs(1);
        let first_batch: Vec<NetworkConnectionEntry> =
            (2000..3500).map(|p| mk_conn(p, p as u64)).collect();
        cache.record_traffic_at(&first_batch, t4);

        let t5 = t4 + Duration::from_secs(1);
        let second_batch: Vec<NetworkConnectionEntry> =
            (4000..4700).map(|p| mk_conn(p, p as u64)).collect();
        cache.record_traffic_at(&second_batch, t5);

        assert_eq!(cache.connection_traffic.len(), 2048);
        assert!(
            !cache
                .connection_traffic
                .contains_key("TCP4:127.0.0.1:1000->192.0.2.1:443"),
            "oldest entry from t2 should be evicted when exceeding 2048"
        );
        assert!(
            cache
                .connection_traffic
                .contains_key("TCP4:127.0.0.1:4699->192.0.2.1:443"),
            "newest entries from t5 should be retained"
        );
    }

    #[test]
    fn evict_reloadable_view_caches_clears_caches_and_preserves_user_state() {
        static HW: SystemHardwareSummary = SystemHardwareSummary {
            hostname: CompactString::const_new("workstation-demo"),
            os_name: CompactString::const_new("macOS"),
            os_version: CompactString::const_new("26.0"),
            architecture: CompactString::const_new("arm64"),
            chip_model: CompactString::const_new("Apple M6 Pro"),
            physical_cores: 12,
            logical_cores: 12,
            p_cores: 6,
            e_cores: 6,
            perf_levels: Vec::new(),
            l2_cache_kb: 16384,
            l3_cache_kb: 0,
            total_ram_bytes: 32 * 1024 * 1024 * 1024,
            gpu_model: CompactString::const_new("Apple M6 Pro"),
            gpu_cores: Some(20),
            firmware_version: CompactString::const_new("Mac16,1"),
        };

        let mut cache = PlatformDataCache {
            hardware: Some(std::borrow::Cow::Borrowed(&HW)),
            service_filter: "ssh".to_string(),
            startup_filter: "agent".to_string(),
            connection_filter: "443".to_string(),
            apps_filter: "xcode".to_string(),
            drivers_filter: "nvme".to_string(),
            selected_app_idx: Some(0),
            banner_dismissed_connections: true,
            banner_dismissed_wifi: true,
            banner_dismissed_disk_fda: true,
            banner_dismissed_drivers: true,
            ..Default::default()
        };
        cache.service_selection.click(
            &"svc.a".to_string(),
            crate::selection::ClickMods::default(),
            &["svc.a".to_string()],
        );
        let saved_proc_cols = cache.process_columns.clone();
        let saved_app_cols = cache.app_columns.clone();

        cache.services.push(ServiceEntry {
            name: CompactString::from("svc.a"),
            display_name: CompactString::from("svc.a"),
            description: CompactString::new(""),
            state: ServiceState::Running,
            start_type: ServiceStartType::Automatic,
            pid: Some(1),
            binary_path: CompactString::new(""),
            user_account: CompactString::new(""),
        });
        cache.startup_items.push(StartupItem {
            name: CompactString::from("item"),
            command: CompactString::from("/bin/true"),
            publisher: CompactString::new(""),
            location: CompactString::new(""),
            is_enabled: true,
            run_at_load: true,
            item_type: StartupItemType::LaunchAgent,
            user_writable: true,
        });
        cache.connections.push(NetworkConnectionEntry {
            protocol: nexus_core::ConnectionProtocol::Tcp4,
            local_address: CompactString::from("127.0.0.1"),
            local_port: 80,
            remote_address: CompactString::from("0.0.0.0"),
            remote_port: 0,
            state: TcpState::Listen,
            pid: None,
            process_key: None,
            process_name: CompactString::new(""),
            rx_bytes: None,
            tx_bytes: None,
        });
        cache.users.push(UserSessionEntry {
            username: CompactString::from("demo"),
            tty: CompactString::from("ttys000"),
            host: CompactString::new(""),
            login_time: CompactString::new(""),
            state: CompactString::from("active"),
            pid: Some(42),
        });
        let prov = nexus_core::MetricProvenance {
            source: nexus_core::SourceId(1),
            unit_tag: None,
            sampled_at_ns: 100,
            window_ns: 100,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        cache.volumes.push(VolumeSpaceSummary {
            mount_point: CompactString::from("/"),
            filesystem: CompactString::from("apfs"),
            total_bytes: Metric::unavailable(nexus_core::UnavailableReason::Unsupported, prov),
            used_bytes: Metric::unavailable(nexus_core::UnavailableReason::Unsupported, prov),
            available_bytes: Metric::unavailable(nexus_core::UnavailableReason::Unsupported, prov),
            used_percent: Metric::unavailable(nexus_core::UnavailableReason::Unsupported, prov),
        });
        cache.installed_apps.push(InstalledAppEntry {
            name: CompactString::from("App"),
            version: CompactString::from("1.0"),
            bundle_id: CompactString::from("com.example.app"),
            path: CompactString::from("/Applications/App.app"),
            size_bytes: Some(1024),
        });
        cache.drivers.push(DriverEntry {
            index: 0,
            name: CompactString::from("drv"),
            version: CompactString::from("1.0"),
            loaded: true,
            address: CompactString::new(""),
            size_bytes: 0,
            kind: DriverKind::KernelExtension,
            scope: DriverScope::AppleSystem,
            state: DriverState::Loaded,
            uuid: None,
            dependencies: Vec::new(),
            bundle_path: None,
        });
        cache.selected_app_related.push((
            RelatedFileEntry {
                path: CompactString::from("/tmp/x"),
                category: CompactString::from("Cache"),
                size_bytes: 64,
            },
            true,
        ));
        cache.wifi_report = Some(WirelessScanReport {
            interface: CompactString::from("en0"),
            connected_ssid: None,
            networks: Vec::new(),
            notes: CompactString::new(""),
        });
        cache.lan_report = Some(LanRadarReport {
            subnet: CompactString::from("192.0.2.0/24"),
            scanner_backend: CompactString::from("arp"),
            elapsed_ms: 1,
            hosts: Vec::new(),
            notes: CompactString::new(""),
        });
        cache.health_trend_points.push((100, 95.0, 10.0, 20.0));
        cache.health_trend_loaded_at = Some(Instant::now());
        cache.app_live_usage.insert(
            CompactString::from("/Applications/App.app"),
            AppLiveUsage::default(),
        );
        cache.process_sparklines.insert(
            ProcessKey {
                pid: 1,
                creation_token_us: 1,
                uid: None,
            },
            ProcessSparklineHistory::default(),
        );

        // In-flight scans/loads must not be clobbered.
        cache.apps_loading = true;
        cache.drivers_loading = true;
        cache.wifi_scanning = true;
        cache.lan_scanning = true;
        cache.evict_reloadable_view_caches();
        assert_eq!(cache.installed_apps.len(), 1);
        assert_eq!(cache.drivers.len(), 1);
        assert!(cache.wifi_report.is_some());
        assert!(cache.lan_report.is_some());
        assert!(cache.services.is_empty());

        // Idle caches clear completely while preserving user state.
        cache.apps_loading = false;
        cache.drivers_loading = false;
        cache.wifi_scanning = false;
        cache.lan_scanning = false;
        cache.evict_reloadable_view_caches();

        assert!(cache.services.is_empty());
        assert!(cache.startup_items.is_empty());
        assert!(cache.connections.is_empty());
        assert!(cache.users.is_empty());
        assert!(cache.volumes.is_empty());
        assert!(cache.installed_apps.is_empty());
        assert!(cache.drivers.is_empty());
        assert!(cache.selected_app_related.is_empty());
        assert!(cache.wifi_report.is_none());
        assert!(cache.lan_report.is_none());
        assert!(cache.health_trend_points.is_empty());
        assert!(cache.health_trend_loaded_at.is_none());
        assert!(cache.app_live_usage.is_empty());
        assert!(cache.process_sparklines.is_empty());

        assert_eq!(cache.service_filter, "ssh");
        assert_eq!(cache.startup_filter, "agent");
        assert_eq!(cache.connection_filter, "443");
        assert_eq!(cache.apps_filter, "xcode");
        assert_eq!(cache.drivers_filter, "nvme");
        assert!(cache.service_selection.contains(&"svc.a".to_string()));
        assert_eq!(cache.selected_app_idx, Some(0));
        assert!(cache.hardware.is_some());
        assert!(cache.banner_dismissed_connections);
        assert!(cache.banner_dismissed_wifi);
        assert!(cache.banner_dismissed_disk_fda);
        assert!(cache.banner_dismissed_drivers);
        assert_eq!(cache.process_columns, saved_proc_cols);
        assert_eq!(cache.app_columns, saved_app_cols);
    }

    #[test]
    fn mcp_json_config_generator_formats_valid_mcp_servers_block() {
        let unix_json = build_mcp_json_config("/usr/local/bin/nexus");
        let parsed: serde_json::Value = serde_json::from_str(&unix_json).expect("valid json");
        assert_eq!(
            parsed["mcpServers"]["nexus"]["command"],
            "/usr/local/bin/nexus"
        );
        assert_eq!(
            parsed["mcpServers"]["nexus"]["args"],
            serde_json::json!(["--mcp"])
        );

        let win_json = build_mcp_json_config(r"C:\Program Files\Nexus\nexus.exe");
        let parsed_win: serde_json::Value =
            serde_json::from_str(&win_json).expect("valid win json");
        assert_eq!(
            parsed_win["mcpServers"]["nexus"]["command"],
            r"C:\Program Files\Nexus\nexus.exe"
        );
        assert_eq!(
            parsed_win["mcpServers"]["nexus"]["args"],
            serde_json::json!(["--mcp"])
        );
    }

    #[test]
    fn health_time_travel_state_transitions_pin_range_and_return_to_live() {
        let mut tt = HealthTimeTravelState::default();
        assert_eq!(tt.selection, HealthTimeTravelSelection::Live);
        assert!(!tt.loading);

        // Pin moment
        let req1 = tt.pin_moment(1_700_000_050);
        assert!(tt.loading);
        assert_eq!(
            tt.selection,
            HealthTimeTravelSelection::PinnedMoment {
                target_ts: 1_700_000_050,
                resolved_bucket_ts: None,
            }
        );

        let sample_row = ProcessRollupRow {
            bucket_ts: 1_700_000_060,
            pid: 4242,
            process_name: "rustc".to_string(),
            cpu_percent: 78.5,
            memory_bytes: 512 * 1024 * 1024,
            gpu_percent: 0.0,
            disk_bps: 1024,
            net_bps: 0,
        };
        // Stale request id is ignored.
        tt.apply_moment_response(req1.saturating_sub(1), Some(1_700_000_000), vec![]);
        assert!(tt.loading);
        tt.apply_moment_response(req1, Some(1_700_000_060), vec![sample_row.clone()]);
        assert!(!tt.loading);
        assert_eq!(
            tt.selection,
            HealthTimeTravelSelection::PinnedMoment {
                target_ts: 1_700_000_050,
                resolved_bucket_ts: Some(1_700_000_060),
            }
        );
        assert_eq!(tt.moment_rows, vec![sample_row]);

        // Drag range (even with reversed endpoints) normalizes [from_ts, to_ts] and clears moment rows.
        let req2 = tt.select_range(1_700_000_200, 1_700_000_000);
        assert!(tt.loading);
        assert!(tt.moment_rows.is_empty());
        assert_eq!(
            tt.selection,
            HealthTimeTravelSelection::Range {
                from_ts: 1_700_000_000,
                to_ts: 1_700_000_200,
            }
        );

        let summary = ProcessRangeSummary {
            process_name: "cargo".to_string(),
            sample_count: 5,
            avg_cpu_percent: 45.0,
            peak_cpu_percent: 92.0,
            peak_memory_bytes: 1024 * 1024 * 1024,
            avg_gpu_percent: 1.5,
            peak_disk_bps: 4096,
            peak_net_bps: 2048,
        };
        tt.apply_range_response(req2, vec![summary.clone()]);
        assert!(!tt.loading);
        assert_eq!(tt.range_rows, vec![summary]);

        // Return to live clears selection and cached historical rows.
        tt.return_to_live();
        assert_eq!(tt.selection, HealthTimeTravelSelection::Live);
        assert!(!tt.loading);
        assert!(tt.moment_rows.is_empty());
        assert!(tt.range_rows.is_empty());
    }

    #[test]
    fn screenshot_redact_masks_mcp_path_and_platform_cache() {
        let path = resolve_nexus_mcp_executable_for(true);
        if cfg!(windows) {
            assert_eq!(path, r"C:\Program Files\Nexus\nexus-cli.exe");
        } else {
            assert_eq!(path, "/usr/local/bin/nexus");
        }

        let mut cache = PlatformDataCache::new();
        cache.apply_screenshot_redaction();
        assert_eq!(cache.primary_ip.as_deref(), Some("192.0.2.10"));
        assert_eq!(cache.subnet_input, "192.0.2.0/24");
        assert_eq!(
            cache.ensure_hardware().hostname.as_str(),
            "workstation-demo"
        );
    }
}
