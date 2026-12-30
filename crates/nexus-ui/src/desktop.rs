pub(crate) use crate::shell::resolve_theme_tokens;
pub use crate::views::benchmarks::{
    BenchmarkSubTab, run_gpu_benchmark_offscreen, run_headless_gpu_benchmark,
    run_internet_benchmark,
};
#[cfg(test)]
pub(crate) use crate::views::dashboard::SummaryTileTarget;
pub use crate::views::sensors::render_hardware_architecture_view_for_platform;

use crate::TaskManagerApp;
use crate::assets::{UI_APP_ICON_PNG, load_standalone_fonts};
use crate::desktop_views::{
    AutomationActionRecord, AutomationRuntimeState, ColorWheelState, DiskSubTab,
    FileLockFinderState, GuiView, PlatformDataCache, SensorAndAiSettings, SysInfoCategory,
    WelcomeTourState, trigger_wireless_scans,
};
use crate::faces::{CompressedHistoryGraph, FaceKind, WorkspaceProfile, build_disk_shader_blobs};
use crate::ipc::{
    InstanceLockOutcome, IpcCommand, SharedScreensaverTelemetry, SingleInstanceGuard,
    acquire_single_instance_with_telemetry, default_ipc_socket_path,
};
use crate::prefs::{
    UserPreferences, app_support_dir, clamp_text_size_percent, default_telemetry_db_path,
};
use crate::settings_views::SettingsTab;
use crate::shaders::GpuDiskBlob;
use crate::shell::{
    CachedThemeSignature, SIDEBAR_CONSOLE_W, SIDEBAR_RAIL_W, glass_config_for_theme,
    quantize_opacity_floor,
};
use crate::theme::{CrystalGlassPreset, ThemePresetMetadata};
use crate::views::benchmarks::BenchmarkUiState;
use crate::views::dashboard::top_cpu_indices;
use crate::views::disk_space::empty_disk_report;
use crate::views::flight_recorder::list_trace_files;
use crate::views::pages_editor::{
    EditIntent, PageDialog, PageDrawer, PendingPageFileDialog, PickerCache, block_on_dialog,
};
use crate::views::processes::{AffinityDialog, PendingConfirm, PriorityDialog};
use crate::views::{Destination, PerfSubTab};
use crate::widgets::format::{
    measured_opt, metric_mib, push_graph_metric, push_graph_sample, srgb_to_color32,
    sum_measured_metrics,
};
use compact_str::CompactString;
use egui::{Color32, FontData, FontDefinitions, FontFamily, Rect, Vec2, ViewportId};
use egui_wgpu::winit::Painter;
use nexus_automation::{
    ActionCoordinator, ActionError, AlertsService, AutoBalanceService, GamingModeService,
    IdleThrottleService, MemoryReclaimService, PerformanceProfileService, ProcessAction,
    ProcessActionType, ProcessRule, QuietHoursService, RulesEngine, SleepPreventionService,
    WatchdogAction, now_unix_ms,
};
use nexus_collectors_macos::MacCollector;
use nexus_collectors_macos::system_ops::{
    SensorBridgeConfig, StorageInspectorEntry, collect_system_hardware, find_file_locks,
    sample_wallpaper_rgb8, set_sensor_bridge_config, statvfs_volume_bytes,
};
use nexus_core::{
    CadenceCoordinator, CadenceLease, DisplayMode, DomainMask, HealthScoring, LanRadarReport,
    MetricReading, PopoutMode, ProcessKey, RemoteServerHandle, SnapshotHub, SystemSnapshot,
    WirelessScanReport,
};
use nexus_disk::{
    BenchmarkCategory, CategoryTotal, DiskCategory, DiskScanOmissions, DiskScanReport,
    DiskScanUpdate, DiskSnapshotDiff, DiskSnapshotInfo, DiskSnapshotStore, DuplicateGroup,
    MetricsHistoryStore, NexusTracePlayer, NexusTraceRecorder, SnapshotDatabase, TreemapRect,
    default_disk_snapshots_db_path, default_traces_dir, scan_directory_streaming_into_channel,
};
use raw_window_handle::HasWindowHandle;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

#[derive(Debug, Clone)]
pub(crate) enum UserEvent {
    SnapshotReady,
    Wake,
    Ipc(IpcCommand),
    #[cfg(target_os = "macos")]
    OpenSettings,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    TrayMenu(MenuId),
    AccessKit(WindowId, egui_winit::accesskit_winit::WindowEvent),
}

impl From<egui_winit::accesskit_winit::Event> for UserEvent {
    fn from(ev: egui_winit::accesskit_winit::Event) -> Self {
        Self::AccessKit(ev.window_id, ev.window_event)
    }
}

/// Debounce window for coalescing preference writes.
pub(crate) const PREFS_SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) struct TrayMenuState {
    pub(crate) _tray_icon: TrayIcon,
    pub(crate) _menu: Menu,
    pub(crate) summary_item: MenuItem,
    pub(crate) id_open_main: MenuId,
    pub(crate) id_toggle_popout: MenuId,
    pub(crate) id_toggle_gaming: MenuId,
    pub(crate) id_update: MenuId,
    pub(crate) id_quit: MenuId,
    pub(crate) last_title: String,
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(crate) struct TrayMenuState;

/// Pins the DX12 shader compiler to Fxc (built into Windows).
///
/// Crash fix: wgpu's default `Dx12Compiler::Auto` loads `dxcompiler.dll` by bare name, so the
/// Windows DLL search order (PATH) can pick up a foreign copy, for example another Electron app's
/// 1.8.2505.0 build, which faulted at startup with exception 0xc000001d (event 1000).
/// Nexus ships no DXC, so Fxc means no foreign DLL can ever be loaded.
#[cfg(target_os = "windows")]
pub(crate) fn pin_dx12_fxc(create_new: &mut egui_wgpu::WgpuSetupCreateNew) {
    create_new
        .instance_descriptor
        .backend_options
        .dx12
        .shader_compiler = wgpu::Dx12Compiler::Fxc;
}

/// Creates a memory-conscious `egui_wgpu::WgpuConfiguration`.
/// On Windows, selects `Backends::DX12` only so `wgpu` does not load both DX12 and Vulkan/GL
/// driver ICDs into the process working set at startup, and hints `MemoryHints::MemoryUsage`.
pub(crate) fn default_wgpu_configuration() -> egui_wgpu::WgpuConfiguration {
    let mut cfg = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = cfg.wgpu_setup {
        #[cfg(target_os = "windows")]
        {
            create_new.instance_descriptor.backends = wgpu::Backends::DX12;
            create_new
                .instance_descriptor
                .backend_options
                .dx12
                .presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
        }
        #[cfg(target_os = "windows")]
        pin_dx12_fxc(create_new);
        create_new.power_preference = wgpu::PowerPreference::LowPower;
        let base_device_desc = Arc::clone(&create_new.device_descriptor);
        create_new.device_descriptor = Arc::new(move |adapter| {
            let mut desc = (base_device_desc)(adapter);
            desc.memory_hints = wgpu::MemoryHints::MemoryUsage;
            desc
        });
    }
    cfg
}

#[derive(Debug, Clone)]
pub(crate) struct SharedAutomationConfig {
    rules: Vec<ProcessRule>,
    autobalance_enabled: bool,
    idle_throttle_enabled: bool,
    auto_execute: bool,
    sleep_manual_override: bool,
    quiet_hours_enabled: bool,
    quiet_hours_start: CompactString,
    quiet_hours_end: CompactString,
    alerts_cpu_threshold: f64,
    alerts_mem_threshold: f64,
    alerts_temp_threshold: f64,
    alerts_disk_threshold: f64,
    alerts_webhook_url: Option<CompactString>,
}

pub(crate) const MAX_APPLIED_AUTOMATION_ACTIONS: usize = 2_048;

/// Bounded deduplication set for automated process actions, keyed by `(ProcessKey, action_tag)`.
pub(crate) struct BoundedAppliedActions {
    cap: usize,
    set: HashSet<(ProcessKey, CompactString)>,
    order: VecDeque<(ProcessKey, CompactString)>,
}

impl BoundedAppliedActions {
    fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            set: HashSet::new(),
            order: VecDeque::new(),
        }
    }

    fn clear(&mut self) {
        self.set.clear();
        self.order.clear();
    }

    fn prune_dead(&mut self, live_keys: &HashSet<ProcessKey>) {
        if self.set.is_empty() {
            return;
        }
        self.set.retain(|(k, _)| live_keys.contains(k));
        self.order.retain(|entry| self.set.contains(entry));
    }

    fn insert(&mut self, key: ProcessKey, tag: CompactString) -> bool {
        let entry = (key, tag);
        if self.set.contains(&entry) {
            return false;
        }
        while self.set.len() >= self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            } else {
                break;
            }
        }
        self.set.insert(entry.clone());
        self.order.push_back(entry);
        true
    }

    fn remove(&mut self, key: &ProcessKey, tag: &str) -> bool {
        let lookup = (*key, CompactString::new(tag));
        if self.set.remove(&lookup) {
            self.order.retain(|item| item != &lookup);
            true
        } else {
            false
        }
    }
}

pub(crate) fn try_dispatch_action(
    applied: &mut BoundedAppliedActions,
    tx: &std::sync::mpsc::SyncSender<(ProcessKey, ProcessAction)>,
    key: ProcessKey,
    tag: &str,
    action: ProcessAction,
) {
    if applied.insert(key, CompactString::new(tag)) {
        let _ = tx.try_send((key, action));
    }
}

pub(crate) struct AutomationEvalBatch<'a> {
    snap: &'a SystemSnapshot,
    rules: &'a [ProcessRule],
    triggers: &'a [nexus_automation::RuleTriggerEvent],
    ab_throttle_nice: i32,
    ab_out: &'a nexus_automation::AutoBalanceOutcome,
    idle_target_nice: i32,
    idle_out: &'a nexus_automation::IdleThrottleOutcome,
}

