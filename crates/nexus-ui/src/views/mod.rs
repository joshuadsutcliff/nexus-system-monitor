//! View state, navigation destinations, and per-screen view modules.
#![forbid(unsafe_code)]

pub mod benchmarks;
pub mod connections;
pub mod dashboard;
pub mod disk_space;
pub mod drivers;
pub mod flight_recorder;
pub mod honesty;
pub mod installed_apps;
pub mod pages_editor;
pub mod performance;
pub mod platform_cache;
pub mod power;
pub mod processes;
pub mod redact;
pub mod sensors;
pub mod services;
pub mod settings_cards;
pub mod startup;
pub mod system_info;
pub mod users;
pub mod wireless_radar;

use crate::table_header::ShowFilter;
use compact_str::CompactString;
use nexus_core::{
    HostPlatform, MetricReading, ProcessKey, ProcessSnapshot, SystemSnapshot, constants,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Complete 16-case `Destination` navigation enum.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Destination {
    Summary = 0,
    Performance = 1,
    Processes = 2,
    SystemInfo = 3,
    Startup = 4,
    Users = 5,
    Services = 6,
    PowerAndFreq = 7,
    AppleSilicon = 8,
    FlightRecorder = 9,
    Connections = 10,
    InstalledApps = 11,
    Drivers = 12,
    DiskSpace = 13,
    Benchmarks = 14,
    Settings = 15,
}

impl Destination {
    pub const ALL: [Self; 16] = [
        Self::Summary,
        Self::Performance,
        Self::Processes,
        Self::SystemInfo,
        Self::Startup,
        Self::Users,
        Self::Services,
        Self::PowerAndFreq,
        Self::AppleSilicon,
        Self::FlightRecorder,
        Self::Connections,
        Self::InstalledApps,
        Self::Drivers,
        Self::DiskSpace,
        Self::Benchmarks,
        Self::Settings,
    ];

    /// Matches `Destination.slug` (`0x1000299ac`).
    #[inline]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Performance => "performance",
            Self::Processes => "processes",
            Self::SystemInfo => "system-info",
            Self::Startup => "startup",
            Self::Users => "users",
            Self::Services => "services",
            Self::PowerAndFreq => "power-and-freq",
            Self::AppleSilicon => "apple-silicon",
            Self::FlightRecorder => "flight-recorder",
            Self::Connections => "connections",
            Self::InstalledApps => "installed-apps",
            Self::Drivers => "drivers",
            Self::DiskSpace => "disk-space",
            Self::Benchmarks => "benchmarks",
            Self::Settings => "settings",
        }
    }

    #[inline]
    pub const fn title(self) -> &'static str {
        self.title_for(HostPlatform::current())
    }

    #[inline]
    pub const fn title_for(self, _platform: HostPlatform) -> &'static str {
        match self {
            Self::Summary => "Summary",
            Self::Performance => "Performance",
            Self::Processes => "Processes",
            Self::SystemInfo => "System Info",
            Self::Startup => "Startup Apps",
            Self::Users => "Users",
            Self::Services => "Services",
            Self::PowerAndFreq => "Power",
            Self::AppleSilicon => "Sensors",
            Self::FlightRecorder => "Activity Recorder",
            Self::Connections => "Connections",
            Self::InstalledApps => "Installed Apps",
            Self::Drivers => "Drivers",
            Self::DiskSpace => "Disk Space",
            Self::Benchmarks => "Benchmarks",
            Self::Settings => "Settings",
        }
    }
}

/// Sub-section selector for the `Performance` destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PerfSubTab {
    #[default]
    Cpu,
    Memory,
    Disks,
    Network,
    Gpu,
    Npu,
    Energy,
    Thermals,
}

impl PerfSubTab {
    pub const ALL: [Self; 8] = [
        Self::Cpu,
        Self::Memory,
        Self::Disks,
        Self::Network,
        Self::Gpu,
        Self::Npu,
        Self::Energy,
        Self::Thermals,
    ];

    #[inline]
    pub const fn label(self) -> &'static str {
        self.label_for(HostPlatform::current())
    }

    #[inline]
    pub const fn label_for(self, platform: HostPlatform) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Disks => "Disks",
            Self::Network => "Network",
            Self::Gpu => "GPU",
            Self::Npu => match platform {
                HostPlatform::MacOs => "ANE / NPU",
                HostPlatform::Windows | HostPlatform::Linux => "NPU",
            },
            Self::Energy => "Energy",
            Self::Thermals => "Thermals",
        }
    }
}