pub(crate) fn dispatch_automation_actions(
    batch: &AutomationEvalBatch<'_>,
    applied: &mut BoundedAppliedActions,
    tx: &std::sync::mpsc::SyncSender<(ProcessKey, ProcessAction)>,
) {
    let live_keys: HashSet<ProcessKey> = batch.snap.processes.iter().map(|p| p.key).collect();
    applied.prune_dead(&live_keys);

    for ev in batch.triggers {
        let rule_opt = batch.rules.iter().find(|r| r.id == ev.rule_id);
        let rule_action = rule_opt.and_then(|r| r.action);
        if rule_action == Some(ProcessActionType::ForceKill) {
            try_dispatch_action(
                applied,
                tx,
                ev.process_key,
                "rule_force_kill",
                ProcessAction::ForceKill,
            );
            continue;
        }
        let terminate = ev.disallowed
            || ev.watchdog_action == WatchdogAction::Terminate
            || rule_action == Some(ProcessActionType::Terminate);
        if terminate {
            try_dispatch_action(
                applied,
                tx,
                ev.process_key,
                "rule_terminate",
                ProcessAction::Terminate,
            );
            continue;
        }
        match rule_action {
            Some(ProcessActionType::Suspend) => {
                try_dispatch_action(
                    applied,
                    tx,
                    ev.process_key,
                    "rule_suspend",
                    ProcessAction::Suspend,
                );
            }
            Some(ProcessActionType::Resume) => {
                try_dispatch_action(
                    applied,
                    tx,
                    ev.process_key,
                    "rule_resume",
                    ProcessAction::Resume,
                );
            }
            _ => {}
        }

        if ev.watchdog_action == WatchdogAction::SetEfficiencyMode {
            try_dispatch_action(
                applied,
                tx,
                ev.process_key,
                "rule_eco_on",
                ProcessAction::SetEfficiencyMode(true),
            );
        } else if let Some(enabled) = rule_opt
            .and_then(|r| r.efficiency_mode)
            .or_else(|| (rule_action == Some(ProcessActionType::SetEfficiencyMode)).then_some(true))
        {
            let tag = if enabled {
                "rule_eco_on"
            } else {
                "rule_eco_off"
            };
            try_dispatch_action(
                applied,
                tx,
                ev.process_key,
                tag,
                ProcessAction::SetEfficiencyMode(enabled),
            );
        }

        if let Some(prio) = ev.target_priority {
            let tag = format!("rule_prio:{prio}");
            try_dispatch_action(
                applied,
                tx,
                ev.process_key,
                &tag,
                ProcessAction::SetPriority(prio),
            );
        }

        if let Some(mask) = ev.affinity_mask
            && nexus_automation::affinity_supported()
        {
            let cpus: Vec<usize> = (0..64).filter(|bit| ((mask >> bit) & 1) != 0).collect();
            if !cpus.is_empty() {
                try_dispatch_action(
                    applied,
                    tx,
                    ev.process_key,
                    "rule_affinity",
                    ProcessAction::SetAffinity(cpus),
                );
            }
        }
    }

    for r in &batch.ab_out.throttled {
        applied.remove(&r.key, "ab_restore");
        try_dispatch_action(
            applied,
            tx,
            r.key,
            "ab_throttle",
            ProcessAction::SetPriority(batch.ab_throttle_nice),
        );
    }
    for r in &batch.ab_out.restored {
        if applied.remove(&r.key, "ab_throttle") && live_keys.contains(&r.key) {
            try_dispatch_action(
                applied,
                tx,
                r.key,
                "ab_restore",
                ProcessAction::SetPriority(r.original_priority),
            );
        }
    }

    for r in &batch.idle_out.newly_throttled {
        applied.remove(&r.key, "idle_restore");
        try_dispatch_action(
            applied,
            tx,
            r.key,
            "idle_throttle",
            ProcessAction::SetPriority(batch.idle_target_nice),
        );
    }
    for r in &batch.idle_out.restored {
        if applied.remove(&r.key, "idle_throttle") && live_keys.contains(&r.key) {
            try_dispatch_action(
                applied,
                tx,
                r.key,
                "idle_restore",
                ProcessAction::SetPriority(r.original_priority),
            );
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LaunchHarnessOptions {
    pub(crate) preset_query: Option<String>,
    pub(crate) popout_skin_id: Option<String>,
    pub(crate) popout_settings: bool,
    pub(crate) text_scale: Option<u16>,
    /// `--density comfortable|compact`: the density for this run (not saved).
    pub(crate) density: Option<crate::theme::Density>,
    pub(crate) window_size: Option<(u32, u32)>,
    pub(crate) screensaver: bool,
    pub(crate) test_edit_drawer: bool,
    pub(crate) test_configure_columns: bool,
    pub(crate) test_column_catalog: bool,
    /// `--test-add-page <template>`: adds a page from the template in memory and opens it.
    pub(crate) test_add_page: Option<String>,
    /// `--test-confirm-switch`: dirty edit, then open the Dashboard page (ConfirmLeave check).
    pub(crate) test_confirm_switch: bool,
    /// `--test-export <path>`: writes the shown page's saved copy to `path` (no dialog).
    pub(crate) test_export: Option<PathBuf>,
    /// `--test-import <path>`: imports `path` as a new page (no dialog, in memory only).
    pub(crate) test_import: Option<PathBuf>,
    /// `--nexusglass`: enables opt-in NexusGlass for this run without saving prefs.
    pub(crate) nexusglass: bool,
    /// `--nexusglass-freeze`: holds the last backdrop frame behind the window.
    pub(crate) nexusglass_freeze: bool,
    /// `--style <slug>`: selects a `UiStyle` for this run without saving prefs.
    pub(crate) style_override: Option<crate::style::UiStyle>,
    /// `--settings-tab <slug>`: selects a Settings tab for this run without saving prefs.
    pub(crate) settings_tab_override: Option<SettingsTab>,
}

impl LaunchHarnessOptions {
    fn is_test_mode(&self) -> bool {
        self.preset_query.is_some()
            || self.popout_skin_id.is_some()
            || self.popout_settings
            || self.text_scale.is_some()
            || self.density.is_some()
            || self.screensaver
            || self.test_edit_drawer
            || self.test_configure_columns
            || self.test_column_catalog
            || self.test_add_page.is_some()
            || self.test_confirm_switch
            || self.test_export.is_some()
            || self.test_import.is_some()
            || self.nexusglass
            || self.nexusglass_freeze
            || self.style_override.is_some()
            || self.settings_tab_override.is_some()
    }
}

pub(crate) const HISTORY_GRACE_WINDOW: Duration = Duration::from_secs(120);
pub(crate) const HISTORY_EMERGENCY_CAP: usize = 512;

pub(crate) struct TrackedHistoryEntry {
    pub(crate) graph: CompressedHistoryGraph,
    pub(crate) last_seen: Instant,
}

pub(crate) fn prune_history_map(
    map: &mut HashMap<CompactString, TrackedHistoryEntry>,
    keep_keys: &std::collections::HashSet<CompactString>,
    now: Instant,
) {
    map.retain(|k, entry| {
        keep_keys.contains(k)
            || now.saturating_duration_since(entry.last_seen) < HISTORY_GRACE_WINDOW
    });
    if map.len() > HISTORY_EMERGENCY_CAP {
        let mut entries: Vec<(bool, Instant, CompactString)> = map
            .iter()
            .map(|(k, entry)| (keep_keys.contains(k), entry.last_seen, k.clone()))
            .collect();
        entries.sort_by_key(|(is_kept, last_seen, _)| (*is_kept, *last_seen));
        let to_remove = map.len() - HISTORY_EMERGENCY_CAP;
        for (_, _, key) in entries.into_iter().take(to_remove) {
            map.remove(&key);
        }
    }
    if map.capacity() > map.len().saturating_mul(4).max(64) {
        map.shrink_to_fit();
    }
}

pub(crate) struct GuiApp {
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) window_visible: bool,
    pub(crate) hidden_since: Option<Instant>,
    pub(crate) hidden_trimmed: bool,
    /// True while the OS reports the main window fully covered (winit `Occluded`).
    pub(crate) window_occluded: bool,
    /// True while the main window holds OS keyboard/window focus.
    pub(crate) window_focused: bool,
    /// Start time of the last main-window frame; floors the redraw interval.
    pub(crate) last_frame_start: Instant,
    pub(crate) egui_ctx: egui::Context,
    pub(crate) egui_state: Option<egui_winit::State>,
    pub(crate) painter: Painter,
    pub(crate) target_format: wgpu::TextureFormat,
    pub(crate) main_surface_transparent: bool,
    pub(crate) glass_controller: nexus_glass::GlassWindowController,
    pub(crate) last_glass_applied: Option<(bool, bool, nexus_glass::GlassConfig)>,
    /// Contrast-safe tokens for the active style; recomputed on a theme-signature miss.
    pub(crate) style_tokens: crate::style::ResolvedStyleTokens,
    pub(crate) style_spec: &'static crate::style::StyleSpec,
    pub(crate) latest_backdrop_frame: Option<Arc<nexus_glass::BackdropFrame>>,
    pub(crate) backdrop_poll_only: bool,
    pub(crate) next_egui_repaint_at: Option<Instant>,
    pub(crate) tokio_rt: tokio::runtime::Runtime,
    pub(crate) event_proxy: EventLoopProxy<UserEvent>,
    /// Earliest time an unsaved preference change was recorded (debounced write).
    pub(crate) prefs_dirty_at: Option<Instant>,
    /// True once edits to the built-in Dashboard page are saved: the saved custom tiles
    /// render instead of the Studio concept (persisted in `UserPreferences`).
    pub(crate) dashboard_uses_custom_tiles: bool,

    pub(crate) tray: Option<TrayMenuState>,
    pub(crate) _ipc_guard: Option<SingleInstanceGuard>,
    pub(crate) prefs_path: PathBuf,
    pub(crate) preferred_interval_ms: u64,
    pub(crate) show_popout_overlay: bool,
    pub(crate) popout_settings_open: bool,
    pub(crate) elevation_notice_dismissed: bool,
    pub(crate) popout_hovered: bool,
    pub(crate) popout_window: Option<Arc<Window>>,
    pub(crate) popout_egui_ctx: egui::Context,
    pub(crate) popout_egui_state: Option<egui_winit::State>,
    pub(crate) popout_painter: Option<Painter>,
    pub(crate) window_size: (u32, u32),
    pub(crate) popout_pos_x: Option<i32>,
    pub(crate) popout_pos_y: Option<i32>,
    pub(crate) popout_last_skin_size: Option<(u32, u32)>,
    pub(crate) popout_pos_dirty_at: Option<Instant>,
    pub(crate) popout_frame_count: u64,
    pub(crate) popout_screenshot_mode: bool,
    pub(crate) last_tint_mode: DisplayMode,
    pub(crate) new_rule_pattern: String,
    pub(crate) new_rule_cpu_threshold: f64,

    pub(crate) app: TaskManagerApp,
    pub(crate) active_view: GuiView,
    pub(crate) perf_subtab: PerfSubTab,
    pub(crate) scroll_to_perf_subtab: bool,
    pub(crate) sysinfo_category: SysInfoCategory,
    pub(crate) selected_pid: Option<i32>,
    pub(crate) scroll_to_selected_pid: bool,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) snapshot: Arc<SystemSnapshot>,
    pub(crate) ui_inbox: tokio::sync::watch::Receiver<Arc<SystemSnapshot>>,
    pub(crate) _cadence_lease: CadenceLease,
    pub(crate) cadence_coord: CadenceCoordinator,
    pub(crate) last_lease_state: (Duration, DomainMask),
    pub(crate) cached_theme_state: Option<(CachedThemeSignature, ThemePresetMetadata, Color32)>,

    // Multi-Series Performance Telemetry History
    pub(crate) perf_cpu_user_history: CompressedHistoryGraph,
    pub(crate) perf_cpu_sys_history: CompressedHistoryGraph,
    pub(crate) perf_mem_history: CompressedHistoryGraph,
    pub(crate) perf_gpu_history: CompressedHistoryGraph,
    pub(crate) perf_npu_history: CompressedHistoryGraph,
    pub(crate) perf_pkg_watts_history: CompressedHistoryGraph,
    pub(crate) perf_cpu_watts_history: CompressedHistoryGraph,
    pub(crate) perf_gpu_watts_history: CompressedHistoryGraph,
    pub(crate) perf_ane_watts_history: CompressedHistoryGraph,
    pub(crate) perf_dram_watts_history: CompressedHistoryGraph,
    pub(crate) perf_thermal_history: CompressedHistoryGraph,
    pub(crate) perf_disk_read_history: CompressedHistoryGraph,
    pub(crate) perf_disk_write_history: CompressedHistoryGraph,
    pub(crate) perf_net_down_history: CompressedHistoryGraph,
    pub(crate) perf_net_up_history: CompressedHistoryGraph,
    pub(crate) perf_core_sparklines: Vec<VecDeque<f64>>,
    // 60-sample mini sparkline buffers for the Performance master rail
    pub(crate) perf_cpu_sparkline: VecDeque<f32>,
    pub(crate) perf_mem_sparkline: VecDeque<f32>,
    pub(crate) perf_disk_sparkline: VecDeque<f32>,
    pub(crate) perf_net_sparkline: VecDeque<f32>,
    pub(crate) perf_gpu_sparkline: VecDeque<f32>,
    pub(crate) perf_npu_sparkline: VecDeque<f32>,
    pub(crate) perf_energy_sparkline: VecDeque<f32>,
    pub(crate) perf_thermal_sparkline: VecDeque<f32>,

    // Dashboard page edit mode (Edit Page spec, "Edit mode state machine") & tile histories
    pub(crate) page_editor: crate::pages::edit::PageEditor<EditIntent>,
    /// What the right drawer shows while editing: the page settings or one tile.
    pub(crate) page_drawer: Option<PageDrawer>,
    /// The row Add Row and Add Title insert below. `None` appends at the end.
    pub(crate) selected_row: Option<crate::pages::model::NodeId>,
    /// Set when a Quit intent completes after a Save or Discard prompt.
    pub(crate) pending_quit: bool,
    /// Every listed page and `index.json` (PR 7). Edits stage in `page_editor` and reach the
    /// library and `pages/<id>.json` only through Save. The legacy `page_engine` is frozen
    /// and still written to preferences for downgrade safety.
    pub(crate) page_library: crate::pages::library::PageLibrary,
    /// The page the Dashboard view (`Destination::Summary`) shows, and the one an open edit
    /// session belongs to.
    pub(crate) active_page: crate::pages::model::PageId,
    pub(crate) page_dialog: Option<PageDialog>,
    /// Error from the last page action (add, rename, move, hide, reset, delete).
    pub(crate) page_action_error: Option<String>,
    /// The open export or import file dialog, at most one.
    pub(crate) page_file_dialog: Option<PendingPageFileDialog>,
    pub(crate) face_registry: crate::pages::registry::FaceRegistry,
    /// Render view-model of the staged page while editing, else of `dashboard_page`. Rebuilt
    /// on page change and on discovery change
    /// (`page_view_sig`), never per frame (Edit Page spec, risk 8).
    pub(crate) page_view: Arc<crate::pages::view::ResolvedPage>,
    pub(crate) page_view_sig: Option<u64>,
    pub(crate) tile_histories: HashMap<CompactString, TrackedHistoryEntry>,
    pub(crate) sensor_histories: HashMap<CompactString, TrackedHistoryEntry>,
    pub(crate) last_history_prune_at: Instant,
    /// The health report of the snapshot with this `sampled_at_ns`, scored once per tick
    /// (toolbar chip, health gauge and host summary share it).
    pub(crate) health_cache: Option<(u64, Arc<nexus_core::SystemHealthReport>)>,
    /// Top-5 CPU process indices cached once per snapshot (`(sampled_at_ns, [idx; 5], count)`).
    pub(crate) top_cpu_cache: Option<(u64, [usize; 5], usize)>,
    pub(crate) picker_search: String,
    /// Discovered sensors, kinds and lowercased search keys for the tile drawer picker. Built
    /// once per discovery change or tile, never per frame.
    pub(crate) picker_cache: Option<Arc<PickerCache>>,
    /// Shown after a Save that wrote the page but not the index.
    pub(crate) page_save_warning: Option<String>,
    pub(crate) picker_pattern: String,
    pub(crate) picker_bind_target: crate::pages::model::BindingRole,
    pub(crate) color_wheel: ColorWheelState,
    pub(crate) saved_custom_presets: Vec<ThemePresetMetadata>,

    // Modals & Overlays
    pub(crate) command_palette_open: bool,
    /// Instrument Console: the user collapsed the sidebar to the icon rail (session-only).
    pub(crate) sidebar_user_collapsed: bool,
    /// Bento Studio: the rail is pinned open (session-only).
    pub(crate) sidebar_pinned: bool,
    /// Animated sidebar outer width and its spring velocity.
    pub(crate) sidebar_anim_w: f32,
    pub(crate) sidebar_anim_v: f32,
    /// Last frame's sidebar rect, for Bento hover-to-expand.
    pub(crate) sidebar_last_rect: Option<Rect>,
    pub(crate) command_palette_query: String,
    pub(crate) welcome_seen: bool,
    pub(crate) welcome_tour: WelcomeTourState,
    pub(crate) screensaver_active: bool,
    pub(crate) screensaver_last_pointer_activity: Instant,
    pub(crate) last_snapshot_received_at: Instant,
    pub(crate) shared_telemetry: Arc<parking_lot::Mutex<SharedScreensaverTelemetry>>,

    // Companion Remote Server & Opt-In Bridges
    pub(crate) remote_server: Option<RemoteServerHandle>,
    pub(crate) remote_allow_cgnat: bool,
    pub(crate) remote_advertise_bonjour: bool,
    pub(crate) sensor_ai: SensorAndAiSettings,

    // Flight Recorder & DB
    pub(crate) flight_recorder: VecDeque<Arc<SystemSnapshot>>,
    pub(crate) scrub_index: Option<usize>,
    pub(crate) snapshot_db: SnapshotDatabase,
    pub(crate) baseline_snapshot: Option<Arc<SystemSnapshot>>,
    pub(crate) last_diff_summary: String,
    pub(crate) last_snapshot_diff: Option<nexus_disk::SnapshotDiff>,
    pub(crate) trace_recorder: NexusTraceRecorder,
    pub(crate) trace_player: Option<NexusTracePlayer>,
    pub(crate) trace_path_input: String,
    pub(crate) trace_saved_files: Vec<PathBuf>,
    pub(crate) shutdown_done: bool,

    // Automation & Services
    pub(crate) gaming_mode: GamingModeService,
    pub(crate) rules_engine: RulesEngine,
    pub(crate) autobalance: AutoBalanceService,
    pub(crate) idle_throttle: IdleThrottleService,
    pub(crate) quiet_hours: QuietHoursService,
    pub(crate) perf_profiles: PerformanceProfileService,
    pub(crate) mem_reclaim: MemoryReclaimService,
    pub(crate) action_coord: ActionCoordinator,
    pub(crate) action_status: String,
    pub(crate) eco_qos_rx: Option<std::sync::mpsc::Receiver<String>>,
    pub(crate) file_lock_finder: FileLockFinderState,
    pub(crate) pending_dropped_paths: Vec<PathBuf>,
    pub(crate) confirm_skips: crate::confirm::ConfirmSkips,
    pub(crate) pending_confirm: Option<PendingConfirm>,
    pub(crate) priority_dialog: Option<PriorityDialog>,
    pub(crate) affinity_dialog: Option<AffinityDialog>,
    pub(crate) automation_auto_execute: bool,
    pub(crate) sleep_preventing: bool,
    pub(crate) alerts_cpu_thresh: f64,
    pub(crate) alerts_mem_thresh: f64,
    pub(crate) alerts_temp_thresh: f64,
    pub(crate) alerts_disk_thresh: f64,
    pub(crate) alerts_webhook_buf: String,
    pub(crate) preset_json_buf: String,
    pub(crate) auto_config_shared: Arc<Mutex<SharedAutomationConfig>>,
    pub(crate) auto_runtime_shared: Arc<Mutex<AutomationRuntimeState>>,

    // Async Platform & Wireless Caches
    pub(crate) platform_cache: PlatformDataCache,
    pub(crate) wifi_async_slot: Arc<Mutex<Option<WirelessScanReport>>>,
    pub(crate) lan_async_slot: Arc<Mutex<Option<LanRadarReport>>>,
    pub(crate) wallpaper_rgb_slot: Arc<Mutex<Option<Vec<u8>>>>,

    // Disk Space Subviews
    pub(crate) disk_subtab: DiskSubTab,
    pub(crate) disk_report: Arc<DiskScanReport>,
    pub(crate) disk_blobs: Vec<GpuDiskBlob>,
    pub(crate) disk_shader_mode: i32,
    pub(crate) disk_patterned: bool,
    pub(crate) disk_scan_rx: Option<std::sync::mpsc::Receiver<DiskScanUpdate>>,
    pub(crate) disk_scan_cancel: Arc<AtomicBool>,
    pub(crate) disk_scanning: bool,
    pub(crate) disk_scan_started: bool,
    pub(crate) disk_scan_progress: f32,
    pub(crate) disk_scan_completion: f32,
    pub(crate) disk_scan_completed_at: Option<Instant>,
    pub(crate) disk_water_level: f32,
    pub(crate) disk_omissions: DiskScanOmissions,
    pub(crate) disk_selected_category: Option<DiskCategory>,
    pub(crate) disk_hovered_category: Option<DiskCategory>,
    pub(crate) disk_scan_path_input: String,
    pub(crate) storage_inspector: Vec<StorageInspectorEntry>,
    pub(crate) proc_details: crate::process_details::DetailsCache,
    pub(crate) storage_inspector_slot: Arc<Mutex<Option<Vec<StorageInspectorEntry>>>>,
    pub(crate) storage_inspector_loading: bool,
    pub(crate) treemap_rects: Vec<TreemapRect>,
    pub(crate) treemap_last_size: Option<Vec2>,
    pub(crate) dup_groups_slot: Arc<Mutex<Vec<DuplicateGroup>>>,
    pub(crate) dup_scanning: bool,
    pub(crate) disk_store: DiskSnapshotStore,
    pub(crate) disk_snapshots: Vec<DiskSnapshotInfo>,
    pub(crate) disk_diff: Option<DiskSnapshotDiff>,
    pub(crate) edr_headroom: f32,
    pub(crate) bench_state: Arc<Mutex<BenchmarkUiState>>,
    pub(crate) bench_cancel: Arc<AtomicBool>,
    pub(crate) bench_history_filter: Option<BenchmarkCategory>,
    pub(crate) benchmark_subtab: BenchmarkSubTab,

    pub(crate) start_instant: Instant,
    pub(crate) last_frame_instant: Instant,
    pub(crate) frame_count: u64,
    pub(crate) screenshot_out: Option<PathBuf>,
    pub(crate) screenshot_saved: bool,
    /// Screenshot runs only: the page layout measured on the last frame (page margin, first
    /// card padding), printed when the screenshot is taken.
    pub(crate) layout_probe: String,
    pub(crate) auto_exit_ms: Option<u64>,
    pub(crate) skip_save_prefs: bool,
    pub(crate) update: crate::update_ui::UpdateController,
}

impl GuiApp {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        proxy: EventLoopProxy<UserEvent>,
        ipc_guard: Option<SingleInstanceGuard>,
        shared_telemetry: Arc<parking_lot::Mutex<SharedScreensaverTelemetry>>,
        screenshot_out: Option<PathBuf>,
        screenshot_redact: bool,
        auto_exit_ms: Option<u64>,
        initial_view: GuiView,
        initial_disk_mode: i32,
        harness: LaunchHarnessOptions,
    ) -> Self {
        let tokio_rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio current_thread runtime");

        let prefs_path = UserPreferences::default_path();
        let mut saved_prefs = UserPreferences::load_or_default(&prefs_path);
        let preferred_interval_ms = saved_prefs.update_interval_ms.clamp(100, 10_000);

        let collector = Arc::new(MacCollector::new());
        let _ = collector.collect();
        std::thread::sleep(Duration::from_millis(120));
        let mut initial_snap_raw = collector.collect();
        if screenshot_redact {
            crate::views::redact::sanitize_snapshot(&mut initial_snap_raw);
        }
        let initial_snap = Arc::new(initial_snap_raw);

        let initial_domains = DomainMask::CPU_MEM_GPU
            | DomainMask::SOC_POWER
            | DomainMask::THERMALS
            | DomainMask::DISK_NET_IO
            | DomainMask::PROCESSES;
        let initial_interval = Duration::from_millis(preferred_interval_ms);
        let cadence_coord = CadenceCoordinator::new();
        let cadence_lease = cadence_coord.acquire_lease(initial_interval, initial_domains);
        let (publisher, hub) = SnapshotHub::new(Arc::clone(&initial_snap));
        let mut sched_rx = cadence_coord.subscribe_schedule();

        // 1. Collector Loop Thread
        let bg_collector = Arc::clone(&collector);
        let col_proxy = proxy.clone();
        std::thread::spawn(move || {
            loop {
                let (opt_interval, domains) = *sched_rx.borrow_and_update();
                let sleep_dur = opt_interval.unwrap_or(Duration::from_millis(1000));
                std::thread::sleep(sleep_dur.max(Duration::from_millis(100)));
                let effective_domains = if domains.is_empty() {
                    DomainMask::CPU_MEM_GPU
                } else {
                    domains
                };
                let next_snap = Arc::new(bg_collector.collect_with_domains(effective_domains));
                publisher.publish(next_snap);
                let _ = col_proxy.send_event(UserEvent::SnapshotReady);
            }
        });

        // 2. Shared Automation State & Rules Engine
        let mut rules_engine = RulesEngine::new();
        for rule in &saved_prefs.rules {
            rules_engine.add_rule(rule.clone());
        }
        let auto_config_shared = Arc::new(Mutex::new(SharedAutomationConfig {
            rules: saved_prefs.rules.clone(),
            autobalance_enabled: saved_prefs.autobalance_enabled,
            idle_throttle_enabled: saved_prefs.idle_throttle_enabled,
            auto_execute: saved_prefs.automation_auto_execute,
            sleep_manual_override: saved_prefs.sleep_prevention_enabled,
            quiet_hours_enabled: saved_prefs.quiet_hours_enabled,
            quiet_hours_start: saved_prefs.quiet_hours_start.clone(),
            quiet_hours_end: saved_prefs.quiet_hours_end.clone(),
            alerts_cpu_threshold: saved_prefs.alerts_cpu_threshold,
            alerts_mem_threshold: saved_prefs.alerts_mem_threshold,
            alerts_temp_threshold: saved_prefs.alerts_temp_threshold,
            alerts_disk_threshold: saved_prefs.alerts_disk_threshold,
            alerts_webhook_url: saved_prefs.alerts_webhook_url.clone(),
        }));
        let auto_runtime_shared = Arc::new(Mutex::new(AutomationRuntimeState::default()));

        // Wire `SnapshotHub::storage_rx` -> rolling `telemetry.db` SQLite history store
        let mut storage_rx = hub.storage_rx;
        let st_runtime = Arc::clone(&auto_runtime_shared);
        let in_memory_telemetry = screenshot_redact || screenshot_out.is_some();
        std::thread::spawn(move || {
            let store = if in_memory_telemetry {
                MetricsHistoryStore::open_in_memory().ok()
            } else {
                MetricsHistoryStore::open_path(&default_telemetry_db_path())
                    .or_else(|_| MetricsHistoryStore::open_in_memory())
                    .ok()
            };
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok();
            if let (Some(db), Some(rt)) = (store, rt) {
                rt.block_on(async move {
                    let mut last_write_ms: i64 = 0;
                    let mut last_rollup_ms: i64 = 0;
                    let mut writes_since_prune: u32 = 0;
                    let mut cached_cnt = db.row_count().unwrap_or(0);
                    while let Some(snap) = storage_rx.recv().await {
                        let now_ms = now_unix_ms();
                        if last_write_ms != 0 && now_ms.saturating_sub(last_write_ms) < 10_000 {
                            continue;
                        }
                        last_write_ms = now_ms;
                        if db.insert_snapshot(&snap, now_ms).is_ok() {
                            cached_cnt = cached_cnt.saturating_add(1);
                            writes_since_prune += 1;
                            if writes_since_prune >= 60 {
                                writes_since_prune = 0;
                                let _ = db.prune_to_max_rows(20_000);
                                if let Ok(cnt) = db.row_count() {
                                    cached_cnt = cnt;
                                }
                            }
                            st_runtime
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .storage_rows_written = cached_cnt;
                        }
                        if last_rollup_ms == 0 || now_ms.saturating_sub(last_rollup_ms) >= 30_000 {
                            let now_secs = now_ms / 1000;
                            if db.record_process_rollup_snapshot(now_secs, &snap).is_ok() {
                                last_rollup_ms = now_ms;
                            }
                        }
                    }
                });
            }
        });

        // Wire `SnapshotHub::automation_rx` -> `RulesEngine`, `AutoBalance`, `IdleThrottle`,
        // `SleepPreventionService` (`caffeinate -di`), `QuietHoursService`, and `AlertsService`
        let (auto_act_tx, auto_act_rx) =
            std::sync::mpsc::sync_channel::<(ProcessKey, ProcessAction)>(256);
        let rt_act_bg = Arc::clone(&auto_runtime_shared);
        let act_proxy = proxy.clone();
        std::thread::spawn(move || {
            let coord = ActionCoordinator::new();
            while let Ok((key, action)) = auto_act_rx.recv() {
                let record = match coord.execute_action(&key, action.clone(), false) {
                    Ok(receipt) => AutomationActionRecord {
                        succeeded: true,
                        pid: receipt.pid,
                        process_name: receipt.process_name.to_string(),
                        action: receipt.action,
                        detail: receipt.detail,
                    },
                    Err(ActionError::Refused { pid, reason }) => AutomationActionRecord {
                        succeeded: false,
                        pid,
                        process_name: "process".to_string(),
                        action: format!("{action:?}"),
                        detail: format!("Refused: {reason}"),
                    },
                    Err(err) => AutomationActionRecord {
                        succeeded: false,
                        pid: key.pid,
                        process_name: "process".to_string(),
                        action: format!("{action:?}"),
                        detail: crate::confirm::describe_error(&err),
                    },
                };
                {
                    let mut st = rt_act_bg.lock().unwrap_or_else(|e| e.into_inner());
                    st.recent_automation_actions.push(record);
                    if st.recent_automation_actions.len() > 20 {
                        let drop_n = st.recent_automation_actions.len() - 20;
                        st.recent_automation_actions.drain(..drop_n);
                    }
                }
                let _ = act_proxy.send_event(UserEvent::Wake);
            }
        });

        let mut auto_rx = hub.automation_rx;
        let cfg_bg = Arc::clone(&auto_config_shared);
        let rt_bg = Arc::clone(&auto_runtime_shared);
        let is_headless_screenshot = screenshot_out.is_some();
        std::thread::spawn(move || {
            let mut r_engine = RulesEngine::new();
            let mut ab = AutoBalanceService::default();
            let mut idle = IdleThrottleService::default();
            let mut sleep_svc = SleepPreventionService::new(is_headless_screenshot);
            let mut qh = QuietHoursService::default();
            let mut alerts = AlertsService::default();
            let mut applied_actions = BoundedAppliedActions::new(MAX_APPLIED_AUTOMATION_ACTIONS);

            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok();
            if let Some(rt) = rt {
                rt.block_on(async move {
                    while let Some(snap) = auto_rx.recv().await {
                        let cfg = cfg_bg.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        r_engine.rules = cfg.rules;
                        ab.enabled = cfg.autobalance_enabled;
                        idle.enabled = cfg.idle_throttle_enabled;
                        qh.enabled = cfg.quiet_hours_enabled;
                        qh.start_hhmm = cfg.quiet_hours_start;
                        qh.end_hhmm = cfg.quiet_hours_end;
                        alerts.cpu_alert_threshold = cfg.alerts_cpu_threshold;
                        alerts.mem_alert_threshold = cfg.alerts_mem_threshold;
                        alerts.temp_celsius_threshold = cfg.alerts_temp_threshold;
                        alerts.disk_alert_threshold = cfg.alerts_disk_threshold;
                        alerts.webhook_url = cfg.alerts_webhook_url;

                        let now_ms = now_unix_ms();
                        let qh_active = qh.evaluate_now();
                        let triggers = r_engine.evaluate_with_watchdogs(&snap, now_ms);
                        let ab_out = ab.evaluate_cycle(&snap, None, now_ms);
                        let idle_out = idle.evaluate(&snap, None, now_ms);
                        if cfg.auto_execute {
                            let batch = AutomationEvalBatch {
                                snap: &snap,
                                rules: &r_engine.rules,
                                triggers: &triggers,
                                ab_throttle_nice: ab.throttle_nice,
                                ab_out: &ab_out,
                                idle_target_nice: idle.target_nice,
                                idle_out: &idle_out,
                            };
                            dispatch_automation_actions(&batch, &mut applied_actions, &auto_act_tx);
                        } else {
                            applied_actions.clear();
                        }
                        sleep_svc.manual_override = cfg.sleep_manual_override;
                        let sleep_on = sleep_svc.evaluate(&snap, &r_engine.rules);
                        let fired = alerts.evaluate_with_state(&snap, now_ms, qh_active);
                        for al in &fired {
                            if !al.suppressed_by_quiet_hours && al.webhook_url.is_some() {
                                let _ = AlertsService::deliver_webhook(al);
                            }
                        }
                        let mut st = rt_bg.lock().unwrap_or_else(|e| e.into_inner());
                        st.active_rule_triggers = triggers;
                        st.recent_alerts = alerts.history.clone();
                        st.quiet_hours_active = qh_active;
                        st.sleep_preventing = sleep_on;
                        st.autobalance_throttled_count =
                            ab.active_throttles.len() + ab_out.throttled.len();
                        st.idle_throttled_count = idle.throttled_count();
                    }
                    drop(sleep_svc);
                });
            }
        });

        // 3. Non-blocking Desktop Wallpaper Luminance Thread (BT.601)
        let wallpaper_rgb_slot: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
        if screenshot_out.is_none() {
            let wp_slot = Arc::clone(&wallpaper_rgb_slot);
            std::thread::spawn(move || {
                loop {
                    if let Some(rgb8) = sample_wallpaper_rgb8() {
                        *wp_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rgb8);
                    }
                    std::thread::sleep(Duration::from_secs(30));
                }
            });
        }

        let egui_ctx = egui::Context::default();
        configure_bundled_fonts(&egui_ctx);
        let popout_egui_ctx = egui::Context::default();
        let mut update = crate::update_ui::UpdateController::new(egui_ctx.clone());
        if screenshot_out.is_none() && auto_exit_ms.is_none() && !harness.is_test_mode() {
            update.start_auto_check();
        }

        let painter = tokio_rt.block_on(Painter::new(
            egui_ctx.clone(),
            default_wgpu_configuration(),
            true,
            egui_wgpu::RendererOptions::default(),
        ));

        let mut app = TaskManagerApp::new();
        if let Some(wp) = saved_prefs.workspace_profile.take() {
            app.page_engine = wp.page;
        } else {
            let profile_path = app_support_dir().join("workspace_profile.json");
            if let Ok(wp) = WorkspaceProfile::load_from(&profile_path) {
                app.page_engine = wp.page;
            }
        }
        saved_prefs.apply_to_theme(&mut app.theme);
        if let Some(style) = harness.style_override {
            app.theme.ui_style = style;
            app.theme.sync_instrument_style();
            if harness.preset_query.is_none() {
                app.theme.glass_preset = style.manifest().paired_preset;
                app.theme.custom_preset = None;
            }
        }
        // OS reduced transparency is honored at runtime by `effective_nexusglass_enabled()`;
        // the saved preference is never overwritten.
        if harness.nexusglass && !app.theme.os_reduced_transparency {
            app.theme.nexusglass_enabled = true;
        }
        if harness.nexusglass_freeze {
            app.theme.nexusglass_freeze_behind = true;
        }
        if let Some(ref q) = harness.preset_query {
            let ql = q.trim().to_ascii_lowercase();
            if let Some(matched) = CrystalGlassPreset::ALL.into_iter().find(|p| {
                let m = p.metadata();
                m.id.eq_ignore_ascii_case(&ql) || m.name.eq_ignore_ascii_case(&ql)
            }) {
                app.theme.glass_preset = matched;
                app.theme.custom_preset = None;
            }
        }
        let mut popout_forced = false;
        if let Some(ref skin_id) = harness.popout_skin_id {
            app.theme.active_skin_id =
                CompactString::from(nexus_core::canonical_popout_skin_id(skin_id));
            app.theme.popout_mode = PopoutMode::Normal;
            popout_forced = true;
        }
        if let Some(pct) = harness.text_scale {
            app.theme.text_size_percent = clamp_text_size_percent(pct);
        }
        if let Some(d) = harness.density {
            app.theme.density = d;
        }
        crate::theme::spacing::apply_to_ctx(&egui_ctx, app.theme.density);
        let active_meta = app.theme.active_preset_metadata();
        egui_ctx.set_zoom_factor(
            (f32::from(app.theme.text_size_percent) / 100.0)
                * active_meta.font_size_multiplier.clamp(0.75, 2.0),
        );

        let default_scan_dir = if screenshot_redact {
            #[cfg(target_os = "macos")]
            {
                Some(PathBuf::from("/System/Applications"))
            }
            #[cfg(not(target_os = "macos"))]
            {
                Some(PathBuf::from("/usr"))
            }
        } else {
            None
        };
        let fallback_dir = std::env::current_dir()
            .ok()
            .filter(|p| p.exists())
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(PathBuf::from)
                    .filter(|p| p.exists())
            })
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    PathBuf::from("C:\\")
                } else {
                    PathBuf::from("/")
                }
            });
        let scan_target = default_scan_dir
            .filter(|p| p.exists())
            .unwrap_or(fallback_dir);
        let disk_report = Arc::new(empty_disk_report(&scan_target));
        let disk_blobs = build_disk_shader_blobs(&disk_report);
        let (vol_total, _vol_avail, vol_used) =
            statvfs_volume_bytes(&scan_target).unwrap_or((1, 0, 0));
        let disk_water_level = if vol_total > 0 {
            (vol_used as f32 / vol_total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let snapshot_db = SnapshotDatabase::open_in_memory().expect("in-memory SnapshotDatabase");
        let _ = snapshot_db.save_snapshot("Initial Launch Baseline", &initial_snap);

        let disk_store = if screenshot_redact || screenshot_out.is_some() {
            DiskSnapshotStore::open_in_memory().expect("in-memory disk snapshot store")
        } else {
            DiskSnapshotStore::open_path(&default_disk_snapshots_db_path())
                .or_else(|_| DiskSnapshotStore::open_in_memory())
                .expect("disk snapshot store")
        };
        let disk_snapshots = disk_store.list_disk_snapshots(None).unwrap_or_default();

        // Startup crash-journal recovery check (Gaming Mode)
        let journal_path = app_support_dir().join("gaming-mode-journal.json");
        let action_coord = ActionCoordinator::new();
        let initial_status = match GamingModeService::recover_from_crash_journal(
            &journal_path,
            &initial_snap,
            Some(&action_coord),
            screenshot_out.is_some(),
        ) {
            Ok(rec) if rec.total_in_journal > 0 => format!(
                "Crash journal recovered {} valid receipt(s), discarded {} stale PID(s).",
                rec.valid_restores.len(),
                rec.discarded_stale_count
            ),
            _ => String::new(),
        };

        let mut platform_cache = PlatformDataCache::new();
        {
            let wake_proxy = proxy.clone();
            platform_cache.set_telemetry_wake_callback(Arc::new(move || {
                let _ = wake_proxy.send_event(UserEvent::Wake);
            }));
        }
        platform_cache.process_columns = saved_prefs.process_columns.clone();
        crate::table_header::merge_catalog(&mut platform_cache.process_columns);
        platform_cache.app_columns = saved_prefs.app_columns.clone();
        if harness.test_column_catalog {
            platform_cache.column_catalog_open = true;
        }
        if harness.test_configure_columns {
            platform_cache.process_columns_open = true;
            platform_cache.app_columns_open = true;
        }
        if screenshot_redact {
            platform_cache.apply_screenshot_redaction();
        } else {
            platform_cache.hardware = Some(std::borrow::Cow::Borrowed(collect_system_hardware()));
        }
        let _ = platform_cache.ensure_hardware();
        platform_cache.ensure_loaded_sync_for_view(initial_view);
        if initial_view == GuiView::Dest(Destination::DiskSpace) {
            platform_cache.ensure_volumes();
        }

        let wifi_async_slot: Arc<Mutex<Option<WirelessScanReport>>> = Arc::new(Mutex::new(None));
        let lan_async_slot: Arc<Mutex<Option<LanRadarReport>>> = Arc::new(Mutex::new(None));
        if initial_view == GuiView::WirelessRadar {
            trigger_wireless_scans(
                Arc::clone(&wifi_async_slot),
                Arc::clone(&lan_async_slot),
                &mut platform_cache,
            );
        }

        app.process_table.show_filter = saved_prefs.process_show_filter;
        app.process_table.set_tree(saved_prefs.process_tree_mode);
        let preset_json_buf = app.theme.export_active_preset_json().unwrap_or_default();
        let mut color_wheel = ColorWheelState::new();
        color_wheel.sync_from_meta(&active_meta);
        let saved_custom_presets = saved_prefs.saved_custom_presets.clone();
        let skip_save_prefs =
            screenshot_out.is_some() || screenshot_redact || harness.is_test_mode();

        // Page store cutover (Edit Page spec, PR 5). Test and screenshot runs never write, so a
        // harness run cannot freeze a real data folder's legacy layout into `pages/`.
        let pages_dir = crate::pages::store::pages_dir_for(&prefs_path);
        let face_registry = crate::pages::registry::FaceRegistry::builtin();
        let page_startup = crate::pages::store::startup(
            &pages_dir,
            &app.page_engine,
            &face_registry,
            !skip_save_prefs,
        );
        for note in &page_startup.notes {
            eprintln!("nexus: pages: {note}");
        }
        let (page_library, library_notes) = crate::pages::library::PageLibrary::open(
            &pages_dir,
            !skip_save_prefs,
            &page_startup,
            &face_registry,
        );
        for note in &library_notes {
            eprintln!("nexus: pages: {note}");
        }
        let active_page = page_library.start_page();
        let screensaver_active = harness.screensaver;

        let mut idle_throttle = IdleThrottleService::default();
        idle_throttle.enabled = saved_prefs.idle_throttle_enabled;
        let mut quiet_hours = QuietHoursService::default();
        quiet_hours.enabled = saved_prefs.quiet_hours_enabled;
        quiet_hours.start_hhmm = saved_prefs.quiet_hours_start;
        quiet_hours.end_hhmm = saved_prefs.quiet_hours_end;

        shared_telemetry.lock().update_from_snapshot(&initial_snap);

        let popout_screenshot_mode = popout_forced && screenshot_out.is_some();
        let last_tint_mode = match app.theme.display_mode {
            DisplayMode::Color | DisplayMode::Mono => DisplayMode::Green,
            other => other,
        };

        let sensor_ai = SensorAndAiSettings {
            hwinfo_bridge_enabled: saved_prefs.hwinfo_bridge_enabled,
            lhm_bridge_enabled: saved_prefs.lhm_bridge_enabled,
            lhm_bridge_url: if saved_prefs.lhm_bridge_url.trim().is_empty() {
                "http://127.0.0.1:8085/data.json".to_string()
            } else {
                saved_prefs.lhm_bridge_url.clone()
            },
            ai_mcp_enabled: saved_prefs.ai_mcp_enabled,
            screenshot_redact,
        };
        let welcome_open =
            !saved_prefs.welcome_seen && screenshot_out.is_none() && !harness.is_test_mode();
        set_sensor_bridge_config(SensorBridgeConfig {
            hwinfo_enabled: sensor_ai.hwinfo_bridge_enabled,
            lhm_enabled: sensor_ai.lhm_bridge_enabled,
            lhm_url: sensor_ai.lhm_bridge_url.clone(),
        });

        let (initial_tokens, initial_spec) = resolve_theme_tokens(
            &app.theme,
            quantize_opacity_floor(app.theme.luminance_analyzer.current_opacity_floor),
            crate::theme::os_prefers_reduced_motion(),
            crate::theme::os_on_battery_power(),
            true,
        );
        let mut app_obj = Self {
            window: None,
            prefs_dirty_at: None,
            dashboard_uses_custom_tiles: saved_prefs.dashboard_uses_custom_tiles,
            window_visible: true,
            hidden_since: None,
            hidden_trimmed: false,
            window_occluded: false,
            window_focused: true,
            last_frame_start: Instant::now(),
            egui_ctx,
            egui_state: None,
            painter,
            target_format: wgpu::TextureFormat::Bgra8Unorm,
            main_surface_transparent: true,
            glass_controller: nexus_glass::GlassWindowController::new(),
            last_glass_applied: None,
            style_tokens: initial_tokens,
            style_spec: initial_spec,
            latest_backdrop_frame: None,
            backdrop_poll_only: false,
            next_egui_repaint_at: None,
            tokio_rt,
            event_proxy: proxy,
            tray: None,
            _ipc_guard: ipc_guard,
            prefs_path,
            preferred_interval_ms,
            show_popout_overlay: popout_forced || saved_prefs.popout_mode != PopoutMode::Off,
            popout_settings_open: harness.popout_settings,
            elevation_notice_dismissed: false,
            popout_hovered: false,
            popout_window: None,
            popout_egui_ctx,
            popout_egui_state: None,
            popout_painter: None,
            window_size: harness.window_size.unwrap_or((1280, 820)),
            popout_pos_x: saved_prefs.popout_pos_x,
            popout_pos_y: saved_prefs.popout_pos_y,
            popout_last_skin_size: None,
            popout_pos_dirty_at: None,
            popout_frame_count: 0,
            popout_screenshot_mode,
            last_tint_mode,
            new_rule_pattern: "*Helper*".to_string(),
            new_rule_cpu_threshold: 5.0,
            app,
            active_view: initial_view,
            perf_subtab: PerfSubTab::default(),
            scroll_to_perf_subtab: false,
            sysinfo_category: SysInfoCategory::default(),
            selected_pid: None,
            scroll_to_selected_pid: false,
            settings_tab: harness.settings_tab_override.unwrap_or_default(),
            snapshot: Arc::clone(&initial_snap),
            ui_inbox: hub.ui_inbox,
            _cadence_lease: cadence_lease,
            cadence_coord,
            last_lease_state: (initial_interval, initial_domains),
            cached_theme_state: None,
            perf_cpu_user_history: CompressedHistoryGraph::new(256),
            perf_cpu_sys_history: CompressedHistoryGraph::new(256),
            perf_mem_history: CompressedHistoryGraph::new(256),
            perf_gpu_history: CompressedHistoryGraph::new(256),
            perf_npu_history: CompressedHistoryGraph::new(256),
            perf_pkg_watts_history: CompressedHistoryGraph::new(256),
            perf_cpu_watts_history: CompressedHistoryGraph::new(256),
            perf_gpu_watts_history: CompressedHistoryGraph::new(256),
            perf_ane_watts_history: CompressedHistoryGraph::new(256),
            perf_dram_watts_history: CompressedHistoryGraph::new(256),
            perf_thermal_history: CompressedHistoryGraph::new(256),
            perf_disk_read_history: CompressedHistoryGraph::new(256),
            perf_disk_write_history: CompressedHistoryGraph::new(256),
            perf_net_down_history: CompressedHistoryGraph::new(256),
            perf_net_up_history: CompressedHistoryGraph::new(256),
            perf_core_sparklines: Vec::new(),
            perf_cpu_sparkline: VecDeque::with_capacity(60),
            perf_mem_sparkline: VecDeque::with_capacity(60),
            perf_disk_sparkline: VecDeque::with_capacity(60),
            perf_net_sparkline: VecDeque::with_capacity(60),
            perf_gpu_sparkline: VecDeque::with_capacity(60),
            perf_npu_sparkline: VecDeque::with_capacity(60),
            perf_energy_sparkline: VecDeque::with_capacity(60),
            perf_thermal_sparkline: VecDeque::with_capacity(60),
            page_editor: crate::pages::edit::PageEditor::default(),
            page_drawer: None,
            selected_row: None,
            pending_quit: false,
            page_library,
            active_page,
            page_dialog: None,
            page_action_error: None,
            page_file_dialog: None,
            face_registry,
            page_view: Arc::default(),
            page_view_sig: None,
            tile_histories: HashMap::new(),
            sensor_histories: HashMap::new(),
            last_history_prune_at: Instant::now(),
            health_cache: None,
            top_cpu_cache: None,
            picker_search: String::new(),
            picker_cache: None,
            page_save_warning: None,
            picker_pattern: String::new(),
            picker_bind_target: crate::pages::model::BindingRole::Primary,
            color_wheel,
            saved_custom_presets,
            command_palette_open: false,
            sidebar_user_collapsed: false,
            sidebar_pinned: false,
            sidebar_anim_w: if initial_view == GuiView::Dest(Destination::Settings) {
                SIDEBAR_RAIL_W
            } else {
                SIDEBAR_CONSOLE_W
            },
            sidebar_anim_v: 0.0,
            sidebar_last_rect: None,
            command_palette_query: String::new(),
            welcome_seen: saved_prefs.welcome_seen,
            welcome_tour: WelcomeTourState::new(welcome_open),
            screensaver_active,
            screensaver_last_pointer_activity: Instant::now(),
            last_snapshot_received_at: Instant::now(),
            shared_telemetry,
            remote_server: None,
            remote_allow_cgnat: false,
            remote_advertise_bonjour: true,
            sensor_ai,
            flight_recorder: VecDeque::from([initial_snap.clone()]),
            scrub_index: None,
            snapshot_db,
            baseline_snapshot: Some(initial_snap),
            last_diff_summary:
                "Baseline captured at launch. Click 'Capture & Diff Now' to compare.".to_string(),
            last_snapshot_diff: None,
            trace_recorder: NexusTraceRecorder::new(),
            trace_player: None,
            trace_path_input: String::new(),
            trace_saved_files: if screenshot_redact {
                Vec::new()
            } else {
                list_trace_files(&default_traces_dir())
            },
            shutdown_done: false,
            update,
            gaming_mode: GamingModeService::new(journal_path),
            rules_engine,
            autobalance: AutoBalanceService {
                enabled: saved_prefs.autobalance_enabled,
                ..Default::default()
            },
            idle_throttle,
            quiet_hours,
            perf_profiles: PerformanceProfileService::with_defaults(),
            mem_reclaim: MemoryReclaimService::default(),
            action_coord,
            action_status: initial_status,
            eco_qos_rx: None,
            file_lock_finder: FileLockFinderState::default(),
            pending_dropped_paths: Vec::new(),
            confirm_skips: saved_prefs.confirm_skips,
            pending_confirm: None,
            priority_dialog: None,
            affinity_dialog: None,
            automation_auto_execute: saved_prefs.automation_auto_execute,
            sleep_preventing: saved_prefs.sleep_prevention_enabled,
            alerts_cpu_thresh: saved_prefs.alerts_cpu_threshold,
            alerts_mem_thresh: saved_prefs.alerts_mem_threshold,
            alerts_temp_thresh: saved_prefs.alerts_temp_threshold,
            alerts_disk_thresh: saved_prefs.alerts_disk_threshold,
            alerts_webhook_buf: saved_prefs
                .alerts_webhook_url
                .map(|s| s.to_string())
                .unwrap_or_default(),
            preset_json_buf,
            auto_config_shared,
            auto_runtime_shared,
            platform_cache,
            wifi_async_slot,
            lan_async_slot,
            wallpaper_rgb_slot,
            disk_subtab: DiskSubTab::default(),
            disk_report,
            disk_blobs,
            disk_shader_mode: initial_disk_mode,
            disk_patterned: false,
            disk_scan_rx: None,
            disk_scan_cancel: Arc::new(AtomicBool::new(false)),
            disk_scanning: false,
            disk_scan_started: false,
            disk_scan_progress: 0.0,
            disk_scan_completion: 0.0,
            disk_scan_completed_at: None,
            disk_water_level,
            disk_omissions: DiskScanOmissions::default(),
            disk_selected_category: None,
            disk_hovered_category: None,
            disk_scan_path_input: scan_target.display().to_string(),
            storage_inspector: Vec::new(),
            proc_details: crate::process_details::DetailsCache::default(),
            storage_inspector_slot: Arc::new(Mutex::new(None)),
            storage_inspector_loading: false,
            treemap_rects: Vec::new(),
            treemap_last_size: None,
            dup_groups_slot: Arc::new(Mutex::new(Vec::new())),
            dup_scanning: false,
            disk_store,
            disk_snapshots,
            disk_diff: None,
            edr_headroom: 1.5,
            bench_state: Arc::new(Mutex::new(if screenshot_redact {
                BenchmarkUiState::empty_redacted()
            } else {
                BenchmarkUiState::load()
            })),
            bench_cancel: Arc::new(AtomicBool::new(false)),
            bench_history_filter: None,
            benchmark_subtab: BenchmarkSubTab::default(),
            start_instant: Instant::now(),
            last_frame_instant: Instant::now(),
            frame_count: 0,
            screenshot_out,
            screenshot_saved: false,
            layout_probe: String::new(),
            auto_exit_ms,
            skip_save_prefs,
        };
        if let Some(t) = harness.test_add_page.as_deref() {
            // Harness: add a page from the template (in memory, harness runs never write)
            // and open it in Viewing.
            let tid = crate::pages::model::TemplateId(t.to_string());
            match app_obj.page_library.add_page(&tid, &app_obj.face_registry) {
                Ok(id) => app_obj.open_page(id),
                Err(e) => eprintln!("nexus: pages: --test-add-page {t}: {e}"),
            }
        }
        // The two flags below work alone (on the Dashboard page) and after --test-add-page
        // (on the added page).
        if harness.test_edit_drawer {
            // Harness: open the page editor with the tile drawer on the first tile.
            app_obj.begin_page_edit();
            app_obj.page_drawer = crate::pages::edit::first_tile_id(app_obj.active_saved_page())
                .map(PageDrawer::Tile);
        }
        if harness.test_confirm_switch {
            // Harness: a dirty edit (one Add Row) on the shown page, then a request to leave it
            // (a sidebar click on the Dashboard page, or on Performance when the Dashboard is the
            // shown page). The ConfirmLeave prompt must open and the edited page stay shown.
            app_obj.begin_page_edit();
            app_obj.page_edit_mutate(|p| crate::pages::edit::add_row(p, None));
            if app_obj.active_page_is_dashboard() {
                app_obj.leave_page_edit(EditIntent::OpenView(GuiView::Dest(
                    Destination::Performance,
                )));
            } else {
                app_obj.request_open_page(crate::pages::model::PageId(
                    crate::pages::store::DASHBOARD_PAGE_ID.to_string(),
                ));
            }
        }
        if let Some(path) = harness.test_export.as_deref() {
            // Harness: export the shown page's saved copy to `path`, skipping the dialog.
            let id = app_obj.active_page.clone();
            let result = app_obj
                .page_library
                .page(&id)
                .ok_or_else(|| "no saved page".to_string())
                .and_then(crate::pages::transfer::export_page_bytes)
                .and_then(|b| {
                    crate::pages::transfer::write_export(path, &b).map_err(|e| e.to_string())
                });
            match result {
                Ok(()) => eprintln!(
                    "nexus: pages: --test-export: wrote page `{}` to {}",
                    id.as_str(),
                    path.display()
                ),
                Err(e) => eprintln!("nexus: pages: --test-export {}: {e}", path.display()),
            }
        }
        if let Some(path) = harness.test_import.clone() {
            // Harness: import `path` through the app's import path, skipping the dialog. The
            // library is in memory only in harness runs.
            let before = app_obj.page_library.entries().len();
            let ok = app_obj.request_import_file(&path);
            eprintln!(
                "nexus: pages: --test-import {}: {} (pages {before} -> {}, shown `{}` \"{}\")",
                path.display(),
                if ok { "imported" } else { "refused" },
                app_obj.page_library.entries().len(),
                app_obj.active_page.as_str(),
                app_obj.active_saved_page().title,
            );
        }
        app_obj.refresh_page_view(true);
        app_obj.record_all_histories_from_snapshot(&Arc::clone(&app_obj.snapshot), true);
        app_obj.update_live_process_and_health_caches(&Arc::clone(&app_obj.snapshot));
        if initial_view == GuiView::Dest(Destination::DiskSpace) {
            app_obj.start_disk_scan(scan_target);
        }
        app_obj
    }

    pub(crate) fn start_disk_scan(&mut self, root: PathBuf) {
        self.disk_scan_started = true;
        self.disk_scan_cancel.store(true, AtomicOrdering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        self.disk_scan_cancel = Arc::clone(&cancel);
        self.disk_scanning = true;
        self.disk_scan_progress = 0.0;
        self.disk_scan_completion = 0.0;
        self.disk_scan_completed_at = None;
        self.disk_omissions = DiskScanOmissions {
            full_disk_access_granted: nexus_disk::probe_full_disk_access(),
            ..Default::default()
        };
        self.disk_selected_category = None;
        self.treemap_rects.clear();
        self.treemap_last_size = None;

        let (vol_total, _avail, vol_used) = statvfs_volume_bytes(&root).unwrap_or((1, 0, 0));
        self.disk_water_level = if vol_total > 0 {
            (vol_used as f32 / vol_total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let (tx, rx) = std::sync::mpsc::channel();
        self.disk_scan_rx = Some(rx);
        std::thread::spawn(move || {
            scan_directory_streaming_into_channel(&root, 5, vol_used, vol_total, tx, &cancel);
        });
    }

    pub(crate) fn poll_disk_scan_updates(&mut self) {
        if let Some(mut insp) = self
            .storage_inspector_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if self.platform_cache.screenshot_redact {
                crate::views::redact::sanitize_storage_inspector(&mut insp);
            }
            self.storage_inspector = insp;
            self.storage_inspector_loading = false;
        }

        let mut finished = false;
        if let Some(rx) = &self.disk_scan_rx {
            while let Ok(upd) = rx.try_recv() {
                let mut omissions = upd.omissions.clone();
                if self.platform_cache.screenshot_redact {
                    crate::views::redact::sanitize_disk_omissions(&mut omissions);
                }
                self.disk_omissions = omissions;
                if upd.volume_total_bytes > 0 {
                    self.disk_water_level = (upd.volume_used_bytes as f32
                        / upd.volume_total_bytes as f32)
                        .clamp(0.0, 1.0);
                }
                let denom = upd.volume_used_bytes.max(upd.scanned_bytes).max(1);
                self.disk_scan_progress = if upd.is_complete {
                    1.0
                } else {
                    (upd.scanned_bytes as f32 / denom as f32).clamp(0.02, 0.98)
                };

                if let Some(mut report) = upd.report {
                    if self.platform_cache.screenshot_redact {
                        crate::views::redact::sanitize_disk_report(&mut report);
                    }
                    self.disk_blobs = build_disk_shader_blobs(&report);
                    if self
                        .disk_store
                        .list_disk_snapshots(None)
                        .unwrap_or_default()
                        .is_empty()
                    {
                        let _ = self
                            .disk_store
                            .save_disk_snapshot(&report, Some("Launch Baseline"));
                        self.disk_snapshots = self
                            .disk_store
                            .list_disk_snapshots(None)
                            .unwrap_or_default();
                    }
                    self.disk_report = Arc::new(report);
                    self.treemap_rects.clear();
                    self.treemap_last_size = None;
                    self.disk_scanning = false;
                    self.disk_scan_completed_at = Some(Instant::now());
                    finished = true;
                } else {
                    // Update intermediate live blobs from streaming category totals
                    let total = upd.scanned_bytes.max(1);
                    let categories: Vec<CategoryTotal> = DiskCategory::ALL
                        .iter()
                        .map(|&cat| {
                            let b = upd.category_bytes[cat as usize];
                            CategoryTotal {
                                category: cat,
                                bytes: b,
                                file_count: upd.category_counts[cat as usize],
                                share_fraction: (b as f64 / total as f64) as f32,
                            }
                        })
                        .collect();
                    let report_mut = Arc::make_mut(&mut self.disk_report);
                    report_mut.total_bytes = upd.scanned_bytes;
                    report_mut.total_files = upd.file_count;
                    report_mut.categories = categories;
                    self.disk_blobs = build_disk_shader_blobs(&self.disk_report);
                }
            }
        }
        if finished {
            self.disk_scan_rx = None;
        }
        if let Some(done_at) = self.disk_scan_completed_at {
            self.disk_scan_completion = (done_at.elapsed().as_secs_f32() / 0.4).clamp(0.0, 1.0);
        }
    }

    pub(crate) fn sync_automation_config(&self) {
        let mut cfg = self
            .auto_config_shared
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cfg.rules = self.rules_engine.rules.clone();
        cfg.autobalance_enabled = self.autobalance.enabled;
        cfg.idle_throttle_enabled = self.idle_throttle.enabled;
        cfg.auto_execute = self.automation_auto_execute;
        cfg.sleep_manual_override = self.sleep_preventing;
        cfg.quiet_hours_enabled = self.quiet_hours.enabled;
        cfg.quiet_hours_start = self.quiet_hours.start_hhmm.clone();
        cfg.quiet_hours_end = self.quiet_hours.end_hhmm.clone();
        cfg.alerts_cpu_threshold = self.alerts_cpu_thresh;
        cfg.alerts_mem_threshold = self.alerts_mem_thresh;
        cfg.alerts_temp_threshold = self.alerts_temp_thresh;
        cfg.alerts_disk_threshold = self.alerts_disk_thresh;
        cfg.alerts_webhook_url = if self.alerts_webhook_buf.trim().is_empty() {
            None
        } else {
            Some(CompactString::from(self.alerts_webhook_buf.trim()))
        };
    }

    /// Returns false only when the preferences write failed.
    pub(crate) fn save_preferences(&self) -> bool {
        self.sync_automation_config();
        if self.skip_save_prefs {
            return true;
        }
        let mut prefs = UserPreferences::capture_from(
            &self.app.theme,
            self.preferred_interval_ms,
            &self.rules_engine.rules,
        );
        prefs.workspace_profile = Some(WorkspaceProfile {
            id: CompactString::const_new("default"),
            name: CompactString::const_new("Default Workspace"),
            page: self.app.page_engine.clone(),
        });
        prefs.quiet_hours_enabled = self.quiet_hours.enabled;
        prefs.quiet_hours_start = self.quiet_hours.start_hhmm.clone();
        prefs.quiet_hours_end = self.quiet_hours.end_hhmm.clone();
        prefs.alerts_cpu_threshold = self.alerts_cpu_thresh;
        prefs.alerts_mem_threshold = self.alerts_mem_thresh;
        prefs.alerts_temp_threshold = self.alerts_temp_thresh;
        prefs.alerts_disk_threshold = self.alerts_disk_thresh;
        prefs.alerts_webhook_url = if self.alerts_webhook_buf.trim().is_empty() {
            None
        } else {
            Some(CompactString::from(self.alerts_webhook_buf.trim()))
        };
        prefs.sleep_prevention_enabled = self.sleep_preventing;
        prefs.idle_throttle_enabled = self.idle_throttle.enabled;
        prefs.autobalance_enabled = self.autobalance.enabled;
        prefs.automation_auto_execute = self.automation_auto_execute;
        prefs.saved_custom_presets = self.saved_custom_presets.clone();
        prefs.process_columns = self.platform_cache.process_columns.clone();
        prefs.process_show_filter = self.app.process_table.show_filter;
        prefs.process_tree_mode = self.app.process_table.is_tree();
        prefs.app_columns = self.platform_cache.app_columns.clone();
        prefs.popout_pos_x = self.popout_pos_x;
        prefs.popout_pos_y = self.popout_pos_y;
        prefs.confirm_skips = self.confirm_skips;
        prefs.hwinfo_bridge_enabled = self.sensor_ai.hwinfo_bridge_enabled;
        prefs.lhm_bridge_enabled = self.sensor_ai.lhm_bridge_enabled;
        prefs.lhm_bridge_url = self.sensor_ai.lhm_bridge_url.clone();
        prefs.ai_mcp_enabled = self.sensor_ai.ai_mcp_enabled;
        prefs.welcome_seen = self.welcome_seen;
        prefs.dashboard_uses_custom_tiles = self.dashboard_uses_custom_tiles;
        if let Err(e) = prefs.save_to(&self.prefs_path) {
            eprintln!(
                "nexus: failed to save preferences to {}: {e}",
                self.prefs_path.display()
            );
            return false;
        }
        true
    }

    /// Records a preference change. The write is debounced and runs from
    /// `flush_prefs_if_dirty`. Automation config still syncs immediately.
    pub(crate) fn mark_prefs_dirty(&mut self) {
        self.sync_automation_config();
        if self.prefs_dirty_at.is_none() {
            self.prefs_dirty_at = Some(Instant::now());
        }
    }

    /// Writes preferences when dirty and the debounce window passed, or always when `force`.
    pub(crate) fn flush_prefs_if_dirty(&mut self, force: bool) {
        if let Some(t) = self.prefs_dirty_at
            && (force || Instant::now().duration_since(t) >= PREFS_SAVE_DEBOUNCE)
        {
            // Re-arm on failure so the write retries after the next debounce window.
            self.prefs_dirty_at = if self.save_preferences() {
                None
            } else {
                Some(Instant::now())
            };
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn init_tray_if_needed(&mut self) {
        if self.tray.is_some() || self.screenshot_out.is_some() {
            return;
        }
        let menu = Menu::new();
        let summary_item = MenuItem::new("CPU: --% | Mem: --%", false, None);
        let open_item = MenuItem::new("Open Nexus System Monitor", true, None);
        let popout_item = MenuItem::new("Toggle Popout Mini-Monitor", true, None);
        let gaming_item = MenuItem::new("Toggle Gaming Mode", true, None);
        let update_item = MenuItem::new("Check for Updates...", true, None);
        let quit_item = MenuItem::new("Quit Nexus System Monitor", true, None);

        let id_open_main = open_item.id().clone();
        let id_toggle_popout = popout_item.id().clone();
        let id_toggle_gaming = gaming_item.id().clone();
        let id_update = update_item.id().clone();
        let id_quit = quit_item.id().clone();

        let _ = menu.append(&summary_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&open_item);
        let _ = menu.append(&popout_item);
        let _ = menu.append(&gaming_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&update_item);
        let _ = menu.append(&quit_item);

        let mut rgba = vec![0u8; 22 * 22 * 4];
        for y in 4..18 {
            for x in [3, 4, 5, 8, 9, 10, 13, 14, 15, 18, 19] {
                let bar_top = match x {
                    3..=5 => 8,
                    8..=10 => 5,
                    13..=15 => 10,
                    _ => 6,
                };
                if y >= bar_top {
                    let idx = (y * 22 + x) * 4;
                    rgba[idx] = 48;
                    rgba[idx + 1] = 209;
                    rgba[idx + 2] = 88;
                    rgba[idx + 3] = 255;
                }
            }
        }
        let Ok(icon) = Icon::from_rgba(rgba, 22, 22) else {
            return;
        };

        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_tooltip("Nexus System Monitor")
            .with_title("NEXUS")
            .with_icon(icon);

        #[cfg(target_os = "macos")]
        let builder = builder.with_autosave_name("com.joshsutcliff.nexusmonitor.tray");

        if let Ok(tray_icon) = builder.build() {
            self.tray = Some(TrayMenuState {
                _tray_icon: tray_icon,
                _menu: menu,
                summary_item,
                id_open_main,
                id_toggle_popout,
                id_toggle_gaming,
                id_update,
                id_quit,
                last_title: String::new(),
            });
            self.update_tray_telemetry();
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub(crate) fn init_tray_if_needed(&mut self) {}

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn update_tray_telemetry(&mut self) {
        let Some(tray) = &mut self.tray else {
            return;
        };
        let cpu_s = self.snapshot.system.cpu_percent.format_with_unit(0, "%");
        let mem_s = self
            .snapshot
            .system
            .mem_used_percent
            .format_with_unit(0, "%");
        let title = format!("CPU {cpu_s} Mem {mem_s}");
        if title != tray.last_title {
            tray._tray_icon.set_title(Some(&title));
            tray.summary_item.set_text(format!(
                "Live Telemetry: CPU {} | Memory {} | Package {}",
                self.snapshot.system.cpu_percent.format_with_unit(1, "%"),
                self.snapshot
                    .system
                    .mem_used_percent
                    .format_with_unit(1, "%"),
                self.snapshot
                    .hardware_telemetry
                    .soc_power
                    .package_watts
                    .format_with_unit(1, "W")
            ));
            tray.last_title = title;
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub(crate) fn update_tray_telemetry(&mut self) {}

    pub(crate) fn activate_main_window(&mut self) {
        self.window_visible = true;
        self.hidden_since = None;
        self.hidden_trimmed = false;
        self.platform_cache
            .ensure_loaded_sync_for_view(self.active_view);
        if self.active_view == GuiView::WirelessRadar
            && self.platform_cache.wifi_report.is_none()
            && self.platform_cache.lan_report.is_none()
        {
            trigger_wireless_scans(
                Arc::clone(&self.wifi_async_slot),
                Arc::clone(&self.lan_async_slot),
                &mut self.platform_cache,
            );
        }
        self.sync_cadence_lease();
        if let Some(w) = &self.window {
            w.set_minimized(false);
            w.set_visible(true);
            w.focus_window();
            w.request_redraw();
        }
    }

    pub(crate) fn evict_hidden_view_caches(&mut self) {
        self.platform_cache.evict_reloadable_view_caches();
        self.treemap_rects.clear();
        self.treemap_rects.shrink_to_fit();
        self.treemap_last_size = None;
        if !self.storage_inspector_loading {
            self.storage_inspector.clear();
            self.storage_inspector.shrink_to_fit();
        }
        if !self.dup_scanning {
            let mut dup_groups = self
                .dup_groups_slot
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            dup_groups.clear();
            dup_groups.shrink_to_fit();
        }
        nexus_collectors_macos::trim_process_working_set();
        self.hidden_trimmed = true;
    }

    pub(crate) fn poll_eco_qos_result(&mut self) {
        let Some(rx) = &self.eco_qos_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(msg) => {
                self.action_status = msg;
                self.eco_qos_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.eco_qos_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    pub(crate) fn start_file_lock_scan(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.file_lock_finder.begin_scan(paths.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        self.file_lock_finder.scan_rx = Some(rx);
        let ctx = self.egui_ctx.clone();
        let proxy = self.event_proxy.clone();
        std::thread::Builder::new()
            .name("nexus-file-lock-scan".to_string())
            .spawn(move || {
                let report = find_file_locks(&paths);
                let _ = tx.send(report);
                ctx.request_repaint();
                let _ = proxy.send_event(UserEvent::Wake);
            })
            .ok();
    }

    pub(crate) fn spawn_file_lock_picker(&mut self, folder: bool) {
        if self.file_lock_finder.picker_rx.is_some() {
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new().set_title(if folder {
            "Pick Folder for File Lock Finder"
        } else {
            "Pick File for File Lock Finder"
        });
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = self.egui_ctx.clone();
        let proxy = self.event_proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("nexus-file-lock-picker".to_string())
            .spawn(move || {
                let picked = if folder {
                    block_on_dialog(dialog.pick_folder()).map(|h| h.path().to_path_buf())
                } else {
                    block_on_dialog(dialog.pick_file()).map(|h| h.path().to_path_buf())
                };
                let _ = tx.send(picked);
                ctx.request_repaint();
                let _ = proxy.send_event(UserEvent::Wake);
            });
        match spawned {
            Ok(_) => self.file_lock_finder.picker_rx = Some(rx),
            Err(e) => {
                self.action_status = format!("File Lock Finder picker failed to open: {e}");
            }
        }
    }

    pub(crate) fn spawn_file_lock_terminate(&mut self, pid: u32, key: ProcessKey) {
        if self.file_lock_finder.terminating_pid.is_some() {
            return;
        }
        self.file_lock_finder.terminating_pid = Some(pid);
        let (tx, rx) = std::sync::mpsc::channel();
        self.file_lock_finder.terminate_rx = Some(rx);
        let ctx = self.egui_ctx.clone();
        let proxy = self.event_proxy.clone();
        std::thread::Builder::new()
            .name("nexus-file-lock-terminate".to_string())
            .spawn(move || {
                let res =
                    ActionCoordinator::new().execute_action(&key, ProcessAction::Terminate, false);
                let _ = tx.send((pid, res));
                ctx.request_repaint();
                let _ = proxy.send_event(UserEvent::Wake);
            })
            .ok();
    }

    pub(crate) fn optimize_memory_dry_run(&mut self) {
        let cands = self.mem_reclaim.candidates(&self.snapshot, 3);
        self.action_status = if cands.is_empty() {
            "Memory pressure is normal; no background trim needed.".to_string()
        } else {
            format!(
                "Memory Optimize (Dry): {} high-footprint candidate(s) ready.",
                cands.len()
            )
        };
    }

    pub(crate) fn desired_cadence(&self) -> (Duration, DomainMask) {
        if self.gaming_mode.active {
            return (
                Duration::from_millis(2000),
                DomainMask::CPU_MEM_GPU | DomainMask::PROCESSES,
            );
        }
        let interval = Duration::from_millis(self.preferred_interval_ms);
        let mut domains = DomainMask::CPU_MEM_GPU;
        if self.trace_recorder.is_recording() || self.remote_server.is_some() {
            domains |= DomainMask::SOC_POWER
                | DomainMask::THERMALS
                | DomainMask::DISK_NET_IO
                | DomainMask::PROCESSES;
        }
        if self.show_popout_overlay {
            domains |= DomainMask::SOC_POWER | DomainMask::THERMALS;
        }
        if !self.rules_engine.rules.is_empty()
            || self.autobalance.enabled
            || self.idle_throttle.enabled
        {
            domains |= DomainMask::PROCESSES;
        }
        if self.should_render() {
            match self.active_view {
                GuiView::Dest(Destination::Summary | Destination::FlightRecorder) => {
                    domains |= DomainMask::SOC_POWER
                        | DomainMask::THERMALS
                        | DomainMask::DISK_NET_IO
                        | DomainMask::PROCESSES;
                }
                GuiView::Dest(Destination::Performance) => {
                    domains |= match self.perf_subtab {
                        PerfSubTab::Cpu | PerfSubTab::Memory | PerfSubTab::Gpu => {
                            DomainMask::empty()
                        }
                        PerfSubTab::Disks | PerfSubTab::Network => DomainMask::DISK_NET_IO,
                        PerfSubTab::Energy | PerfSubTab::Npu => DomainMask::SOC_POWER,
                        PerfSubTab::Thermals => DomainMask::THERMALS,
                    };
                }
                GuiView::Dest(Destination::Processes | Destination::InstalledApps) => {
                    domains |= DomainMask::PROCESSES;
                }
                GuiView::Dest(Destination::AppleSilicon | Destination::PowerAndFreq) => {
                    domains |= DomainMask::SOC_POWER | DomainMask::THERMALS;
                }
                GuiView::Dest(Destination::DiskSpace | Destination::Connections)
                | GuiView::WirelessRadar => {
                    domains |= DomainMask::DISK_NET_IO;
                }
                GuiView::Dest(
                    Destination::SystemInfo
                    | Destination::Startup
                    | Destination::Users
                    | Destination::Services
                    | Destination::Drivers
                    | Destination::Benchmarks
                    | Destination::Settings,
                )
                | GuiView::Honesty => {}
            }
        }
        (interval, domains)
    }

    pub(crate) fn sync_cadence_lease(&mut self) {
        let next = self.desired_cadence();
        if next != self.last_lease_state {
            self._cadence_lease.update(next.0, next.1);
            self.last_lease_state = next;
        }
    }

    pub(crate) fn toggle_gaming_mode(&mut self) {
        if self.gaming_mode.active {
            let restored = self
                .gaming_mode
                .deactivate_and_collect_valid_restores(&self.snapshot)
                .unwrap_or_default();
            self.app
                .set_gaming_mode_throttle(self.gaming_mode.visual_throttle());
            self.sync_cadence_lease();
            self.action_status = format!(
                "Gaming Mode OFF: Restored {} verified ProcessKey receipts.",
                restored.len()
            );
        } else {
            let receipts = self
                .autobalance
                .evaluate(&self.snapshot, None, now_unix_ms());
            let _ = self.gaming_mode.activate(None, receipts.clone());
            self.app
                .set_gaming_mode_throttle(self.gaming_mode.visual_throttle());
            self.sync_cadence_lease();
            self.action_status = format!(
                "Gaming Mode ON: Journaled {} receipts, visualFrameRate=0, shaders paused.",
                receipts.len()
            );
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        if let Some(pw) = &self.popout_window {
            pw.request_redraw();
        }
    }

    pub(crate) fn record_all_histories_from_snapshot(
        &mut self,
        snap: &SystemSnapshot,
        seed_two_points: bool,
    ) {
        if seed_two_points {
            self.app.step_meters(snap, 0.25);
            self.app.seed_initial_history(snap);
        } else if !self.app.record_snapshot_history(snap) {
            return;
        }

        let sec = (snap.sampled_at_ns as f64) / 1_000_000_000.0;
        let pre_sec = (sec - 0.5).max(0.0);

        let (user_pct, sys_pct) = if !snap.system.cores.is_empty() {
            let mut u_sum = 0.0;
            let mut u_cnt = 0usize;
            let mut s_sum = 0.0;
            let mut s_cnt = 0usize;
            for core in &snap.system.cores {
                if let Some(u) = measured_opt(&core.user_percent) {
                    u_sum += u;
                    u_cnt += 1;
                }
                if let Some(s) = measured_opt(&core.system_percent) {
                    s_sum += s;
                    s_cnt += 1;
                }
            }
            let u = if u_cnt > 0 {
                Some(u_sum / u_cnt as f64)
            } else {
                measured_opt(&snap.system.cpu_percent).map(|c| c * 0.7)
            };
            let s = if s_cnt > 0 {
                Some(s_sum / s_cnt as f64)
            } else {
                measured_opt(&snap.system.cpu_percent).map(|c| c * 0.3)
            };
            (u, s)
        } else {
            let cpu = measured_opt(&snap.system.cpu_percent);
            (cpu.map(|c| c * 0.7), cpu.map(|c| c * 0.3))
        };

        push_graph_sample(
            &mut self.perf_cpu_user_history,
            pre_sec,
            sec,
            seed_two_points,
            user_pct,
        );
        push_graph_sample(
            &mut self.perf_cpu_sys_history,
            pre_sec,
            sec,
            seed_two_points,
            sys_pct,
        );
        push_graph_metric(
            &mut self.perf_mem_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.system.mem_used_percent,
        );
        push_graph_metric(
            &mut self.perf_gpu_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.system.gpu_utilization_percent,
        );
        push_graph_metric(
            &mut self.perf_npu_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap
                .hardware_telemetry
                .soc_power
                .ane_active_residency_percent,
        );
        push_graph_metric(
            &mut self.perf_pkg_watts_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.hardware_telemetry.soc_power.package_watts,
        );
        push_graph_metric(
            &mut self.perf_cpu_watts_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.hardware_telemetry.soc_power.cpu_watts,
        );
        push_graph_metric(
            &mut self.perf_gpu_watts_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.hardware_telemetry.soc_power.gpu_watts,
        );
        push_graph_metric(
            &mut self.perf_ane_watts_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.hardware_telemetry.soc_power.ane_watts,
        );
        push_graph_metric(
            &mut self.perf_dram_watts_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.hardware_telemetry.soc_power.dram_watts,
        );
        push_graph_metric(
            &mut self.perf_thermal_history,
            pre_sec,
            sec,
            seed_two_points,
            &snap.hardware_telemetry.thermals.max_die_celsius,
        );

        let disk_read_mbs = sum_measured_metrics(snap.disks.iter().map(|d| &d.read_bytes_per_sec))
            .map(|b| b / (1024.0 * 1024.0));
        let disk_write_mbs =
            sum_measured_metrics(snap.disks.iter().map(|d| &d.write_bytes_per_sec))
                .map(|b| b / (1024.0 * 1024.0));
        push_graph_sample(
            &mut self.perf_disk_read_history,
            pre_sec,
            sec,
            seed_two_points,
            disk_read_mbs,
        );
        push_graph_sample(
            &mut self.perf_disk_write_history,
            pre_sec,
            sec,
            seed_two_points,
            disk_write_mbs,
        );

        let net_down_mbps = sum_measured_metrics(snap.networks.iter().map(|n| &n.rx_bytes_per_sec))
            .map(|b| b * 8.0 / 1_000_000.0);
        let net_up_mbps = sum_measured_metrics(snap.networks.iter().map(|n| &n.tx_bytes_per_sec))
            .map(|b| b * 8.0 / 1_000_000.0);
        push_graph_sample(
            &mut self.perf_net_down_history,
            pre_sec,
            sec,
            seed_two_points,
            net_down_mbps,
        );
        push_graph_sample(
            &mut self.perf_net_up_history,
            pre_sec,
            sec,
            seed_two_points,
            net_up_mbps,
        );

        let push_spark_f32 = |deque: &mut VecDeque<f32>, val: Option<f64>| {
            let Some(v) = val.filter(|v| v.is_finite()) else {
                return;
            };
            let sample = v.max(0.0) as f32;
            let repeats = if seed_two_points && deque.is_empty() {
                2
            } else {
                1
            };
            for _ in 0..repeats {
                if deque.len() >= 60 {
                    deque.pop_front();
                }
                deque.push_back(sample);
            }
        };

        push_spark_f32(
            &mut self.perf_cpu_sparkline,
            measured_opt(&snap.system.cpu_percent),
        );
        push_spark_f32(
            &mut self.perf_mem_sparkline,
            measured_opt(&snap.system.mem_used_percent),
        );
        let disk_total_mbs = match (disk_read_mbs, disk_write_mbs) {
            (Some(r), Some(w)) => Some(r + w),
            (Some(r), None) => Some(r),
            (None, Some(w)) => Some(w),
            (None, None) => None,
        };
        push_spark_f32(&mut self.perf_disk_sparkline, disk_total_mbs);
        let net_total_mbps = match (net_down_mbps, net_up_mbps) {
            (Some(d), Some(u)) => Some(d + u),
            (Some(d), None) => Some(d),
            (None, Some(u)) => Some(u),
            (None, None) => None,
        };
        push_spark_f32(&mut self.perf_net_sparkline, net_total_mbps);
        push_spark_f32(
            &mut self.perf_gpu_sparkline,
            measured_opt(&snap.system.gpu_utilization_percent),
        );
        let npu_val = measured_opt(
            &snap
                .hardware_telemetry
                .soc_power
                .ane_active_residency_percent,
        )
        .or_else(|| measured_opt(&snap.hardware_telemetry.soc_power.ane_watts));
        push_spark_f32(&mut self.perf_npu_sparkline, npu_val);
        push_spark_f32(
            &mut self.perf_energy_sparkline,
            measured_opt(&snap.hardware_telemetry.soc_power.package_watts),
        );
        push_spark_f32(
            &mut self.perf_thermal_sparkline,
            measured_opt(&snap.hardware_telemetry.thermals.max_die_celsius),
        );

        for core in &snap.system.cores {
            let idx = core.core_index as usize;
            if self.perf_core_sparklines.len() <= idx {
                self.perf_core_sparklines
                    .resize_with(idx + 1, || std::collections::VecDeque::with_capacity(30));
            }
            let val = measured_opt(&core.total_percent)
                .unwrap_or(0.0)
                .clamp(0.0, 100.0);
            let deque = &mut self.perf_core_sparklines[idx];
            let repeats = if seed_two_points { 2 } else { 1 };
            for _ in 0..repeats {
                if deque.len() >= 30 {
                    deque.pop_front();
                }
                deque.push_back(val);
            }
        }

        // Page tiles: members were expanded when the page view was resolved.
        let now = Instant::now();
        let view = Arc::clone(&self.page_view);
        let mut page_keys: std::collections::HashSet<CompactString> =
            std::collections::HashSet::new();
        for tile in view.tiles() {
            for sp in &tile.all_members {
                let key = CompactString::from(sp.as_path_string());
                if !page_keys.insert(key.clone()) {
                    continue;
                }
                if let Some(m) = sp.resolve_metric(snap) {
                    let entry =
                        self.sensor_histories
                            .entry(key)
                            .or_insert_with(|| TrackedHistoryEntry {
                                graph: CompressedHistoryGraph::new(256),
                                last_seen: now,
                            });
                    entry.last_seen = now;
                    push_graph_metric(&mut entry.graph, pre_sec, sec, seed_two_points, &m);
                }
            }
            if let Some(lt) = &tile.legacy
                && lt.face == FaceKind::CompressedHistoryGraph
                && let Some((sp, _)) = tile.members.first()
                && let Some(m) = sp.resolve_metric(snap)
            {
                let entry = self.tile_histories.entry(lt.id.clone()).or_insert_with(|| {
                    TrackedHistoryEntry {
                        graph: CompressedHistoryGraph::new(256),
                        last_seen: now,
                    }
                });
                entry.last_seen = now;
                push_graph_metric(&mut entry.graph, pre_sec, sec, seed_two_points, &m);
            }
        }
        if now.saturating_duration_since(self.last_history_prune_at) >= Duration::from_secs(30) {
            self.prune_page_histories_at(now);
        }
    }

    /// The health report of the shown snapshot. Scored once per snapshot (the tick handler
    /// fills the cache); a snapshot swapped in some other way is scored on first use.
    pub(crate) fn health_report(&mut self) -> Arc<nexus_core::SystemHealthReport> {
        let at = self.snapshot.sampled_at_ns;
        if let Some((t, r)) = &self.health_cache
            && *t == at
        {
            return Arc::clone(r);
        }
        let r = Arc::new(HealthScoring::evaluate_snapshot(&self.snapshot));
        self.health_cache = Some((at, Arc::clone(&r)));
        r
    }

    pub(crate) fn update_live_process_and_health_caches(&mut self, snap: &SystemSnapshot) {
        let track_sparklines = self.active_view == GuiView::Dest(Destination::Processes)
            || self.selected_pid.is_some()
            || (self.active_view == GuiView::Dest(Destination::Summary)
                && self.page_view.tiles().any(|t| {
                    t.legacy
                        .as_ref()
                        .is_some_and(|lt| lt.face == FaceKind::ProcessTable)
                }));
        if track_sparklines {
            let live_keys: std::collections::HashSet<ProcessKey> =
                snap.processes.iter().map(|p| p.key).collect();
            crate::process_details::evict_missing(
                &mut self.platform_cache.process_sparklines,
                &live_keys,
            );
            self.proc_details.retain_live(&live_keys);
            for p in &snap.processes {
                let cpu_val = match p.cpu_percent.reading {
                    MetricReading::Measured { value, .. } if value.is_finite() => value,
                    _ => 0.0,
                };
                let mem_mib = metric_mib(&p.phys_footprint_bytes);
                self.platform_cache
                    .process_sparklines
                    .entry(p.key)
                    .or_default()
                    .push(cpu_val, mem_mib);
            }
        } else if !self.platform_cache.process_sparklines.is_empty() {
            self.platform_cache.process_sparklines.clear();
            self.platform_cache.process_sparklines.shrink_to_fit();
        }

        let top_indices = top_cpu_indices(&snap.processes, 5);
        let mut buf = [0usize; 5];
        let cnt = top_indices.len().min(5);
        buf[..cnt].copy_from_slice(&top_indices[..cnt]);
        self.top_cpu_cache = Some((snap.sampled_at_ns, buf, cnt));

        let report = Arc::new(HealthScoring::evaluate_snapshot(snap));
        let health_score = report.overall_score;
        self.health_cache = Some((snap.sampled_at_ns, report));
        self.platform_cache
            .health_tracker
            .record(snap.sampled_at_ns, health_score);
        if self.active_view == GuiView::Dest(Destination::InstalledApps) {
            self.platform_cache.update_app_live_usage(snap);
        }
    }

    pub(crate) fn ingest_latest_snapshot(&mut self) {
        self.poll_disk_scan_updates();
        if let Some(rgb8) = self
            .wallpaper_rgb_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            self.app.theme.luminance_analyzer.analyze_rgb8(&rgb8);
        }
        if let Some(rep) = self
            .wifi_async_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if !self.platform_cache.screenshot_redact {
                self.platform_cache.wifi_report = Some(rep);
            }
            self.platform_cache.wifi_scanning = false;
        }
        if let Some(lan) = self
            .lan_async_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if !self.platform_cache.screenshot_redact {
                self.platform_cache.lan_report = Some(lan);
            }
            self.platform_cache.lan_scanning = false;
        }

        if self.ui_inbox.has_changed().unwrap_or(false) {
            let newest = {
                let raw = Arc::clone(&*self.ui_inbox.borrow_and_update());
                if self.platform_cache.screenshot_redact {
                    let mut cloned = (*raw).clone();
                    crate::views::redact::sanitize_snapshot(&mut cloned);
                    Arc::new(cloned)
                } else {
                    raw
                }
            };
            self.last_snapshot_received_at = Instant::now();
            self.shared_telemetry.lock().update_from_snapshot(&newest);
            if let Some(srv) = &self.remote_server {
                srv.broadcast_snapshot(&newest);
            }
            const FLIGHT_RECORDER_CAP: usize = 24;
            while self.flight_recorder.len() >= FLIGHT_RECORDER_CAP {
                self.flight_recorder.pop_front();
            }
            self.flight_recorder.push_back(Arc::clone(&newest));
            if self.trace_recorder.is_recording() {
                self.trace_recorder.record_snapshot(&newest);
            }
            if self.scrub_index.is_none() {
                self.snapshot = newest;
                self.refresh_page_view(false);
                let snap = Arc::clone(&self.snapshot);
                self.record_all_histories_from_snapshot(&snap, false);
                self.update_live_process_and_health_caches(&snap);
            }
            self.update_tray_telemetry();
        }
    }

    /// NexusGlass is on and the active `UiStyle` does not demand an opaque surface.
    pub(crate) fn glass_active(&self) -> bool {
        self.app.theme.effective_nexusglass_enabled()
            && self.app.theme.ui_style.spec().surface.glass_preference
                != crate::style::GlassPreference::Opaque
    }

    /// Single shared predicate: the main window is shown, not occluded and not minimized.
    /// Gates redraw requests, collection cadence and frame pacing.
    pub(crate) fn should_render(&self) -> bool {
        self.window_visible
            && !self.window_occluded
            && !self
                .window
                .as_ref()
                .is_some_and(|w| w.is_minimized().unwrap_or(false))
    }

    pub(crate) fn active_accent_color32(&self) -> Color32 {
        if self.app.theme.display_mode == DisplayMode::Color {
            // WCAG >= 4.5:1 accent text; tokens already apply display saturation.
            self.style_tokens.text_accent
        } else {
            let srgb = self.app.theme.primary_vfd_srgb();
            srgb_to_color32([srgb[0], srgb[1], srgb[2]])
        }
    }

    pub(crate) fn open_settings_view(&mut self) {
        self.command_palette_open = false;
        self.screensaver_active = false;
        self.active_view = GuiView::Dest(Destination::Settings);
        self.platform_cache
            .ensure_loaded_sync_for_view(self.active_view);
    }

    pub fn on_shutdown(&mut self) {
        if self.shutdown_done {
            return;
        }
        self.shutdown_done = true;
        self.glass_controller.shutdown();
        self.latest_backdrop_frame = None;
        self.popout_pos_dirty_at = None;
        self.prefs_dirty_at = None;
        self.save_preferences();
        if self.trace_recorder.is_recording() {
            let _ = self.trace_recorder.stop_and_save(&default_traces_dir());
        }
        if let Some(mut srv) = self.remote_server.take() {
            srv.stop();
        }
    }
}

impl ApplicationHandler<UserEvent> for GuiApp {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init {
            self.init_tray_if_needed();
            #[cfg(target_os = "macos")]
            {
                nexus_collectors_macos::macos_app::install_macos_app_menu();
                let reopen_proxy = self.event_proxy.clone();
                nexus_collectors_macos::macos_app::install_macos_reopen_handler(Box::new(
                    move || {
                        let _ = reopen_proxy.send_event(UserEvent::Ipc(IpcCommand::ActivateWindow));
                    },
                ));
                let settings_proxy = self.event_proxy.clone();
                nexus_collectors_macos::macos_app::install_macos_settings_handler(Box::new(
                    move || {
                        let _ = settings_proxy.send_event(UserEvent::OpenSettings);
                    },
                ));
            }
        } else if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            // Reset expired WaitUntil immediately so winit does not spin at 100% CPU
            // re-emitting ResumeTimeReached before RedrawRequested is dispatched.
            event_loop.set_control_flow(ControlFlow::Wait);
            let now = Instant::now();
            let egui_due = self.next_egui_repaint_at.is_some_and(|d| now >= d);
            if self.backdrop_poll_only && !egui_due && self.popout_window.is_none() {
                if self.window_visible
                    && let Some(w) = &self.window
                {
                    let mut redraw = false;
                    if self.app.theme.effective_nexusglass_enabled()
                        && !(self.app.theme.nexusglass_freeze_behind && !w.has_focus())
                        && let Ok(handle) = w.window_handle()
                    {
                        let prev_rev = self.latest_backdrop_frame.as_ref().map(|f| f.revision);
                        let next_frame = self.glass_controller.poll_backdrop_frame(
                            handle,
                            true,
                            self.app.theme.nexusglass_freeze_behind,
                            w.has_focus(),
                        );
                        let next_kind = self.glass_controller.kind();
                        let next_rev = next_frame.as_ref().map(|f| f.revision);
                        if next_rev != prev_rev || next_kind != self.app.theme.glass_backend {
                            self.latest_backdrop_frame = next_frame;
                            self.app.theme.glass_backend = next_kind;
                            redraw = true;
                        }
                    }
                    if redraw {
                        self.backdrop_poll_only = false;
                        self.next_egui_repaint_at = None;
                        w.request_redraw();
                    } else if self.app.theme.effective_nexusglass_enabled()
                        && !(self.app.theme.nexusglass_freeze_behind && !w.has_focus())
                    {
                        let poll_ms = if w.has_focus() { 16 } else { 50 };
                        let next = now + Duration::from_millis(poll_ms);
                        let target = self.next_egui_repaint_at.map_or(next, |d| d.min(next));
                        event_loop.set_control_flow(ControlFlow::WaitUntil(target));
                    } else {
                        self.backdrop_poll_only = false;
                        self.next_egui_repaint_at = None;
                    }
                } else {
                    self.backdrop_poll_only = false;
                    self.next_egui_repaint_at = None;
                }
                return;
            }
            self.backdrop_poll_only = false;
            self.next_egui_repaint_at = None;
            if self.should_render()
                && let Some(w) = &self.window
            {
                w.request_redraw();
            }
            if let Some(pop_win) = &self.popout_window {
                pop_win.request_redraw();
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!(
                "Nexus System Monitor (v{})",
                env!("CARGO_PKG_VERSION")
            ))
            .with_transparent(true)
            .with_inner_size(LogicalSize::new(
                f64::from(self.window_size.0),
                f64::from(self.window_size.1),
            ))
            .with_window_icon(load_winit_window_icon())
            .with_visible(false);
        #[cfg(target_os = "windows")]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs
                .with_decorations(false)
                .with_no_redirection_bitmap(true)
        };
        // Linux: frameless, chrome drawn by `frameless_chrome` (drag, resize, caption buttons).
        #[cfg(target_os = "linux")]
        let attrs = attrs.with_decorations(false);
        // macOS: edge-to-edge content under a transparent titlebar with native traffic lights.
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs
                .with_titlebar_transparent(true)
                .with_fullsize_content_view(true)
                .with_title_hidden(true)
        };
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create application window"),
        );

        if self
            .tokio_rt
            .block_on(
                self.painter
                    .set_window(ViewportId::ROOT, Some(Arc::clone(&window))),
            )
            .is_err()
        {
            let mut fallback_cfg = egui_wgpu::WgpuConfiguration::default();
            if let egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) = fallback_cfg.wgpu_setup {
                #[cfg(target_os = "windows")]
                pin_dx12_fxc(create_new);
                create_new.native_adapter_selector = Some(Arc::new(|adapters, surface| {
                    adapters
                        .iter()
                        .find(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
                        .cloned()
                        .or_else(|| adapters.first().cloned())
                        .ok_or_else(|| "No wgpu adapter found".to_string())
                }));
            }
            self.main_surface_transparent = false;
            self.painter = self.tokio_rt.block_on(Painter::new(
                self.egui_ctx.clone(),
                fallback_cfg,
                false,
                egui_wgpu::RendererOptions::default(),
            ));
            self.tokio_rt
                .block_on(
                    self.painter
                        .set_window(ViewportId::ROOT, Some(Arc::clone(&window))),
                )
                .expect("failed to attach wgpu surface to window");
        }

        if let Some(rs) = self.painter.render_state() {
            self.target_format = rs.target_format;
        }

        let meta = self.app.theme.active_preset_metadata();
        let is_dark = meta.is_dark || self.app.theme.display_mode.forces_dark_appearance();
        let glass_on = self.glass_active();
        let glass_cfg = glass_config_for_theme(&self.app.theme);
        #[cfg(target_os = "macos")]
        window.set_transparent(glass_on);
        if let Ok(handle) = window.window_handle() {
            self.app.theme.glass_backend = self
                .glass_controller
                .apply_config(handle, glass_on, is_dark, 10.0, &glass_cfg);
        }
        self.last_glass_applied = Some((glass_on, is_dark, glass_cfg));

        let max_tex_side = self.painter.max_texture_side();
        let mut egui_state = egui_winit::State::new(
            self.egui_ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            event_loop.system_theme(),
            max_tex_side,
        );
        // The AccessKit adapter must exist before the window is first shown.
        egui_state.init_accesskit(event_loop, &window, self.event_proxy.clone());
        window.set_visible(true);
        window.request_redraw();
        self.window = Some(window);
        self.egui_state = Some(egui_state);
        self.sync_window_level();
        self.sync_popout_window(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::SnapshotReady => {
                self.ingest_latest_snapshot();
                self.flush_popout_pos_if_dirty();
                if !self.window_visible
                    && !self.show_popout_overlay
                    && self.popout_window.is_none()
                    && self.hidden_since.is_some_and(|t| {
                        !self.hidden_trimmed && t.elapsed() >= Duration::from_secs(20)
                    })
                {
                    self.evict_hidden_view_caches();
                }
                if self.should_render()
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
                if let Some(pop_win) = &self.popout_window {
                    pop_win.request_redraw();
                }
                // Hidden/occluded/minimized runs get no RedrawRequested, so the bounded
                // auto-exit deadline is also enforced here.
                if let Some(limit_ms) = self.auto_exit_ms
                    && self.start_instant.elapsed().as_millis() as u64 >= limit_ms
                {
                    self.on_shutdown();
                    event_loop.exit();
                }
            }
            UserEvent::Wake => {
                if self.window_visible
                    && let Some(w) = &self.window
                {
                    w.request_redraw();
                }
            }
            UserEvent::Ipc(cmd) => match cmd {
                IpcCommand::ActivateWindow => self.activate_main_window(),
                IpcCommand::TogglePopout => {
                    self.toggle_popout_mode();
                    self.sync_popout_window(event_loop);
                }
                IpcCommand::ToggleGamingMode => self.toggle_gaming_mode(),
                IpcCommand::ReadTelemetry => {}
                IpcCommand::Quit => {
                    if self.quit_allowed() {
                        self.on_shutdown();
                        event_loop.exit();
                    } else {
                        self.activate_main_window();
                    }
                }
            },
            #[cfg(target_os = "macos")]
            UserEvent::OpenSettings => {
                self.activate_main_window();
                self.open_settings_view();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            UserEvent::TrayMenu(menu_id) => {
                let (open_id, pop_id, gm_id, quit_id, update_id) = match &self.tray {
                    Some(t) => (
                        t.id_open_main.clone(),
                        t.id_toggle_popout.clone(),
                        t.id_toggle_gaming.clone(),
                        t.id_quit.clone(),
                        t.id_update.clone(),
                    ),
                    None => return,
                };
                if menu_id == open_id {
                    self.activate_main_window();
                } else if menu_id == pop_id {
                    self.toggle_popout_mode();
                    self.sync_popout_window(event_loop);
                } else if menu_id == gm_id {
                    self.toggle_gaming_mode();
                } else if menu_id == update_id {
                    self.activate_main_window();
                    self.update.request_manual_check();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                } else if menu_id == quit_id {
                    if self.quit_allowed() {
                        self.on_shutdown();
                        event_loop.exit();
                    } else {
                        self.activate_main_window();
                    }
                }
            }
            UserEvent::AccessKit(window_id, ak_event) => {
                let Some(window) = self.window.as_ref().cloned() else {
                    return;
                };
                if window.id() != window_id {
                    return;
                }
                use egui_winit::accesskit_winit::WindowEvent as AkEvent;
                match ak_event {
                    AkEvent::InitialTreeRequested => {
                        self.egui_ctx.enable_accesskit();
                        window.request_redraw();
                    }
                    AkEvent::ActionRequested(request) => {
                        if let Some(egui_state) = self.egui_state.as_mut() {
                            egui_state.on_accesskit_action_request(request);
                        }
                        window.request_redraw();
                    }
                    AkEvent::AccessibilityDeactivated => {
                        self.egui_ctx.disable_accesskit();
                    }
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // WaitUntil wakes the loop but emits no RedrawRequested, so the debounced
        // preference write runs here. Keep the loop scheduled until it is flushed.
        self.flush_prefs_if_dirty(false);
        if let Some(t) = self.prefs_dirty_at {
            let due = t + PREFS_SAVE_DEBOUNCE;
            match event_loop.control_flow() {
                ControlFlow::Wait => event_loop.set_control_flow(ControlFlow::WaitUntil(due)),
                ControlFlow::WaitUntil(existing) => {
                    event_loop.set_control_flow(ControlFlow::WaitUntil(existing.min(due)));
                }
                ControlFlow::Poll => {}
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if let Some(pop_win) = self.popout_window.as_ref().cloned()
            && pop_win.id() == window_id
        {
            let repaint = if let Some(pop_state) = &mut self.popout_egui_state {
                pop_state.on_window_event(&pop_win, &event).repaint
            } else {
                false
            };
            if repaint {
                pop_win.request_redraw();
            }

            match event {
                WindowEvent::CloseRequested => {
                    self.show_popout_overlay = false;
                    self.app.theme.popout_mode = PopoutMode::Off;
                    self.mark_prefs_dirty();
                    self.sync_popout_window(event_loop);
                    if let Some(main_win) = &self.window {
                        main_win.request_redraw();
                    }
                }
                WindowEvent::Moved(phys_pos) => {
                    self.popout_pos_x = Some(phys_pos.x);
                    self.popout_pos_y = Some(phys_pos.y);
                    self.popout_pos_dirty_at = Some(Instant::now());
                }
                WindowEvent::Resized(phys_size) => {
                    if let (Some(w), Some(h), Some(pop_painter)) = (
                        std::num::NonZeroU32::new(phys_size.width),
                        std::num::NonZeroU32::new(phys_size.height),
                        self.popout_painter.as_mut(),
                    ) {
                        pop_painter.on_window_resized(ViewportId::ROOT, w, h);
                    }
                    pop_win.request_redraw();
                }
                WindowEvent::CursorEntered { .. } => {
                    self.popout_hovered = true;
                    pop_win.request_redraw();
                }
                WindowEvent::CursorLeft { .. } => {
                    self.popout_hovered = false;
                    pop_win.request_redraw();
                }
                WindowEvent::RedrawRequested => {
                    self.ingest_latest_snapshot();
                    self.flush_popout_pos_if_dirty();
                    self.draw_native_popout_window(&pop_win, event_loop);

                    if let Some(limit_ms) = self.auto_exit_ms
                        && self.start_instant.elapsed().as_millis() as u64 >= limit_ms
                    {
                        self.on_shutdown();
                        event_loop.exit();
                        return;
                    }

                    let main_animating = self.window.is_some()
                        && self.should_render()
                        && self.gaming_mode.visual_throttle().visual_frame_rate != 0;
                    if !main_animating && self.gaming_mode.visual_throttle().visual_frame_rate != 0
                    {
                        if self.popout_screenshot_mode && !self.screenshot_saved {
                            pop_win.request_redraw();
                            event_loop.set_control_flow(ControlFlow::WaitUntil(
                                Instant::now() + Duration::from_millis(16),
                            ));
                        } else if let Some(limit_ms) = self.auto_exit_ms {
                            let exit_at = self.start_instant + Duration::from_millis(limit_ms);
                            event_loop.set_control_flow(ControlFlow::WaitUntil(exit_at));
                        } else {
                            event_loop.set_control_flow(ControlFlow::Wait);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        let Some(window) = self.window.as_ref().cloned() else {
            return;
        };
        if window.id() != window_id {
            return;
        }

        if let Some(egui_state) = &mut self.egui_state {
            let response = egui_state.on_window_event(&window, &event);
            if response.repaint && self.window_visible {
                window.request_redraw();
            }
        } else {
            return;
        }

        match event {
            WindowEvent::Occluded(occluded) => {
                self.window_occluded = occluded;
                self.sync_cadence_lease();
                if occluded {
                    self.flush_prefs_if_dirty(true);
                }
                if self.should_render() {
                    window.request_redraw();
                }
            }
            WindowEvent::CloseRequested => {
                if self.tray.is_some() && self.auto_exit_ms.is_none() {
                    self.mark_prefs_dirty();
                    self.flush_prefs_if_dirty(true);
                    self.window_visible = false;
                    self.hidden_since = Some(Instant::now());
                    self.hidden_trimmed = false;
                    self.sync_cadence_lease();
                    window.set_visible(false);
                    if let Some(pop_win) = &self.popout_window {
                        pop_win.request_redraw();
                    } else {
                        event_loop.set_control_flow(ControlFlow::Wait);
                    }
                } else if self.quit_allowed() {
                    self.on_shutdown();
                    event_loop.exit();
                } else {
                    // A dirty page edit: the ConfirmLeave prompt shows instead of quitting.
                    window.request_redraw();
                }
            }
            WindowEvent::ThemeChanged(winit_theme) => {
                self.app.theme.system_is_dark = matches!(winit_theme, winit::window::Theme::Dark);
                if self.window_visible {
                    window.request_redraw();
                }
                if let Some(pop_win) = &self.popout_window {
                    pop_win.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                let changed = self.window_focused != focused;
                self.window_focused = focused;
                if self.window_visible {
                    let dim_on_unfocus = self.style_spec.surface.unfocused_chrome_dim > 0.0;
                    let redraw_on_focus = focused && !self.window_occluded;
                    let redraw_on_blur = !focused
                        && (self.app.theme.effective_nexusglass_enabled()
                            || (changed && dim_on_unfocus));
                    if redraw_on_focus || redraw_on_blur {
                        window.request_redraw();
                    }
                }
            }
            WindowEvent::Moved(_) => {
                if self.app.theme.effective_nexusglass_enabled() && self.window_visible {
                    window.request_redraw();
                }
            }
            WindowEvent::Resized(phys_size) => {
                if let (Some(w), Some(h)) = (
                    std::num::NonZeroU32::new(phys_size.width),
                    std::num::NonZeroU32::new(phys_size.height),
                ) {
                    self.painter.on_window_resized(ViewportId::ROOT, w, h);
                }
                if phys_size.width == 0
                    || phys_size.height == 0
                    || window.is_minimized() == Some(true)
                {
                    self.flush_prefs_if_dirty(true);
                }
                // Minimize/restore arrives as a resize; re-evaluate the collection cadence.
                self.sync_cadence_lease();
                if self.should_render() {
                    window.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                self.pending_dropped_paths.push(path);
                if self.window_visible {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.flush_popout_pos_if_dirty();
                if !self.window_visible {
                    if let Some(pop_win) = &self.popout_window {
                        pop_win.request_redraw();
                    } else {
                        event_loop.set_control_flow(ControlFlow::Wait);
                    }
                    return;
                }
                self.ingest_latest_snapshot();
                self.frame_count += 1;

                let elapsed_ms = self.start_instant.elapsed().as_millis() as u64;
                let ready_for_shot = if self.active_view == GuiView::WirelessRadar {
                    self.frame_count >= 6
                        && ((self.platform_cache.wifi_report.is_some()
                            && self.platform_cache.lan_report.is_some())
                            || elapsed_ms >= 9500)
                } else if self.active_view == GuiView::Dest(Destination::Drivers) {
                    self.frame_count >= 6
                        && (!self.platform_cache.drivers_loading || elapsed_ms >= 4500)
                } else if self.active_view == GuiView::Dest(Destination::InstalledApps) {
                    self.frame_count >= 6
                        && (!self.platform_cache.apps_loading
                            && self
                                .platform_cache
                                .installed_apps
                                .iter()
                                .filter(|a| a.size_bytes.is_some())
                                .count()
                                >= 12
                            || elapsed_ms >= 4800)
                } else if self.active_view == GuiView::Dest(Destination::DiskSpace) {
                    self.frame_count >= 6 && (elapsed_ms >= 1200 || !self.disk_scanning)
                } else {
                    self.frame_count >= 5
                };

                if !self.popout_screenshot_mode
                    && self.screenshot_out.is_some()
                    && !self.screenshot_saved
                    && ready_for_shot
                {
                    let out_path = self.screenshot_out.clone();
                    if !self.layout_probe.is_empty() {
                        eprintln!("nexus: layout: {}", self.layout_probe);
                    }
                    self.egui_ctx
                        .send_viewport_cmd(egui::ViewportCommand::Screenshot(
                            egui::ScreenshotCallback::new(move |image: Arc<egui::ColorImage>| {
                                if let Some(path) = &out_path {
                                    save_color_image_png(&image, path);
                                }
                            }),
                        ));
                }

                let prev_pop = (
                    self.show_popout_overlay,
                    self.app.theme.active_skin_id.clone(),
                    self.app.theme.popout_mode,
                );

                let Some(mut raw_input) = self
                    .egui_state
                    .as_mut()
                    .map(|st| st.take_egui_input(&window))
                else {
                    return;
                };
                let egui_ctx = self.egui_ctx.clone();
                self.last_frame_start = Instant::now();
                let scroll_interval = crate::desktop_views::smooth_scroll_repaint_interval(
                    self.app.theme.smooth_graph_scrolling,
                    self.gaming_mode.visual_throttle().visual_frame_rate,
                    window.has_focus(),
                );
                egui_ctx.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::unique(crate::desktop_views::SMOOTH_GRAPH_SCROLLING_ID),
                        scroll_interval.is_some(),
                    );
                    if let Some(interval) = scroll_interval {
                        d.insert_temp(
                            egui::Id::unique(crate::desktop_views::SCROLL_REPAINT_INTERVAL_ID),
                            interval,
                        );
                    } else {
                        d.remove::<Duration>(egui::Id::unique(
                            crate::desktop_views::SCROLL_REPAINT_INTERVAL_ID,
                        ));
                    }
                });
                let mut full_output = egui_ctx.run_ui(raw_input.take(), |ui| {
                    self.draw_ui(ui);
                });

                // The updater's hand-off is a quit too: with a dirty page edit it opens the
                // ConfirmLeave prompt, and the quit runs after Save or Discard (pending_quit).
                let update_quit = self.update.take_quit() && self.quit_allowed();
                if update_quit || std::mem::take(&mut self.pending_quit) {
                    self.on_shutdown();
                    event_loop.exit();
                    return;
                }

                if (
                    self.show_popout_overlay,
                    &self.app.theme.active_skin_id,
                    self.app.theme.popout_mode,
                ) != (prev_pop.0, &prev_pop.1, prev_pop.2)
                {
                    self.sync_popout_window(event_loop);
                }

                if let Some(st) = self.egui_state.as_mut() {
                    st.handle_platform_output_with_event_loop(
                        &window,
                        event_loop,
                        full_output.platform_output,
                    );
                }

                let mut screenshot_callbacks = Vec::new();
                let mut root_repaint_delay = Duration::MAX;
                for (vp_id, vp_output) in full_output.viewport_output {
                    if vp_id == ViewportId::ROOT {
                        root_repaint_delay = vp_output.repaint_delay;
                        for cmd in vp_output.commands {
                            if let egui::ViewportCommand::Screenshot(cb) = cmd {
                                screenshot_callbacks.push(cb);
                            }
                        }
                    }
                }

                let primitives = self
                    .egui_ctx
                    .tessellate(full_output.shapes, full_output.pixels_per_point);
                let clear_color = if self.glass_active()
                    && self.main_surface_transparent
                    && !self.screensaver_active
                {
                    [0.0, 0.0, 0.0, 0.0]
                } else if let Some((_, _, win_bg)) = &self.cached_theme_state {
                    [
                        f32::from(win_bg.r()) / 255.0,
                        f32::from(win_bg.g()) / 255.0,
                        f32::from(win_bg.b()) / 255.0,
                        1.0,
                    ]
                } else {
                    [0.04, 0.05, 0.07, 1.0]
                };
                let _ = self.painter.paint_and_update_textures(
                    ViewportId::ROOT,
                    full_output.pixels_per_point,
                    clear_color,
                    &primitives,
                    &mut full_output.textures_delta,
                    screenshot_callbacks,
                    &window,
                );

                if !self.popout_screenshot_mode
                    && self.screenshot_out.is_some()
                    && !self.screenshot_saved
                    && ready_for_shot
                {
                    if let Some(rs) = self.painter.render_state() {
                        let _ = rs.device.poll(wgpu::PollType::wait_indefinitely());
                    }
                    self.screenshot_saved = true;
                }

                if let Some(limit_ms) = self.auto_exit_ms
                    && self.start_instant.elapsed().as_millis() as u64 >= limit_ms
                {
                    self.on_shutdown();
                    event_loop.exit();
                    return;
                }

                // Animation/refresh frame budget: ~60 Hz on AC, ~30 Hz on battery.
                let frame_budget = if crate::theme::os_on_battery_power() {
                    Duration::from_millis(33)
                } else {
                    Duration::from_millis(16)
                };
                if !self.should_render()
                    || self.gaming_mode.visual_throttle().visual_frame_rate == 0
                {
                    if let Some(pop_win) = &self.popout_window
                        && self.gaming_mode.visual_throttle().visual_frame_rate != 0
                    {
                        pop_win.request_redraw();
                    } else {
                        event_loop.set_control_flow(ControlFlow::Wait);
                    }
                } else {
                    let shaders_active =
                        !self.gaming_mode.visual_throttle().background_shaders_paused
                            && (self.screensaver_active
                                || (self.active_view == GuiView::Dest(Destination::DiskSpace)
                                    && self.disk_subtab == DiskSubTab::Visualizer)
                                || (self.active_view == GuiView::Dest(Destination::Summary)
                                    && self.page_editor.is_editing()
                                    && self.page_view.tiles().any(|t| {
                                        t.legacy.as_ref().is_some_and(|lt| {
                                            matches!(
                                                lt.face,
                                                FaceKind::DiskOceanMetaballs
                                                    | FaceKind::DiskDefragBlocks
                                                    | FaceKind::VectorTunnelTempest
                                            )
                                        })
                                    })));
                    let needs_continuous_60hz = shaders_active
                        || (self.screenshot_out.is_some() && !self.screenshot_saved)
                        || self.disk_scanning
                        || self
                            .disk_scan_completed_at
                            .is_some_and(|t| t.elapsed() < Duration::from_millis(600))
                        || self.trace_player.as_ref().is_some_and(|p| p.playing);

                    if needs_continuous_60hz {
                        self.backdrop_poll_only = false;
                        self.next_egui_repaint_at = None;
                        let pace = if self.app.theme.high_frequency_visuals {
                            frame_budget
                        } else {
                            Duration::from_millis(50)
                        };
                        // No immediate request_redraw: ResumeTimeReached requests the next
                        // frame (main + popout) when this deadline expires, so WaitUntil paces.
                        event_loop
                            .set_control_flow(ControlFlow::WaitUntil(self.last_frame_start + pace));
                    } else {
                        // Never start a frame sooner than the frame budget after the previous
                        // one, so a non-blocking present (Mailbox/Immediate, RDP) cannot spin.
                        // Graph catch-up or interactive animations use WaitUntil(deadline);
                        // otherwise sleep in ControlFlow::Wait until SnapshotReady or input arrives.
                        let min_frame_interval = frame_budget;
                        let poll_windows_capture = cfg!(target_os = "windows")
                            && self.app.theme.effective_nexusglass_enabled()
                            && !(self.app.theme.nexusglass_freeze_behind && !window.has_focus())
                            && (self.app.theme.glass_backend
                                == nexus_glass::GlassBackendKind::WindowsCapture
                                || self.latest_backdrop_frame.is_some()
                                || self.frame_count < 15);
                        let poll_ms = if window.has_focus() { 16 } else { 50 };
                        let now = Instant::now();
                        if root_repaint_delay <= Duration::from_secs(60) {
                            let wait_dur = root_repaint_delay.max(min_frame_interval);
                            let deadline = self.last_frame_start + wait_dur;
                            if deadline <= now {
                                self.backdrop_poll_only = false;
                                self.next_egui_repaint_at = None;
                                window.request_redraw();
                                event_loop.set_control_flow(ControlFlow::Wait);
                            } else if poll_windows_capture
                                && deadline > now + Duration::from_millis(poll_ms)
                            {
                                self.backdrop_poll_only = true;
                                self.next_egui_repaint_at = Some(deadline);
                                event_loop.set_control_flow(ControlFlow::WaitUntil(
                                    now + Duration::from_millis(poll_ms),
                                ));
                            } else {
                                self.backdrop_poll_only = false;
                                self.next_egui_repaint_at = None;
                                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
                            }
                        } else if let Some(limit_ms) = self.auto_exit_ms {
                            self.backdrop_poll_only = false;
                            self.next_egui_repaint_at = None;
                            let exit_at = self.start_instant + Duration::from_millis(limit_ms);
                            event_loop.set_control_flow(ControlFlow::WaitUntil(exit_at));
                        } else if poll_windows_capture {
                            self.backdrop_poll_only = true;
                            self.next_egui_repaint_at = None;
                            event_loop.set_control_flow(ControlFlow::WaitUntil(
                                now + Duration::from_millis(poll_ms),
                            ));
                        } else {
                            self.backdrop_poll_only = false;
                            self.next_egui_repaint_at = None;
                            event_loop.set_control_flow(ControlFlow::Wait);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.on_shutdown();
    }
}

pub(crate) fn load_winit_window_icon() -> Option<winit::window::Icon> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(UI_APP_ICON_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for chunk in bytes.as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        _ => return None,
    };
    winit::window::Icon::from_rgba(rgba, info.width, info.height).ok()
}

pub(crate) fn configure_bundled_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_bundled_font_definitions());
}

/// Builds the app font set. Monospace starts with the bundled JetBrains Mono.
pub(crate) fn build_bundled_font_definitions() -> FontDefinitions {
    let (michroma_bytes, led_bytes) = load_standalone_fonts(None);
    let ui_fonts = crate::assets::load_ui_font_bundle();
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "ui-regular".to_owned(),
        Arc::new(FontData::from_owned(ui_fonts.regular)),
    );
    fonts.font_data.insert(
        "ui-medium".to_owned(),
        Arc::new(FontData::from_owned(ui_fonts.medium)),
    );
    fonts.font_data.insert(
        "ui-semibold".to_owned(),
        Arc::new(FontData::from_owned(ui_fonts.semibold)),
    );
    fonts.font_data.insert(
        crate::assets::BUNDLED_MONO_FONT_KEY.to_owned(),
        Arc::new(FontData::from_owned(ui_fonts.mono)),
    );
    let has_system_mono = ui_fonts.system_mono.is_some();
    if let Some(sys_mono) = ui_fonts.system_mono {
        fonts.font_data.insert(
            crate::assets::SYSTEM_MONO_FONT_KEY.to_owned(),
            Arc::new(FontData::from_owned(sys_mono)),
        );
    }
    fonts.font_data.insert(
        "michroma".to_owned(),
        Arc::new(FontData::from_owned(michroma_bytes)),
    );
    fonts
        .font_data
        .insert("led".to_owned(), Arc::new(FontData::from_owned(led_bytes)));

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "ui-regular".to_owned());
    }
    // Bundled JetBrains Mono leads the Monospace family on every platform.
    let mono_order = crate::assets::monospace_family_order(
        has_system_mono,
        fonts
            .families
            .get(&FontFamily::Monospace)
            .map_or(&[][..], Vec::as_slice),
    );
    fonts.families.insert(FontFamily::Monospace, mono_order);

    let prop_fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_fallbacks = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut medium_list = vec!["ui-medium".to_owned()];
    medium_list.extend(prop_fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("medium".into()), medium_list);

    let mut semibold_list = vec!["ui-semibold".to_owned()];
    semibold_list.extend(prop_fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold_list);

    let mut michroma_list = vec!["michroma".to_owned()];
    michroma_list.extend(prop_fallbacks);
    fonts
        .families
        .insert(FontFamily::Name("michroma".into()), michroma_list);

    let mut led_list = vec!["led".to_owned()];
    led_list.extend(mono_fallbacks);
    fonts
        .families
        .insert(FontFamily::Name("led".into()), led_list);

    fonts
}

pub(crate) fn save_color_image_png(image: &egui::ColorImage, path: &PathBuf) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(file) = std::fs::File::create(path) else {
        return;
    };
    let w = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, image.width() as u32, image.height() as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let Ok(mut writer) = encoder.write_header() else {
        return;
    };
    let mut raw = Vec::with_capacity(image.pixels.len() * 4);
    for px in &image.pixels {
        raw.extend_from_slice(&px.to_array());
    }
    let _ = writer.write_image_data(&raw);
}

/// Entrypoint for `nexus-monitor` / `nexus-gui` desktop binaries.
pub fn run_desktop_app() {
    let early_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = crate::update_ui::handle_early_args(&early_args) {
        std::process::exit(code);
    }
    let mut screenshot_out: Option<PathBuf> = None;
    let mut screenshot_redact = std::env::var("NEXUS_SCREENSHOT_REDACT").is_ok_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    });
    let mut auto_exit_ms: Option<u64> = None;
    let mut initial_view = GuiView::Dest(Destination::Summary);
    let mut initial_disk_mode: i32 = 1;
    let mut no_single_instance = false;
    let mut harness = LaunchHarnessOptions::default();

    let mut args = std::env::args().skip(1);
    if let Ok(raw) = std::env::var("NEXUS_SETTINGS_CATEGORY")
        && let Some(tab) = SettingsTab::from_slug(&raw)
    {
        harness.settings_tab_override = Some(tab);
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--screenshot-out" => {
                if let Some(p) = args.next() {
                    screenshot_out = Some(PathBuf::from(p));
                }
            }
            "--screenshot-redact" => {
                screenshot_redact = true;
            }
            "--auto-exit-ms" => {
                if let Some(ms) = args.next().and_then(|s| s.parse::<u64>().ok()) {
                    auto_exit_ms = Some(ms);
                }
            }
            "--disk-mode" => {
                if let Some(m) = args.next().and_then(|s| s.parse::<i32>().ok()) {
                    initial_disk_mode = m.clamp(1, 3);
                }
            }
            "--no-single-instance" => {
                no_single_instance = true;
            }
            "--view" => {
                if let Some(v) = args.next() {
                    initial_view = GuiView::from_slug(v.as_str());
                    if let Some(tab_slug) = v.trim().to_ascii_lowercase().strip_prefix("settings-")
                        && let Some(tab) = SettingsTab::from_slug(tab_slug)
                    {
                        harness.settings_tab_override = Some(tab);
                    }
                }
            }
            "--preset" => {
                if let Some(p) = args.next() {
                    harness.preset_query = Some(p);
                }
            }
            "--nexusglass" => {
                harness.nexusglass = true;
            }
            "--nexusglass-freeze" => {
                harness.nexusglass_freeze = true;
            }
            "--style" => {
                if let Some(v) = args.next() {
                    match crate::style::UiStyle::from_slug(&v) {
                        Some(s) => harness.style_override = Some(s),
                        None => eprintln!("nexus-monitor: invalid --style '{v}'"),
                    }
                }
            }
            "--settings-tab" => {
                if let Some(v) = args.next() {
                    match SettingsTab::from_slug(&v) {
                        Some(t) => harness.settings_tab_override = Some(t),
                        None => eprintln!("nexus-monitor: invalid --settings-tab '{v}'"),
                    }
                }
            }
            "--popout-skin" => {
                if let Some(s) = args.next() {
                    harness.popout_skin_id = Some(s);
                }
            }
            "--popout-settings" => {
                harness.popout_settings = true;
            }
            "--text-scale" => {
                if let Some(pct) = args.next().and_then(|s| s.parse::<u16>().ok()) {
                    harness.text_scale = Some(pct);
                }
            }
            "--density" => {
                if let Some(v) = args.next() {
                    match crate::theme::Density::from_slug(&v) {
                        Some(d) => harness.density = Some(d),
                        None => eprintln!(
                            "nexus-monitor: invalid --density '{v}': expected comfortable or compact"
                        ),
                    }
                }
            }
            "--window-size" => {
                if let Some(v) = args.next() {
                    match crate::theme::spacing::parse_window_size(&v) {
                        Ok(size) => harness.window_size = Some(size),
                        Err(e) => eprintln!("nexus-monitor: {e}; using the default 1280x820"),
                    }
                }
            }
            "--screensaver" => {
                harness.screensaver = true;
            }
            "--test-edit-drawer" => {
                initial_view = GuiView::Dest(Destination::Summary);
                harness.test_edit_drawer = true;
            }
            "--test-configure-columns" => {
                harness.test_configure_columns = true;
            }
            "--test-column-catalog" => {
                harness.test_column_catalog = true;
            }
            "--test-confirm-switch" => {
                initial_view = GuiView::Dest(Destination::Summary);
                harness.test_confirm_switch = true;
            }
            "--test-add-page" => {
                if let Some(t) = args.next() {
                    initial_view = GuiView::Dest(Destination::Summary);
                    harness.test_add_page = Some(t);
                }
            }
            "--test-export" => {
                if let Some(p) = args.next() {
                    harness.test_export = Some(PathBuf::from(p));
                }
            }
            "--test-import" => {
                if let Some(p) = args.next() {
                    initial_view = GuiView::Dest(Destination::Summary);
                    harness.test_import = Some(PathBuf::from(p));
                }
            }
            _ => {}
        }
    }

    if auto_exit_ms.is_none()
        && let Ok(env_ms) = std::env::var("NEXUS_AUTO_EXIT_MS")
        && let Ok(parsed) = env_ms.trim().parse::<u64>()
    {
        auto_exit_ms = Some(parsed);
    }

    #[cfg(target_os = "macos")]
    let event_loop = {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        EventLoop::<UserEvent>::with_user_event()
            .with_default_menu(false)
            .build()
            .expect("failed to build winit EventLoop")
    };
    #[cfg(not(target_os = "macos"))]
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .expect("failed to build winit EventLoop");
    let proxy = event_loop.create_proxy();
    let shared_telemetry = Arc::new(parking_lot::Mutex::new(SharedScreensaverTelemetry::new()));

    let ipc_guard = if no_single_instance || screenshot_out.is_some() {
        None
    } else {
        let ipc_proxy = proxy.clone();
        match acquire_single_instance_with_telemetry(
            default_ipc_socket_path(),
            Arc::clone(&shared_telemetry),
            move |cmd| {
                let _ = ipc_proxy.send_event(UserEvent::Ipc(cmd));
            },
        ) {
            Ok(InstanceLockOutcome::Primary(guard)) => Some(guard),
            Ok(InstanceLockOutcome::ForwardedToExistingPrimary) => {
                println!(
                    "nexus-monitor: existing instance activated via single-instance IPC socket."
                );
                return;
            }
            Err(e) => {
                eprintln!("nexus-monitor: single-instance lock warning: {e}");
                None
            }
        }
    };

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let menu_proxy = proxy.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let _ = menu_proxy.send_event(UserEvent::TrayMenu(event.id));
        }));
    }

    let mut app = GuiApp::new(
        proxy,
        ipc_guard,
        shared_telemetry,
        screenshot_out,
        screenshot_redact,
        auto_exit_ms,
        initial_view,
        initial_disk_mode,
        harness,
    );
    let _ = &app.cadence_coord;
    event_loop
        .run_app(&mut app)
        .expect("winit event loop failed");
}

#[cfg(test)]
mod menu_target_tests {
    use super::*;
    use crate::faces::ColumnDisplayStyle;
    use crate::shell::format_status_bar_text;
    use crate::views::dashboard::{rank_top_cpu_processes, summary_tile_route};
    use crate::views::processes::{ProcessRowAction, process_visible_limit, resolve_menu_target};
    use crate::widgets::meters::draw_responsive_bar_row;
    use nexus_core::{Metric, MetricQuality, ProcessSnapshot, ProviderHealth, ProviderHealthState};

    fn key(pid: i32) -> ProcessKey {
        ProcessKey {
            pid,
            creation_token_us: 1,
            uid: None,
        }
    }

    #[test]
    fn menu_action_uses_captured_key_not_row_slot() {
        let live = [key(2), key(1), key(3)]; // re-sorted since the menu opened
        assert_eq!(
            resolve_menu_target(Some(key(1)), live.iter().copied()),
            Some(key(1))
        );
    }

    #[test]
    fn menu_action_refuses_exited_process() {
        let live = [key(2), key(3)];
        assert_eq!(
            resolve_menu_target(Some(key(1)), live.iter().copied()),
            None
        );
        assert_eq!(resolve_menu_target(None, live.iter().copied()), None);
    }

    #[test]
    fn status_bar_formats_quiet_health_strip_and_optional_suffixes() {
        let mut snap = SystemSnapshot::new_empty(1, 100);
        snap.provider_health.push(ProviderHealth {
            id: CompactString::const_new("macos.cpu"),
            state: ProviderHealthState::Healthy,
            consecutive_failures: 0,
            last_success_at_ns: 100,
            last_error: None,
        });
        snap.provider_health.push(ProviderHealth {
            id: CompactString::const_new("macos.memory"),
            state: ProviderHealthState::Healthy,
            consecutive_failures: 0,
            last_success_at_ns: 100,
            last_error: None,
        });

        assert_eq!(
            format_status_bar_text(&snap, Some("192.0.2.40"), 0, ""),
            "Native providers healthy · 0 processes · IP 192.0.2.40"
        );
        assert_eq!(
            format_status_bar_text(&snap, Some("192.0.2.40"), 2, "Gaming Mode on"),
            "Native providers healthy · 0 processes · IP 192.0.2.40 · Alerts: 2 · Gaming Mode on"
        );

        snap.provider_health[1].state = ProviderHealthState::Unavailable;
        assert_eq!(
            format_status_bar_text(&snap, None, 0, ""),
            "Native providers degraded (1/2) · 0 processes · IP unavailable"
        );
    }

    #[test]
    fn summary_tile_routing_maps_each_component_to_expected_perf_subtab() {
        assert_eq!(
            summary_tile_route(SummaryTileTarget::CpuMeter),
            (Destination::Performance, PerfSubTab::Cpu)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::CpuOverview),
            (Destination::Performance, PerfSubTab::Cpu)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::PowerMeter),
            (Destination::Performance, PerfSubTab::Energy)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::TempMeter),
            (Destination::Performance, PerfSubTab::Thermals)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::GpuMeter),
            (Destination::Performance, PerfSubTab::Gpu)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::MemoryUtilization),
            (Destination::Performance, PerfSubTab::Memory)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::Network),
            (Destination::Performance, PerfSubTab::Network)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::Disks),
            (Destination::Performance, PerfSubTab::Disks)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::AneNpu),
            (Destination::Performance, PerfSubTab::Npu)
        );
        assert_eq!(
            summary_tile_route(SummaryTileTarget::SystemPressureHealth),
            (Destination::Performance, PerfSubTab::Memory)
        );
    }

    #[test]
    fn top_cpu_process_ranking_and_jump_visibility_work() {
        let prov = nexus_core::MetricProvenance {
            source: nexus_core::SourceId(1),
            unit_tag: None,
            sampled_at_ns: 100,
            window_ns: 100,
            quality: MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let mk_proc = |pid: i32, cpu: f64, mem_mib: f64| ProcessSnapshot {
            key: ProcessKey {
                pid,
                creation_token_us: pid as u64,
                uid: Some(501),
            },
            ppid: 1,
            name: CompactString::from(format!("proc_{pid}")),
            cpu_percent: Metric::measured(cpu, prov),
            phys_footprint_bytes: Metric::measured(mem_mib * 1024.0 * 1024.0, prov),
            resident_bytes: Metric::measured(mem_mib * 1024.0 * 1024.0, prov),
            disk_read_bytes: Metric::measured(0.0, prov),
            disk_write_bytes: Metric::measured(0.0, prov),
            exited_at_ns: None,
        };
        let procs = vec![
            mk_proc(10, 4.0, 2000.0),
            mk_proc(20, 42.5, 100.0),
            mk_proc(30, 18.0, 500.0),
            mk_proc(40, 18.0, 900.0),
        ];
        let ranked = rank_top_cpu_processes(&procs, 3);
        assert_eq!(
            ranked.iter().map(|p| p.key.pid).collect::<Vec<_>>(),
            vec![20, 40, 30]
        );

        let mut snap = SystemSnapshot::new_empty(1, 100);
        for i in 1..=80 {
            snap.processes.push(mk_proc(
                i,
                if i == 75 { 80.0 } else { 1.0 },
                (100 - i) as f64,
            ));
        }
        let mut table = crate::views::ProcessTableState::new();
        let rows = table.build_rows(&snap);
        assert_eq!(process_visible_limit(&rows, None, 60), 60);
        // PID 75 has small memory so in default Memory-descending sort it sits past index 60.
        let limit = process_visible_limit(&rows, Some(75), 60);
        assert!(limit > 60, "expected visible limit > 60, got {limit}");
        assert!(rows.iter().take(limit).any(|r| r.snapshot.key.pid == 75));
    }

    #[test]
    fn ensure_pid_visible_in_tree_expands_collapsed_ancestors() {
        let prov = nexus_core::MetricProvenance {
            source: nexus_core::SourceId(1),
            unit_tag: None,
            sampled_at_ns: 100,
            window_ns: 100,
            quality: MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let mk_proc = |pid: i32, ppid: i32| ProcessSnapshot {
            key: ProcessKey {
                pid,
                creation_token_us: pid as u64,
                uid: Some(501),
            },
            ppid,
            name: CompactString::from(format!("proc_{pid}")),
            cpu_percent: Metric::measured(1.0, prov),
            phys_footprint_bytes: Metric::measured(64.0 * 1024.0 * 1024.0, prov),
            resident_bytes: Metric::measured(64.0 * 1024.0 * 1024.0, prov),
            disk_read_bytes: Metric::measured(0.0, prov),
            disk_write_bytes: Metric::measured(0.0, prov),
            exited_at_ns: None,
        };
        let mut snap = SystemSnapshot::new_empty(1, 100);
        snap.processes.push(mk_proc(10, 1));
        snap.processes.push(mk_proc(20, 10));
        snap.processes.push(mk_proc(30, 20));

        let mut table = crate::views::ProcessTableState::new();
        table.set_tree(true);
        let initial = table.build_rows(&snap);
        // Only root PID 10 starts expanded, so child PID 20 is visible while grandchild PID 30 is collapsed.
        assert!(initial.iter().any(|r| r.snapshot.key.pid == 20));
        assert!(!initial.iter().any(|r| r.snapshot.key.pid == 30));

        // Jumping to PID 30 expands its ancestors and makes it visible.
        table.ensure_pid_visible_in_tree(&snap, 30);
        let expanded = table.build_rows(&snap);
        assert!(expanded.iter().any(|r| r.snapshot.key.pid == 30));

        // Collapsing root PID 10 hides grandchild PID 30 again, and re-jumping reveals it.
        table.toggle_tree_node(&snap.processes[0].key);
        let collapsed = table.build_rows(&snap);
        assert!(!collapsed.iter().any(|r| r.snapshot.key.pid == 30));

        table.ensure_pid_visible_in_tree(&snap, 30);
        let re_expanded = table.build_rows(&snap);
        assert!(re_expanded.iter().any(|r| r.snapshot.key.pid == 30));
    }

    #[test]
    fn benchmark_subtab_defaults_and_installed_apps_and_process_actions_match_spec() {
        assert_eq!(BenchmarkSubTab::default(), BenchmarkSubTab::OverallScore);
        assert_eq!(BenchmarkSubTab::ALL.len(), 5);
        assert_eq!(BenchmarkSubTab::OverallScore.suites().len(), 4);
        assert_eq!(BenchmarkSubTab::Cpu.suites(), vec![BenchmarkCategory::CPU]);
        assert_eq!(
            BenchmarkSubTab::Internet.category(),
            Some(BenchmarkCategory::Internet)
        );

        let app_cols = crate::faces::default_app_columns();
        let visible_ids: Vec<&str> = app_cols
            .iter()
            .filter(|c| c.style != ColumnDisplayStyle::Hidden)
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(visible_ids, vec!["name", "size"]);

        #[cfg(target_os = "macos")]
        assert!(!ProcessRowAction::ALL.contains(&ProcessRowAction::Affinity));
        #[cfg(not(target_os = "macos"))]
        assert!(ProcessRowAction::ALL.contains(&ProcessRowAction::Affinity));
    }

    #[test]
    fn prune_history_map_respects_keep_keys_grace_and_512_cap() {
        use std::collections::HashSet;

        let t0 = Instant::now();
        let t_now = t0 + Duration::from_secs(130);
        let mut map: HashMap<CompactString, TrackedHistoryEntry> = HashMap::new();
        map.insert(
            CompactString::from("kept/old"),
            TrackedHistoryEntry {
                graph: CompressedHistoryGraph::new(16),
                last_seen: t0,
            },
        );
        map.insert(
            CompactString::from("dropped/expired"),
            TrackedHistoryEntry {
                graph: CompressedHistoryGraph::new(16),
                last_seen: t0,
            },
        );
        map.insert(
            CompactString::from("dropped/grace"),
            TrackedHistoryEntry {
                graph: CompressedHistoryGraph::new(16),
                last_seen: t0 + Duration::from_secs(20),
            },
        );

        let keep: HashSet<CompactString> = [CompactString::from("kept/old")].into_iter().collect();
        prune_history_map(&mut map, &keep, t_now);

        assert!(map.contains_key("kept/old"));
        assert!(!map.contains_key("dropped/expired"));
        assert!(map.contains_key("dropped/grace"));

        // Verify 512 emergency cap
        for i in 0..600 {
            map.insert(
                CompactString::from(format!("sensor/{i}")),
                TrackedHistoryEntry {
                    graph: CompressedHistoryGraph::new(16),
                    last_seen: t_now,
                },
            );
        }
        prune_history_map(&mut map, &keep, t_now);
        assert_eq!(map.len(), 512);
        assert!(map.contains_key("kept/old"));
    }

    #[test]
    fn bounded_applied_actions_dedups_prunes_dead_and_enforces_cap() {
        let mut applied = BoundedAppliedActions::new(MAX_APPLIED_AUTOMATION_ACTIONS);
        let mk_key = |pid: i32| ProcessKey {
            pid,
            creation_token_us: pid as u64,
            uid: Some(501),
        };
        let k1 = mk_key(101);
        let k2 = mk_key(102);

        assert!(applied.insert(k1, CompactString::new("ab_throttle")));
        assert!(!applied.insert(k1, CompactString::new("ab_throttle")));
        assert!(applied.insert(k1, CompactString::new("rule_eco_on")));
        assert!(applied.insert(k2, CompactString::new("ab_throttle")));

        let live: HashSet<ProcessKey> = [k1].into_iter().collect();
        applied.prune_dead(&live);
        // k2 was pruned so it can be inserted again; k1 retained both tags.
        assert!(!applied.insert(k1, CompactString::new("ab_throttle")));
        assert!(applied.insert(k2, CompactString::new("ab_throttle")));

        applied.clear();
        assert!(applied.insert(k1, CompactString::new("ab_throttle")));

        // Verify 2,048 FIFO cap
        applied.clear();
        for pid in 0..2050 {
            assert!(applied.insert(mk_key(pid), CompactString::new("cap_tag")));
        }
        assert_eq!(applied.set.len(), MAX_APPLIED_AUTOMATION_ACTIONS);
        // Earliest two entries (pid 0, 1) should have been evicted; pid 2 remains.
        assert!(!applied.insert(mk_key(2), CompactString::new("cap_tag")));
        assert!(applied.insert(mk_key(0), CompactString::new("cap_tag")));
    }

    #[test]
    fn dispatch_automation_actions_sends_expected_actions_and_dedups_until_restore() {
        let prov = nexus_core::MetricProvenance {
            source: nexus_core::SourceId(1),
            unit_tag: None,
            sampled_at_ns: 100,
            window_ns: 100,
            quality: MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let mk_proc = |pid: i32| ProcessSnapshot {
            key: ProcessKey {
                pid,
                creation_token_us: pid as u64,
                uid: Some(501),
            },
            ppid: 1,
            name: CompactString::from(format!("proc_{pid}")),
            cpu_percent: Metric::measured(10.0, prov),
            phys_footprint_bytes: Metric::measured(1024.0 * 1024.0, prov),
            resident_bytes: Metric::measured(1024.0 * 1024.0, prov),
            disk_read_bytes: Metric::measured(0.0, prov),
            disk_write_bytes: Metric::measured(0.0, prov),
            exited_at_ns: None,
        };
        let p1 = mk_proc(10);
        let p2 = mk_proc(20);
        let p3 = mk_proc(30);
        let dead_key = ProcessKey {
            pid: 99,
            creation_token_us: 99,
            uid: Some(501),
        };

        let mut snap = SystemSnapshot::new_empty(1, 100);
        snap.processes.push(p1.clone());
        snap.processes.push(p2.clone());
        snap.processes.push(p3.clone());

        let rules = vec![
            ProcessRule {
                id: CompactString::new("r_disallow"),
                disallowed: true,
                ..ProcessRule::default()
            },
            ProcessRule {
                id: CompactString::new("r_tune"),
                target_priority: Some(12),
                efficiency_mode: Some(false),
                affinity_mask: Some(0b1010),
                watchdog_action: WatchdogAction::SetEfficiencyMode,
                ..ProcessRule::default()
            },
        ];

        let triggers = vec![
            nexus_automation::RuleTriggerEvent {
                rule_id: CompactString::new("r_disallow"),
                process_key: p1.key,
                process_name: p1.name.clone(),
                target_priority: None,
                affinity_mask: None,
                receipt: None,
                watchdog_action: WatchdogAction::None,
                prevent_sleep: false,
                disallowed: true,
                max_instances_exceeded: false,
            },
            nexus_automation::RuleTriggerEvent {
                rule_id: CompactString::new("r_tune"),
                process_key: p2.key,
                process_name: p2.name.clone(),
                target_priority: Some(12),
                affinity_mask: Some(0b1010),
                receipt: None,
                watchdog_action: WatchdogAction::SetEfficiencyMode,
                prevent_sleep: false,
                disallowed: false,
                max_instances_exceeded: false,
            },
        ];

        let ab = AutoBalanceService::default();
        let idle = IdleThrottleService::default();
        let mut applied = BoundedAppliedActions::new(MAX_APPLIED_AUTOMATION_ACTIONS);
        let (tx, rx) = std::sync::mpsc::sync_channel::<(ProcessKey, ProcessAction)>(32);

        let ab_throttle = nexus_automation::AutoBalanceOutcome {
            throttled: vec![nexus_core::PriorityRestoreReceipt {
                key: p3.key,
                process_name: p3.name.clone(),
                original_priority: 0,
                original_affinity_mask: None,
                applied_by_rule_id: CompactString::new("autobalance"),
                applied_at_unix_ms: 100,
            }],
            restored: vec![],
        };
        let idle_throttle = nexus_automation::IdleThrottleOutcome {
            newly_throttled: vec![nexus_core::PriorityRestoreReceipt {
                key: p2.key,
                process_name: p2.name.clone(),
                original_priority: 0,
                original_affinity_mask: None,
                applied_by_rule_id: CompactString::new("idle_throttle"),
                applied_at_unix_ms: 100,
            }],
            ..Default::default()
        };

        dispatch_automation_actions(
            &AutomationEvalBatch {
                snap: &snap,
                rules: &rules,
                triggers: &triggers,
                ab_throttle_nice: ab.throttle_nice,
                ab_out: &ab_throttle,
                idle_target_nice: idle.target_nice,
                idle_out: &idle_throttle,
            },
            &mut applied,
            &tx,
        );

        let first_batch: Vec<_> = rx.try_iter().collect();
        assert!(first_batch.contains(&(p1.key, ProcessAction::Terminate)));
        assert!(first_batch.contains(&(p2.key, ProcessAction::SetEfficiencyMode(true))));
        assert!(first_batch.contains(&(p2.key, ProcessAction::SetPriority(12))));
        if nexus_automation::affinity_supported() {
            assert!(first_batch.contains(&(p2.key, ProcessAction::SetAffinity(vec![1, 3]))));
        }
        assert!(first_batch.contains(&(p3.key, ProcessAction::SetPriority(ab.throttle_nice))));
        assert!(first_batch.contains(&(p2.key, ProcessAction::SetPriority(idle.target_nice))));

        // Second tick with identical state should dispatch nothing due to dedup.
        dispatch_automation_actions(
            &AutomationEvalBatch {
                snap: &snap,
                rules: &rules,
                triggers: &triggers,
                ab_throttle_nice: ab.throttle_nice,
                ab_out: &ab_throttle,
                idle_target_nice: idle.target_nice,
                idle_out: &idle_throttle,
            },
            &mut applied,
            &tx,
        );
        assert!(rx.try_iter().next().is_none());

        // Restore p3 and p2 (live) and dead_key (not in snapshot -> ignored).
        let ab_restore = nexus_automation::AutoBalanceOutcome {
            throttled: vec![],
            restored: vec![
                nexus_core::PriorityRestoreReceipt {
                    key: p3.key,
                    process_name: p3.name.clone(),
                    original_priority: 0,
                    original_affinity_mask: None,
                    applied_by_rule_id: CompactString::new("autobalance"),
                    applied_at_unix_ms: 200,
                },
                nexus_core::PriorityRestoreReceipt {
                    key: dead_key,
                    process_name: CompactString::new("dead"),
                    original_priority: 0,
                    original_affinity_mask: None,
                    applied_by_rule_id: CompactString::new("autobalance"),
                    applied_at_unix_ms: 200,
                },
            ],
        };
        let idle_restore = nexus_automation::IdleThrottleOutcome {
            restored: vec![nexus_core::PriorityRestoreReceipt {
                key: p2.key,
                process_name: p2.name.clone(),
                original_priority: 0,
                original_affinity_mask: None,
                applied_by_rule_id: CompactString::new("idle_throttle"),
                applied_at_unix_ms: 200,
            }],
            ..Default::default()
        };
        dispatch_automation_actions(
            &AutomationEvalBatch {
                snap: &snap,
                rules: &rules,
                triggers: &[],
                ab_throttle_nice: ab.throttle_nice,
                ab_out: &ab_restore,
                idle_target_nice: idle.target_nice,
                idle_out: &idle_restore,
            },
            &mut applied,
            &tx,
        );
        let restored_batch: Vec<_> = rx.try_iter().collect();
        assert_eq!(
            restored_batch,
            vec![
                (p3.key, ProcessAction::SetPriority(0)),
                (p2.key, ProcessAction::SetPriority(0)),
            ]
        );

        // Re-throttling p3 after restore should dispatch again.
        dispatch_automation_actions(
            &AutomationEvalBatch {
                snap: &snap,
                rules: &rules,
                triggers: &[],
                ab_throttle_nice: ab.throttle_nice,
                ab_out: &ab_throttle,
                idle_target_nice: idle.target_nice,
                idle_out: &nexus_automation::IdleThrottleOutcome::default(),
            },
            &mut applied,
            &tx,
        );
        let rethrottled_batch: Vec<_> = rx.try_iter().collect();
        assert_eq!(
            rethrottled_batch,
            vec![(p3.key, ProcessAction::SetPriority(ab.throttle_nice))]
        );
    }

    #[test]
    fn responsive_bar_row_respects_scroll_area_clip_rect() {
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(600.0, 500.0),
            )),
            ..Default::default()
        };
        let mut scroll_bottom = 0.0_f32;
        let mut output = ctx.run_ui(raw_input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let out = egui::ScrollArea::vertical()
                    .id_salt("test_bar_row_clip")
                    .max_height(100.0)
                    .show(ui, |ui| {
                        for idx in 0..16 {
                            draw_responsive_bar_row(
                                ui,
                                &format!("Thread #{idx}"),
                                false,
                                true,
                                0.5,
                                7.0,
                                Color32::LIGHT_BLUE,
                                "50.0%",
                                None,
                            );
                        }
                    });
                scroll_bottom = out.inner_rect.bottom();
            });
        });

        assert!(scroll_bottom > 0.0 && scroll_bottom <= 150.0);
        // Every text/shape emitted by the scrolled rows must remain clipped
        // inside the ScrollArea viewport (not overflowing onto cards below).
        for clipped in &output.shapes {
            if let egui::epaint::Shape::Text(_) = &clipped.shape {
                assert!(
                    clipped.clip_rect.bottom() <= scroll_bottom + 1.5,
                    "scrolled row text clip_rect bottom {} exceeded scroll viewport bottom {}",
                    clipped.clip_rect.bottom(),
                    scroll_bottom
                );
            }
        }
        output.textures_delta.clear();
    }
}