/// Heat ramp RGBA mapping (`v` in `[0.0, 1.0]`):
/// - Clamps `v` to `[0.0, 1.0]` (NaN -> `0.0`)
/// - Alpha `A = 0.28 * v + 0.10` (`[0.10, 0.38]`)
/// - For `v < 0.75`: green-yellow ramp; for `v >= 0.75`: orange-red ramp.
pub fn heat_ramp_rgba(value: f64) -> [f32; 4] {
    let v = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let alpha = (v * 0.28 + 0.10) as f32;
    if v >= 0.75 {
        let g_raw = ((v - 0.75) * -660.0 + 210.0).max(45.0);
        let g_byte = (g_raw as i32) & 0xff;
        [1.0, (g_byte as f32) / 255.0, 20.0 / 255.0, alpha]
    } else {
        let r_byte = ((v * 255.0) / 0.75) as u32;
        [(r_byte as f32) / 255.0, 210.0 / 255.0, 30.0 / 255.0, alpha]
    }
}

/// Computes rank-weighted process excitation intensity.
#[inline]
pub fn process_update_excitation(delta: f64, highlight_enabled: bool, rank: usize) -> f64 {
    if !highlight_enabled || !delta.is_finite() || delta <= 0.0 {
        return 0.0;
    }
    let clamped_delta = delta.min(1.0);
    let rank_weight = ((rank as f64) * -0.1 + 1.0).max(0.1);
    clamped_delta * rank_weight
}

/// Top-10 process rank excitation pulse state (`RankGlowLayerView` at `0x1001788fc`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RankGlowEntry {
    pub excitation: f64,
    pub triggered_at_ns: u64,
}

impl RankGlowEntry {
    /// Computes the current RGBA tint (`#57FF73`, peak alpha `0.46`, `1.30s` linear fade-out).
    pub fn current_rgba(&self, now_ns: u64) -> Option<[f32; 4]> {
        let age_sec = (now_ns.saturating_sub(self.triggered_at_ns) as f64) / 1_000_000_000.0;
        if age_sec >= constants::RANK_GLOW_DURATION_S {
            return None;
        }
        let fade = 1.0 - (age_sec / constants::RANK_GLOW_DURATION_S);
        let alpha =
            (f64::from(constants::RANK_GLOW_PEAK_ALPHA) * self.excitation * fade).clamp(0.0, 1.0);
        if alpha <= 1e-4 {
            return None;
        }
        Some([
            constants::RANK_GLOW_TINT_SRGB[0],
            constants::RANK_GLOW_TINT_SRGB[1],
            constants::RANK_GLOW_TINT_SRGB[2],
            alpha as f32,
        ])
    }
}

/// Exited process crimson wash state (`ExitedProcessWashLayerView` at `0x100179960`, `ExitedRowWash` at `0x10017a4b4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExitedRowWashStyle {
    pub wash_rgba: [f32; 4],
    pub text_alpha_multiplier: f32,
    pub status_text: CompactString,
}

/// Computes the 5.0-second linear crimson wash (`#FF575F`, peak alpha `0.30`, text dim `0.55`, status `"Exited"`).
pub fn compute_exited_row_wash(exited_at_ns: u64, now_ns: u64) -> Option<ExitedRowWashStyle> {
    let age_sec = (now_ns.saturating_sub(exited_at_ns) as f64) / 1_000_000_000.0;
    if age_sec >= constants::EXITED_RETENTION_S {
        return None;
    }
    let remaining = 1.0 - (age_sec / constants::EXITED_RETENTION_S);
    let alpha = (f64::from(constants::EXITED_PEAK_ALPHA) * remaining).clamp(0.0, 1.0) as f32;
    Some(ExitedRowWashStyle {
        wash_rgba: [
            constants::EXITED_WASH_SRGB[0],
            constants::EXITED_WASH_SRGB[1],
            constants::EXITED_WASH_SRGB[2],
            alpha,
        ],
        text_alpha_multiplier: constants::EXITED_TEXT_DIM,
        status_text: CompactString::const_new("Exited"),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessGroupingMode {
    Flat,
    ParentChildHierarchy,
    CoalitionAppGroup,
}

/// Sortable columns in the `Processes & Applications` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ProcessSortColumn {
    Name,
    Impact,
    Cpu,
    #[default]
    Memory,
    Group,
    Pid,
    Token,
    Ppid,
    Resident,
    DiskRead,
    DiskWrite,
}

impl ProcessSortColumn {
    pub fn from_column_id(id: &str) -> Option<Self> {
        match id {
            "name" => Some(Self::Name),
            "impact" => Some(Self::Impact),
            "cpu" => Some(Self::Cpu),
            "mem" => Some(Self::Memory),
            "group" => Some(Self::Group),
            "pid" => Some(Self::Pid),
            "token" => Some(Self::Token),
            "ppid" => Some(Self::Ppid),
            "resident" => Some(Self::Resident),
            "disk_read" => Some(Self::DiskRead),
            "disk_write" => Some(Self::DiskWrite),
            _ => None,
        }
    }

    pub const fn default_descending(self) -> bool {
        match self {
            Self::Cpu
            | Self::Memory
            | Self::Impact
            | Self::Pid
            | Self::Token
            | Self::Ppid
            | Self::Resident
            | Self::DiskRead
            | Self::DiskWrite => true,
            Self::Name | Self::Group => false,
        }
    }
}

fn default_sort_descending() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInspectorDossier {
    pub key: ProcessKey,
    pub ppid: i32,
    pub name: CompactString,
    pub group_key: CompactString,
    pub cpu_formatted: String,
    pub phys_footprint_formatted: String,
    pub resident_formatted: String,
    pub status_label: CompactString,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessTableRowView {
    pub snapshot: ProcessSnapshot,
    pub depth: u32,
    pub group_name: CompactString,
    pub cpu_heat_rgba: [f32; 4],
    pub mem_heat_rgba: [f32; 4],
    pub rank_glow_rgba: Option<[f32; 4]>,
    pub exited_wash: Option<ExitedRowWashStyle>,
    /// Direct children in Tree mode. 0 in List mode and for leaves.
    #[serde(default)]
    pub tree_child_count: u32,
    /// True when this node has children and they are hidden.
    #[serde(default)]
    pub tree_collapsed: bool,
    /// Own CPU plus all descendants, set only on a collapsed node.
    #[serde(default)]
    pub agg_cpu_percent: Option<f64>,
    /// Own memory footprint plus all descendants in bytes, set only on a collapsed node.
    #[serde(default)]
    pub agg_mem_bytes: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProcessTableCacheKey {
    generation: u64,
    sampled_at_ns: u64,
    process_count: usize,
    exited_count: usize,
    sort_column: ProcessSortColumn,
    sort_descending: bool,
    grouping_mode: Option<ProcessGroupingMode>,
    search_query: String,
    show_exited: bool,
    show_filter: ShowFilter,
    highlight_updates: bool,
    tree_epoch: u64,
}

/// Interactive state machine for `ProcessesView` (`0x1003706a0`), supporting flat, hierarchical (`ppid`),
/// and coalition/app-bundle grouping, live search filtering, `ProcessInspectorView` (`0x100377f00`),
/// automatic dead-PID pruning in `collapsed_process_ids`, `RankGlowLayerView`, and `ExitedRowWash`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProcessTableState {
    pub grouping_mode: Option<ProcessGroupingMode>,
    pub search_query: String,
    #[serde(default)]
    pub sort_column: ProcessSortColumn,
    #[serde(default = "default_sort_descending")]
    pub sort_descending: bool,
    /// Show filter (step 7a). Persisted in preferences, not in this struct's own save.
    #[serde(default)]
    pub show_filter: ShowFilter,
    pub selected_key: Option<ProcessKey>,
    /// Multi-row selection for the table toolbar and context menu (not persisted).
    #[serde(skip)]
    pub selection: crate::selection::SelectionSet<ProcessKey>,
    pub inspector_open: bool,
    /// Bottom details pane (step 7c). Shows the primary selection.
    #[serde(default)]
    pub details_open: bool,
    pub highlight_updates: bool,
    pub show_exited: bool,
    pub collapsed_process_ids: HashSet<String>,
    /// Tree mode: nodes the user opened. Roots start open once per session.
    #[serde(skip)]
    pub expanded_process_ids: HashSet<String>,
    #[serde(skip)]
    tree_seeded: bool,
    #[serde(skip)]
    tree_epoch: u64,
    pub rank_glows: HashMap<ProcessKey, RankGlowEntry>,
    pub prev_cpu_by_key: HashMap<ProcessKey, f64>,
    #[serde(skip)]
    cached_key: Option<ProcessTableCacheKey>,
    #[serde(skip)]
    cached_rows: Vec<ProcessTableRowView>,
}

impl ProcessTableState {
    pub fn new() -> Self {
        Self {
            grouping_mode: Some(ProcessGroupingMode::Flat),
            search_query: String::new(),
            sort_column: ProcessSortColumn::Memory,
            sort_descending: true,
            show_filter: ShowFilter::All,
            selected_key: None,
            selection: crate::selection::SelectionSet::default(),
            inspector_open: false,
            details_open: false,
            highlight_updates: true,
            show_exited: true,
            collapsed_process_ids: HashSet::new(),
            expanded_process_ids: HashSet::new(),
            tree_seeded: false,
            tree_epoch: 0,
            rank_glows: HashMap::new(),
            prev_cpu_by_key: HashMap::new(),
            cached_key: None,
            cached_rows: Vec::new(),
        }
    }

    /// Toggles sort order when clicking an active column, or selects a new column with its natural sort direction.
    pub fn toggle_sort(&mut self, column: ProcessSortColumn) {
        if self.sort_column == column {
            self.sort_descending = !self.sort_descending;
        } else {
            self.sort_column = column;
            self.sort_descending = column.default_descending();
        }
        self.cached_key = None;
    }

    /// Sets an explicit sort column and direction (header menu).
    pub fn set_sort(&mut self, column: ProcessSortColumn, descending: bool) {
        self.sort_column = column;
        self.sort_descending = descending;
        self.cached_key = None;
    }

    /// Opens or closes one node in Tree mode.
    pub fn toggle_tree_node(&mut self, key: &ProcessKey) {
        let id = key.to_collapsed_id_string();
        if !self.expanded_process_ids.remove(&id) {
            self.expanded_process_ids.insert(id);
        }
        self.tree_epoch += 1;
        self.cached_key = None;
    }

    /// Expands every ancestor of `target_pid` so the row is visible in Tree mode.
    pub fn ensure_pid_visible_in_tree(&mut self, snap: &SystemSnapshot, target_pid: i32) {
        if !self.is_tree() {
            return;
        }
        let mut by_pid: HashMap<i32, &ProcessSnapshot> =
            HashMap::with_capacity(snap.processes.len());
        for p in &snap.processes {
            by_pid.insert(p.key.pid, p);
        }
        let mut visited = HashSet::new();
        let mut cur_pid = target_pid;
        let mut changed = false;
        while visited.insert(cur_pid) {
            let Some(proc_snap) = by_pid.get(&cur_pid) else {
                break;
            };
            let id = proc_snap.key.to_collapsed_id_string();
            if self.expanded_process_ids.insert(id) {
                changed = true;
            }
            if proc_snap.ppid <= 0 || proc_snap.ppid == cur_pid {
                break;
            }
            cur_pid = proc_snap.ppid;
        }
        if changed {
            self.tree_epoch += 1;
            self.cached_key = None;
        }
    }

    /// True in Tree mode.
    pub fn is_tree(&self) -> bool {
        self.grouping_mode == Some(ProcessGroupingMode::ParentChildHierarchy)
    }

    /// Sets List or Tree mode.
    pub fn set_tree(&mut self, tree: bool) {
        self.grouping_mode = Some(if tree {
            ProcessGroupingMode::ParentChildHierarchy
        } else {
            ProcessGroupingMode::Flat
        });
        self.cached_key = None;
    }

    /// Prunes dead `ProcessKey` strings from `self.collapsed_process_ids`.
    pub fn prune_dead_collapsed_ids(&mut self, live_processes: &[ProcessSnapshot]) {
        let live_ids: HashSet<String> = live_processes
            .iter()
            .map(|p| p.key.to_collapsed_id_string())
            .collect();
        self.collapsed_process_ids
            .retain(|id| live_ids.contains(id));
        self.expanded_process_ids.retain(|id| live_ids.contains(id));
    }

    /// Updates the table from a `SystemSnapshot` and produces styled `ProcessTableRowView` rows.
    pub fn build_rows(&mut self, snap: &SystemSnapshot) -> Vec<ProcessTableRowView> {
        let cache_key = ProcessTableCacheKey {
            generation: snap.generation,
            sampled_at_ns: snap.sampled_at_ns,
            process_count: snap.processes.len(),
            exited_count: snap.exited_processes.len(),
            sort_column: self.sort_column,
            sort_descending: self.sort_descending,
            grouping_mode: self.grouping_mode,
            search_query: self.search_query.clone(),
            show_exited: self.show_exited,
            show_filter: self.show_filter,
            highlight_updates: self.highlight_updates,
            tree_epoch: self.tree_epoch,
        };
        if self.cached_key.as_ref() == Some(&cache_key) {
            return self.cached_rows.clone();
        }

        self.prune_dead_collapsed_ids(&snap.processes);

        let total_mem = match snap.system.mem_total_bytes.reading {
            MetricReading::Measured { value, .. } if value > 0.0 => value,
            _ => 16.0 * 1024.0 * 1024.0 * 1024.0,
        };

        let query_lower = self.search_query.trim().to_ascii_lowercase();
        let mut filtered: Vec<ProcessSnapshot> = snap
            .processes
            .iter()
            .filter(|p| {
                query_lower.is_empty()
                    || p.name.to_ascii_lowercase().contains(&query_lower)
                    || p.key.pid.to_string().contains(&query_lower)
            })
            .filter(|p| {
                let mem_mib = match p.phys_footprint_bytes.reading {
                    MetricReading::Measured { value, .. } if value.is_finite() => {
                        value / (1024.0 * 1024.0)
                    }
                    _ => 0.0,
                };
                let cpu = match p.cpu_percent.reading {
                    MetricReading::Measured { value, .. } if value.is_finite() => value,
                    _ => 0.0,
                };
                self.show_filter.matches(cpu, mem_mib)
            })
            .cloned()
            .collect();

        let sort_col = self.sort_column;
        let desc = self.sort_descending;
        let metric_f64 = |m: &nexus_core::Metric<f64>| match m.reading {
            MetricReading::Measured { value, .. } if value.is_finite() => value,
            _ => -1.0,
        };
        let impact_score = |p: &ProcessSnapshot| -> (u8, f64) {
            let cpu = metric_f64(&p.cpu_percent).max(0.0);
            let mem_mib = (metric_f64(&p.phys_footprint_bytes).max(0.0)) / (1024.0 * 1024.0);
            let tier = if cpu >= 35.0 {
                3
            } else if mem_mib >= 1536.0 {
                2
            } else if cpu >= 10.0 || mem_mib >= 512.0 {
                1
            } else {
                0
            };
            (tier, cpu * 16.0 + mem_mib * 0.05)
        };

        filtered.sort_by(|a, b| {
            let ord = match sort_col {
                ProcessSortColumn::Memory => metric_f64(&a.phys_footprint_bytes)
                    .partial_cmp(&metric_f64(&b.phys_footprint_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal),
                ProcessSortColumn::Cpu => metric_f64(&a.cpu_percent)
                    .partial_cmp(&metric_f64(&b.cpu_percent))
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        metric_f64(&a.phys_footprint_bytes)
                            .partial_cmp(&metric_f64(&b.phys_footprint_bytes))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    }),
                ProcessSortColumn::Impact => {
                    let (ta, sa) = impact_score(a);
                    let (tb, sb) = impact_score(b);
                    ta.cmp(&tb)
                        .then_with(|| sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal))
                }
                ProcessSortColumn::Name => a
                    .name
                    .as_str()
                    .to_ascii_lowercase()
                    .cmp(&b.name.as_str().to_ascii_lowercase())
                    .then_with(|| a.name.cmp(&b.name)),
                ProcessSortColumn::Group => {
                    let ga = derive_coalition_group_name(&a.name);
                    let gb = derive_coalition_group_name(&b.name);
                    ga.as_str()
                        .to_ascii_lowercase()
                        .cmp(&gb.as_str().to_ascii_lowercase())
                        .then_with(|| {
                            metric_f64(&a.phys_footprint_bytes)
                                .partial_cmp(&metric_f64(&b.phys_footprint_bytes))
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                }
                ProcessSortColumn::Pid => a.key.pid.cmp(&b.key.pid),
                ProcessSortColumn::Token => a.key.creation_token_us.cmp(&b.key.creation_token_us),
                ProcessSortColumn::Ppid => a.ppid.cmp(&b.ppid),
                ProcessSortColumn::Resident => metric_f64(&a.resident_bytes)
                    .partial_cmp(&metric_f64(&b.resident_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal),
                ProcessSortColumn::DiskRead => metric_f64(&a.disk_read_bytes)
                    .partial_cmp(&metric_f64(&b.disk_read_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal),
                ProcessSortColumn::DiskWrite => metric_f64(&a.disk_write_bytes)
                    .partial_cmp(&metric_f64(&b.disk_write_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal),
            };
            let directed = if desc { ord.reverse() } else { ord };
            directed.then_with(|| a.key.pid.cmp(&b.key.pid))
        });

        // Update top-10 RankGlow excitations (`0x10054525c`)
        for (rank, p) in filtered
            .iter()
            .take(constants::RANK_GLOW_HEAD_COUNT)
            .enumerate()
        {
            let cur_cpu = match p.cpu_percent.reading {
                MetricReading::Measured { value, .. } => value / 100.0,
                _ => 0.0,
            };
            let prev_cpu = self.prev_cpu_by_key.get(&p.key).copied().unwrap_or(0.0);
            let delta = (cur_cpu - prev_cpu).max(0.0);
            let exc = process_update_excitation(delta, self.highlight_updates, rank);
            if exc > 0.02 {
                self.rank_glows.insert(
                    p.key,
                    RankGlowEntry {
                        excitation: exc,
                        triggered_at_ns: snap.sampled_at_ns,
                    },
                );
            }
        }

        self.prev_cpu_by_key.clear();
        for p in &snap.processes {
            if let MetricReading::Measured { value, .. } = p.cpu_percent.reading {
                self.prev_cpu_by_key.insert(p.key, value / 100.0);
            }
        }

        let mut rows = Vec::with_capacity(filtered.len() + snap.exited_processes.len());

        let mode = self.grouping_mode.unwrap_or(ProcessGroupingMode::Flat);
        // Tree mode: order, depth and subtree sums come from the pure tree functions.
        struct Placed {
            idx: usize,
            depth: u32,
            child_count: usize,
            collapsed: bool,
        }
        let mut agg: Vec<(f64, f64)> = Vec::new();
        let placed: Vec<Placed> = if mode == ProcessGroupingMode::ParentChildHierarchy {
            let entries: Vec<(i32, i32)> = filtered.iter().map(|p| (p.key.pid, p.ppid)).collect();
            if !self.tree_seeded {
                for r in crate::process_tree::flatten_tree(&entries, &|_| true) {
                    self.expanded_process_ids
                        .insert(filtered[r.index].key.to_collapsed_id_string());
                }
                self.tree_seeded = true;
            }
            let cpu_vals: Vec<f64> = filtered
                .iter()
                .map(|p| metric_f64(&p.cpu_percent).max(0.0))
                .collect();
            let mem_vals: Vec<f64> = filtered
                .iter()
                .map(|p| metric_f64(&p.phys_footprint_bytes).max(0.0))
                .collect();
            let cpu_sum = crate::process_tree::subtree_sums(&entries, &cpu_vals);
            let mem_sum = crate::process_tree::subtree_sums(&entries, &mem_vals);
            agg = cpu_sum.into_iter().zip(mem_sum).collect();
            let expanded = &self.expanded_process_ids;
            crate::process_tree::flatten_tree(&entries, &|i| {
                !expanded.contains(&filtered[i].key.to_collapsed_id_string())
            })
            .into_iter()
            .map(|r| Placed {
                idx: r.index,
                depth: r.depth,
                child_count: r.child_count,
                collapsed: r.collapsed,
            })
            .collect()
        } else {
            (0..filtered.len())
                .map(|idx| Placed {
                    idx,
                    depth: 0,
                    child_count: 0,
                    collapsed: false,
                })
                .collect()
        };
        for pl in placed {
            let p = filtered[pl.idx].clone();
            let depth = pl.depth;
            let (agg_cpu_percent, agg_mem_bytes) = if pl.collapsed {
                (Some(agg[pl.idx].0), Some(agg[pl.idx].1))
            } else {
                (None, None)
            };
            let group_name = derive_coalition_group_name(&p.name);
            let cpu_norm = match p.cpu_percent.reading {
                MetricReading::Measured { value, .. } => (value / 100.0).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let mem_norm = match p.phys_footprint_bytes.reading {
                MetricReading::Measured { value, .. } => (value / total_mem).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let rank_glow_rgba = self
                .rank_glows
                .get(&p.key)
                .and_then(|g| g.current_rgba(snap.sampled_at_ns));

            rows.push(ProcessTableRowView {
                snapshot: p,
                depth,
                group_name,
                cpu_heat_rgba: heat_ramp_rgba(cpu_norm),
                mem_heat_rgba: heat_ramp_rgba(mem_norm),
                rank_glow_rgba,
                exited_wash: None,
                tree_child_count: pl.child_count as u32,
                tree_collapsed: pl.collapsed,
                agg_cpu_percent,
                agg_mem_bytes,
            });
        }

        if self.show_exited {
            for ex in &snap.exited_processes {
                if let Some(exited_at) = ex.exited_at_ns
                    && let Some(wash) = compute_exited_row_wash(exited_at, snap.sampled_at_ns)
                {
                    let group_name = derive_coalition_group_name(&ex.name);
                    rows.push(ProcessTableRowView {
                        snapshot: ex.clone(),
                        depth: 0,
                        group_name,
                        cpu_heat_rgba: [0.0; 4],
                        mem_heat_rgba: [0.0; 4],
                        rank_glow_rgba: None,
                        exited_wash: Some(wash),
                        tree_child_count: 0,
                        tree_collapsed: false,
                        agg_cpu_percent: None,
                        agg_mem_bytes: None,
                    });
                }
            }
        }

        self.cached_key = Some(cache_key);
        self.cached_rows = rows.clone();
        rows
    }

    /// Builds a structured `ProcessInspectorDossier` (`ProcessInspectorView` at `0x100377f00`) for `target`.
    pub fn inspect_process(
        &self,
        snap: &SystemSnapshot,
        target: ProcessKey,
    ) -> Option<ProcessInspectorDossier> {
        let p = snap
            .processes
            .iter()
            .find(|p| p.key == target)
            .or_else(|| snap.exited_processes.iter().find(|p| p.key == target))?;
        let status_label = if p.exited_at_ns.is_some() {
            CompactString::const_new("Exited")
        } else {
            CompactString::const_new("Running")
        };
        Some(ProcessInspectorDossier {
            key: p.key,
            ppid: p.ppid,
            name: p.name.clone(),
            group_key: derive_coalition_group_name(&p.name),
            cpu_formatted: p.cpu_percent.format_with_unit(1, "%"),
            phys_footprint_formatted: format_process_bytes_metric(&p.phys_footprint_bytes),
            resident_formatted: format_process_bytes_metric(&p.resident_bytes),
            status_label,
        })
    }

    /// Returns the neighboring process key (`delta = -1` for previous, `+1` for next)
    /// following the cached table order when present, otherwise snapshot order.
    pub fn adjacent_process_key(
        &self,
        snap: &SystemSnapshot,
        target: ProcessKey,
        delta: isize,
    ) -> Option<ProcessKey> {
        if delta == 0 {
            return None;
        }
        let keys: Vec<ProcessKey> = if !self.cached_rows.is_empty() {
            self.cached_rows.iter().map(|r| r.snapshot.key).collect()
        } else {
            snap.processes.iter().map(|p| p.key).collect()
        };
        let pos = keys.iter().position(|&k| k == target)?;
        let next = pos.checked_add_signed(delta)?;
        keys.get(next).copied()
    }
}

fn format_process_bytes_metric(metric: &nexus_core::Metric<f64>) -> String {
    match metric.reading {
        MetricReading::Measured { value, .. } if value.is_finite() && value >= 0.0 => {
            const KIB: f64 = 1024.0;
            const MIB: f64 = 1024.0 * 1024.0;
            const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
            if value >= GIB {
                format!("{:.2} GiB ({:.0} B)", value / GIB, value)
            } else if value >= MIB {
                format!("{:.1} MiB ({:.0} B)", value / MIB, value)
            } else if value >= KIB {
                format!("{:.1} KiB ({:.0} B)", value / KIB, value)
            } else {
                format!("{:.0} B", value)
            }
        }
        _ => metric.format_with_unit(0, "B"),
    }
}

fn derive_coalition_group_name(name: &str) -> CompactString {
    if let Some((prefix, _)) = name.split_once(" Helper") {
        CompactString::from(prefix.trim())
    } else {
        CompactString::from(name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiView {
    Dest(Destination),
    WirelessRadar,
    Honesty,
}

impl GuiView {
    pub const ALL_SIDEBAR: [Self; 17] = [
        Self::Dest(Destination::Summary),
        Self::Dest(Destination::Performance),
        Self::Dest(Destination::Processes),
        Self::Dest(Destination::Services),
        Self::Dest(Destination::Startup),
        Self::Dest(Destination::Connections),
        Self::WirelessRadar,
        Self::Dest(Destination::DiskSpace),
        Self::Dest(Destination::AppleSilicon),
        Self::Dest(Destination::PowerAndFreq),
        Self::Dest(Destination::SystemInfo),
        Self::Dest(Destination::Users),
        Self::Dest(Destination::InstalledApps),
        Self::Dest(Destination::Drivers),
        Self::Dest(Destination::FlightRecorder),
        Self::Dest(Destination::Benchmarks),
        Self::Honesty,
    ];

    pub const SIDEBAR_SECTIONS: [(&'static str, &'static [Self]); 4] = [
        (
            "Overview",
            &[
                Self::Dest(Destination::Summary),
                Self::Dest(Destination::Performance),
                Self::Dest(Destination::SystemInfo),
            ],
        ),
        (
            "Apps & processes",
            &[
                Self::Dest(Destination::Processes),
                Self::Dest(Destination::InstalledApps),
                Self::Dest(Destination::Services),
                Self::Dest(Destination::Startup),
                Self::Dest(Destination::Users),
            ],
        ),
        (
            "Storage & network",
            &[
                Self::Dest(Destination::DiskSpace),
                Self::Dest(Destination::Connections),
                Self::WirelessRadar,
            ],
        ),
        (
            "Hardware & pro tools",
            &[
                Self::Dest(Destination::AppleSilicon),
                Self::Dest(Destination::PowerAndFreq),
                Self::Dest(Destination::Drivers),
                Self::Dest(Destination::FlightRecorder),
                Self::Dest(Destination::Benchmarks),
                Self::Honesty,
            ],
        ),
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Dest(Destination::Summary) => "Dashboard",
            Self::Dest(d) => d.title(),
            Self::WirelessRadar => "Network Radar",
            Self::Honesty => "Data Accuracy",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Dest(d) => d.slug(),
            Self::WirelessRadar => "wireless",
            Self::Honesty => "honesty",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "dashboard" | "summary" => Self::Dest(Destination::Summary),
            "performance" => Self::Dest(Destination::Performance),
            "processes" => Self::Dest(Destination::Processes),
            "system-info" => Self::Dest(Destination::SystemInfo),
            "startup" => Self::Dest(Destination::Startup),
            "users" => Self::Dest(Destination::Users),
            "services" => Self::Dest(Destination::Services),
            "power" | "power-and-freq" => Self::Dest(Destination::PowerAndFreq),
            "sensors" | "apple-silicon" | "soc-thermals" | "soc-and-thermals" => {
                Self::Dest(Destination::AppleSilicon)
            }
            "activity-recorder" | "flight-recorder" => Self::Dest(Destination::FlightRecorder),
            "connections" => Self::Dest(Destination::Connections),
            "installed-apps" => Self::Dest(Destination::InstalledApps),
            "drivers" => Self::Dest(Destination::Drivers),
            "disk-space" => Self::Dest(Destination::DiskSpace),
            "benchmarks" => Self::Dest(Destination::Benchmarks),
            "settings"
            | "settings-glass"
            | "settings-style"
            | "settings-popout"
            | "settings-automation"
            | "settings-remote" => Self::Dest(Destination::Settings),
            "network-radar" | "wireless" | "radar" | "wireless-radar" => Self::WirelessRadar,
            "data-accuracy" | "honesty" | "honesty-and-provenance" => Self::Honesty,
            _ => Self::Dest(Destination::Summary),
        }
    }
}

#[cfg(test)]
mod gui_view_tests {
    use super::*;

    #[test]
    fn perf_subtab_defaults_to_cpu_with_eight_variants() {
        use crate::views::PerfSubTab;
        assert_eq!(PerfSubTab::default(), PerfSubTab::Cpu);
        assert_eq!(PerfSubTab::ALL.len(), 8);
        for sub in PerfSubTab::ALL {
            assert!(!sub.label().is_empty());
        }
    }

    #[test]
    fn gui_view_plain_english_tab_renames() {
        assert_eq!(GuiView::WirelessRadar.title(), "Network Radar");
        assert_eq!(GuiView::Dest(Destination::AppleSilicon).title(), "Sensors");
        assert_eq!(
            Destination::AppleSilicon.title_for(HostPlatform::MacOs),
            "Sensors"
        );
        assert_eq!(
            Destination::AppleSilicon.title_for(HostPlatform::Windows),
            "Sensors"
        );
        assert_eq!(
            Destination::AppleSilicon.title_for(HostPlatform::Linux),
            "Sensors"
        );
        assert_eq!(GuiView::Dest(Destination::PowerAndFreq).title(), "Power");
        assert_eq!(
            GuiView::Dest(Destination::FlightRecorder).title(),
            "Activity Recorder"
        );
        assert_eq!(GuiView::Honesty.title(), "Data Accuracy");
    }

    #[test]
    fn gui_view_from_slug_accepts_forward_and_legacy_aliases() {
        for slug in ["network-radar", "wireless", "radar", "wireless-radar"] {
            assert_eq!(GuiView::from_slug(slug), GuiView::WirelessRadar, "{slug}");
        }
        for slug in [
            "sensors",
            "apple-silicon",
            "soc-thermals",
            "soc-and-thermals",
        ] {
            assert_eq!(
                GuiView::from_slug(slug),
                GuiView::Dest(Destination::AppleSilicon),
                "{slug}"
            );
        }
        for slug in ["power", "power-and-freq"] {
            assert_eq!(
                GuiView::from_slug(slug),
                GuiView::Dest(Destination::PowerAndFreq),
                "{slug}"
            );
        }
        for slug in ["activity-recorder", "flight-recorder"] {
            assert_eq!(
                GuiView::from_slug(slug),
                GuiView::Dest(Destination::FlightRecorder),
                "{slug}"
            );
        }
        for slug in ["data-accuracy", "honesty", "honesty-and-provenance"] {
            assert_eq!(GuiView::from_slug(slug), GuiView::Honesty, "{slug}");
        }
        for slug in ["settings", "settings-glass", "settings-style"] {
            assert_eq!(
                GuiView::from_slug(slug),
                GuiView::Dest(Destination::Settings),
                "{slug}"
            );
        }
    }
}
