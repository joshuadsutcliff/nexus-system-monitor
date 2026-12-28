#[path = "dashboard_concepts.rs"]
mod dashboard_concepts;
#[path = "rail_icons.rs"]
mod rail_icons;

use crate::TaskManagerApp;
use crate::assets::{UI_APP_ICON_PNG, load_standalone_fonts};
use crate::confirm::ProcAction;
use crate::desktop_views::{
    AutomationActionRecord, AutomationRuntimeState, ColorWheelState, DiskSubTab,
    FileLockFinderState, FileLockModalAction, GuiView, PlatformDataCache, SensorAndAiSettings,
    SlimBannerSpec, SysInfoCategory, WelcomeTourState, draw_configure_columns_panel,
    draw_connections_view, draw_disk_space_extra_tabs, draw_disk_top_entries_list,
    draw_drivers_view, draw_file_lock_finder_modal, draw_hig_command_box, draw_inline_hbar,
    draw_inline_sparkline, draw_installed_apps_view, draw_mini_sparkline_f32,
    draw_multi_series_history_canvas, draw_multi_series_history_canvas_with_units,
    draw_power_and_freq_view, draw_power_rail_row, draw_services_view, draw_single_vfd_bar,
    draw_slim_permission_banner, draw_startup_view, draw_system_info_and_health_view,
    draw_users_view, draw_welcome_tour_modal, draw_wireless_radar_view, format_bytes,
    format_metric_bytes, format_unix_timestamp_utc, health_level_hig_color, hig_amber, hig_blue,
    hig_card, hig_card_header, hig_card_header_with_pill, hig_columns_2_equal,
    hig_columns_2_equal_idx, hig_gray, hig_green, hig_purple, hig_red, hig_status_pill,
    hig_view_header, metric_mib, open_macos_privacy_pane, provenance_badge_label,
    srgb_rgba_to_color32, srgb_to_color32, trigger_wireless_scans,
};
use crate::faces::{
    ColumnDisplayStyle, CompressedHistoryGraph, DashboardTile, FaceKind, SensorPath,
    SensorRegistry, SensorValue, TableColumnConfig, WorkspaceProfile, build_disk_shader_blobs,
    build_vector_tunnel_segments, default_process_columns,
};
use crate::ipc::{
    InstanceLockOutcome, IpcCommand, SCREENSAVER_STALENESS_LIMIT, SharedScreensaverTelemetry,
    SingleInstanceGuard, acquire_single_instance_with_telemetry, default_ipc_socket_path,
};
use crate::prefs::{
    UserPreferences, app_support_dir, clamp_text_size_percent, default_telemetry_db_path,
};
use crate::settings_views::{SettingsTab, SettingsViewCtx, draw_settings_view};
use crate::shaders::{
    GpuDiskBlob, GpuDiskUniforms, GpuNexusGlassUniforms, GpuTunnelUniforms, SHADER_BENCHMARK_WGSL,
    SHADER_DISK_SPACE_WGSL, SHADER_NEXUSGLASS_WGSL, SHADER_VECTOR_TUNNEL_WGSL,
};
use crate::theme::spacing::{
    ROW_HEIGHT, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION,
    TEXT_TITLE,
};
use crate::theme::{CrystalGlassPreset, Density, ResolvedPopoutView, ThemePresetMetadata};
use crate::views::{Destination, PerfSubTab, ProcessGroupingMode, ProcessTableRowView};
use compact_str::CompactString;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Key, Pos2, Rect,
    RichText, Stroke, Vec2, ViewportId,
};
use egui_wgpu::winit::Painter;
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, ScreenDescriptor};
use nexus_automation::{
    ActionCoordinator, ActionError, ActionRequest, AlertsService, AutoBalanceService,
    GamingModeService, IdleThrottleService, MemoryReclaimService, PRIORITY_PRESET_VALUES,
    PerformanceProfileService, ProcessAction, ProcessActionType, ProcessRule, QuietHoursService,
    RulesEngine, SleepPreventionService, WatchdogAction, now_unix_ms,
};
use nexus_collectors_macos::MacCollector;
use nexus_collectors_macos::system_ops::{
    MacOsUncachedDiskIo, SensorBridgeConfig, StorageInspectorEntry, collect_mounted_volumes,
    collect_storage_inspector, collect_system_hardware, find_file_locks, sample_wallpaper_rgb8,
    set_sensor_bridge_config, statvfs_volume_bytes,
};
use nexus_core::{
    CadenceCoordinator, CadenceLease, DEFAULT_BENCHMARK_DURATION_SECS, DEFAULT_NEXUS_BASELINE,
    DisplayMode, DomainMask, HealthLevel, HealthScoring, HostPlatform, LanRadarReport,
    LogicalProcessorClass, Metric, MetricQuality, MetricReading, PopoutMode, ProcessKey,
    ProcessSnapshot, ProviderHealthState, RemoteServerHandle, SnapshotHub, SystemHardwareSummary,
    SystemSnapshot, ValueState, VfdTextColor, WirelessScanReport, benchmark_ratios,
    format_perf_levels, nexus_score, run_cpu_suite, six_character_ratio,
};
use nexus_disk::{
    BenchmarkCategory, BenchmarkHistoryStore, CategoryTotal, DiskCategory, DiskNode,
    DiskScanOmissions, DiskScanReport, DiskScanUpdate, DiskSnapshotDiff, DiskSnapshotInfo,
    DiskSnapshotStore, DuplicateGroup, MAX_TRACE_BYTES, MetricsHistoryStore, NexusTracePlayer,
    NexusTraceRecorder, SnapshotDatabase, SnapshotDiffer, TreemapRect,
    default_benchmark_history_path, default_disk_snapshots_db_path, default_traces_dir,
    entry_at_normalized, run_disk_benchmark, scan_directory_streaming_into_channel,
};
use raw_window_handle::HasWindowHandle;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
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
use winit::window::{Window, WindowId, WindowLevel};

#[derive(Debug, Clone)]
enum UserEvent {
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
const PREFS_SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct TrayMenuState {
    _tray_icon: TrayIcon,
    _menu: Menu,
    summary_item: MenuItem,
    id_open_main: MenuId,
    id_toggle_popout: MenuId,
    id_toggle_gaming: MenuId,
    id_update: MenuId,
    id_quit: MenuId,
    last_title: String,
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
struct TrayMenuState;

/// Width reserved at the left of the top toolbar for the macOS traffic lights,
/// which float over the full-size content view.
#[cfg(target_os = "macos")]
const MACOS_TRAFFIC_LIGHT_INSET: f32 = 76.0;

/// Pins the DX12 shader compiler to Fxc (built into Windows).
///
/// Crash fix: wgpu's default `Dx12Compiler::Auto` loads `dxcompiler.dll` by bare name, so the
/// Windows DLL search order (PATH) can pick up a foreign copy, for example Obsidian's
/// 1.8.2505.0 build, which faulted at startup with exception 0xc000001d (event 1000).
/// Nexus ships no DXC, so Fxc means no foreign DLL can ever be loaded.
#[cfg(target_os = "windows")]
fn pin_dx12_fxc(create_new: &mut egui_wgpu::WgpuSetupCreateNew) {
    create_new
        .instance_descriptor
        .backend_options
        .dx12
        .shader_compiler = wgpu::Dx12Compiler::Fxc;
}

/// Creates a memory-conscious `egui_wgpu::WgpuConfiguration`.
/// On Windows, selects `Backends::DX12` only so `wgpu` does not load both DX12 and Vulkan/GL
/// driver ICDs into the process working set at startup, and hints `MemoryHints::MemoryUsage`.
fn default_wgpu_configuration() -> egui_wgpu::WgpuConfiguration {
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
struct SharedAutomationConfig {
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

const MAX_APPLIED_AUTOMATION_ACTIONS: usize = 2_048;

/// Bounded deduplication set for automated process actions, keyed by `(ProcessKey, action_tag)`.
struct BoundedAppliedActions {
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

fn try_dispatch_action(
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

struct AutomationEvalBatch<'a> {
    snap: &'a SystemSnapshot,
    rules: &'a [ProcessRule],
    triggers: &'a [nexus_automation::RuleTriggerEvent],
    ab_throttle_nice: i32,
    ab_out: &'a nexus_automation::AutoBalanceOutcome,
    idle_target_nice: i32,
    idle_out: &'a nexus_automation::IdleThrottleOutcome,
}

fn dispatch_automation_actions(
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

/// Custom `wgpu` pipeline resources stored inside `egui_wgpu::Renderer::callback_resources`.
struct CustomGpuPipelines {
    format: wgpu::TextureFormat,
    disk_pipeline: wgpu::RenderPipeline,
    disk_bind_group: wgpu::BindGroup,
    disk_blob_buf: wgpu::Buffer,
    disk_uniform_buf: wgpu::Buffer,
    tunnel_pipeline: wgpu::RenderPipeline,
    tunnel_bind_group: wgpu::BindGroup,
    tunnel_seg_buf: wgpu::Buffer,
    tunnel_uniform_buf: wgpu::Buffer,
    tunnel_seg_count: u32,
    nexusglass_bind_layout: wgpu::BindGroupLayout,
    nexusglass_pipeline: wgpu::RenderPipeline,
    nexusglass_down_pipeline: wgpu::RenderPipeline,
    nexusglass_bind_group: wgpu::BindGroup,
    nexusglass_uniform_buf: wgpu::Buffer,
    nexusglass_backdrop_tex: wgpu::Texture,
    nexusglass_sampler: wgpu::Sampler,
    nexusglass_tex_size: (u32, u32),
    nexusglass_mip_count: u32,
    nexusglass_down_uniform_bufs: Vec<wgpu::Buffer>,
    nexusglass_mip_views: Vec<wgpu::TextureView>,
    nexusglass_down_bind_groups: Vec<wgpu::BindGroup>,
    nexusglass_uploaded_rev: u64,
}

impl CustomGpuPipelines {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let disk_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus_disk_space_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_DISK_SPACE_WGSL.into()),
        });
        let disk_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus_disk_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let disk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus_disk_pl"),
            bind_group_layouts: &[Some(&disk_bind_layout)],
            immediate_size: 0,
        });
        let disk_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus_disk_rp"),
            layout: Some(&disk_layout),
            vertex: wgpu::VertexState {
                module: &disk_shader,
                entry_point: Some("diskVertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &disk_shader,
                entry_point: Some("diskFragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let disk_blob_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_disk_blobs"),
            size: (48 * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let disk_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_disk_uniforms"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let disk_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus_disk_bg"),
            layout: &disk_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: disk_blob_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: disk_uniform_buf.as_entire_binding(),
                },
            ],
        });

        let tunnel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus_vector_tunnel_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_VECTOR_TUNNEL_WGSL.into()),
        });
        let tunnel_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("nexus_tunnel_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let tunnel_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus_tunnel_pl"),
            bind_group_layouts: &[Some(&tunnel_bind_layout)],
            immediate_size: 0,
        });
        let tunnel_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus_tunnel_rp"),
            layout: Some(&tunnel_layout),
            vertex: wgpu::VertexState {
                module: &tunnel_shader,
                entry_point: Some("tunnelVertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &tunnel_shader,
                entry_point: Some("tunnelFragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let tunnel_seg_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_tunnel_segs"),
            size: (48 * 256) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tunnel_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_tunnel_uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tunnel_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus_tunnel_bg"),
            layout: &tunnel_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: tunnel_seg_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tunnel_uniform_buf.as_entire_binding(),
                },
            ],
        });

        let nexusglass_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus_nexusglass_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_NEXUSGLASS_WGSL.into()),
        });
        let nexusglass_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("nexus_nexusglass_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let nexusglass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus_nexusglass_pl"),
            bind_group_layouts: &[Some(&nexusglass_bind_layout)],
            immediate_size: 0,
        });
        let nexusglass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus_nexusglass_rp"),
            layout: Some(&nexusglass_layout),
            vertex: wgpu::VertexState {
                module: &nexusglass_shader,
                entry_point: Some("nexusglassVertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &nexusglass_shader,
                entry_point: Some("nexusglassFragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let nexusglass_down_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("nexus_nexusglass_down_pl"),
                bind_group_layouts: &[Some(&nexusglass_bind_layout)],
                immediate_size: 0,
            });
        let nexusglass_down_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("nexus_nexusglass_down_rp"),
                layout: Some(&nexusglass_down_layout),
                vertex: wgpu::VertexState {
                    module: &nexusglass_shader,
                    entry_point: Some("nexusglassVertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &nexusglass_shader,
                    entry_point: Some("nexusglassDown"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        let nexusglass_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_nexusglass_uniforms"),
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let nexusglass_backdrop_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nexus_nexusglass_backdrop_dummy"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let nexusglass_backdrop_view =
            nexusglass_backdrop_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let nexusglass_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nexus_nexusglass_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let nexusglass_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus_nexusglass_bg"),
            layout: &nexusglass_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: nexusglass_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&nexusglass_backdrop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&nexusglass_sampler),
                },
            ],
        });

        Self {
            format,
            disk_pipeline,
            disk_bind_group,
            disk_blob_buf,
            disk_uniform_buf,
            tunnel_pipeline,
            tunnel_bind_group,
            tunnel_seg_buf,
            tunnel_uniform_buf,
            tunnel_seg_count: 144,
            nexusglass_bind_layout,
            nexusglass_pipeline,
            nexusglass_down_pipeline,
            nexusglass_bind_group,
            nexusglass_uniform_buf,
            nexusglass_backdrop_tex,
            nexusglass_sampler,
            nexusglass_tex_size: (0, 0),
            nexusglass_mip_count: 1,
            nexusglass_down_uniform_bufs: Vec::new(),
            nexusglass_mip_views: Vec::new(),
            nexusglass_down_bind_groups: Vec::new(),
            nexusglass_uploaded_rev: 0,
        }
    }
}

#[derive(Clone)]
enum ShaderPassKind {
    DiskSpace {
        blobs: Vec<GpuDiskBlob>,
        uniforms: GpuDiskUniforms,
    },
    VectorTunnel {
        time_sec: f32,
        viewport: [f32; 2],
        edr_headroom: f32,
    },
}

struct WgslPaintCallback {
    format: wgpu::TextureFormat,
    pass: ShaderPassKind,
}

impl CallbackTrait for WgslPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let needs_init = match resources.get::<CustomGpuPipelines>() {
            Some(p) => p.format != self.format,
            None => true,
        };
        if needs_init {
            resources.insert(CustomGpuPipelines::new(device, self.format));
        }
        let Some(pipes) = resources.get_mut::<CustomGpuPipelines>() else {
            return Vec::new();
        };

        match &self.pass {
            ShaderPassKind::DiskSpace { blobs, uniforms } => {
                let mut raw_blobs = Vec::with_capacity(blobs.len() * 48);
                for b in blobs.iter().take(16) {
                    raw_blobs.extend_from_slice(&b.to_le_bytes());
                }
                if !raw_blobs.is_empty() {
                    queue.write_buffer(&pipes.disk_blob_buf, 0, &raw_blobs);
                }
                queue.write_buffer(&pipes.disk_uniform_buf, 0, &uniforms.to_le_bytes());
            }
            ShaderPassKind::VectorTunnel {
                time_sec,
                viewport,
                edr_headroom,
            } => {
                let segs = build_vector_tunnel_segments(viewport[0], viewport[1], *time_sec, 12);
                pipes.tunnel_seg_count = (segs.len().min(256)) as u32;
                let mut raw_segs = Vec::with_capacity(segs.len() * 48);
                for s in segs.iter().take(256) {
                    raw_segs.extend_from_slice(&s.to_le_bytes());
                }
                if !raw_segs.is_empty() {
                    queue.write_buffer(&pipes.tunnel_seg_buf, 0, &raw_segs);
                }
                let u = GpuTunnelUniforms {
                    viewport: *viewport,
                    dynamic_range: [*edr_headroom, if *edr_headroom > 1.0 { 1.0 } else { 0.0 }],
                };
                queue.write_buffer(&pipes.tunnel_uniform_buf, 0, &u.to_le_bytes());
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let Some(pipes) = callback_resources.get::<CustomGpuPipelines>() else {
            return;
        };
        match &self.pass {
            ShaderPassKind::DiskSpace { .. } => {
                render_pass.set_pipeline(&pipes.disk_pipeline);
                render_pass.set_bind_group(0, &pipes.disk_bind_group, &[]);
                render_pass.draw(0..3, 0..1);
            }
            ShaderPassKind::VectorTunnel { .. } => {
                render_pass.set_pipeline(&pipes.tunnel_pipeline);
                render_pass.set_bind_group(0, &pipes.tunnel_bind_group, &[]);
                render_pass.draw(0..6, 0..pipes.tunnel_seg_count);
            }
        }
    }
}

struct NexusGlassPaintCallback {
    format: wgpu::TextureFormat,
    uniforms: GpuNexusGlassUniforms,
    backdrop: Option<Arc<nexus_glass::BackdropFrame>>,
}

impl CallbackTrait for NexusGlassPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let needs_init = match resources.get::<CustomGpuPipelines>() {
            Some(p) => p.format != self.format,
            None => true,
        };
        if needs_init {
            resources.insert(CustomGpuPipelines::new(device, self.format));
        }
        let Some(pipes) = resources.get_mut::<CustomGpuPipelines>() else {
            return Vec::new();
        };

        let mut u = self.uniforms;
        if let Some(frame) = &self.backdrop
            && frame.width > 0
            && frame.height > 0
            && frame.bgra.len() == (frame.width as usize) * (frame.height as usize) * 4
        {
            if frame.revision != pipes.nexusglass_uploaded_rev
                || pipes.nexusglass_tex_size != (frame.width, frame.height)
            {
                if pipes.nexusglass_tex_size != (frame.width, frame.height) {
                    let max_mips =
                        32u32.saturating_sub(frame.width.max(frame.height).leading_zeros());
                    let mip_count = 7u32.min(max_mips).max(1);
                    let tex = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("nexus_nexusglass_backdrop_capture"),
                        size: wgpu::Extent3d {
                            width: frame.width,
                            height: frame.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: mip_count,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_DST
                            | wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    });
                    let full_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                    pipes.nexusglass_bind_group =
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("nexus_nexusglass_bg"),
                            layout: &pipes.nexusglass_bind_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: pipes.nexusglass_uniform_buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(&full_view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(
                                        &pipes.nexusglass_sampler,
                                    ),
                                },
                            ],
                        });

                    let mut mip_views = Vec::with_capacity(mip_count as usize);
                    for level in 0..mip_count {
                        mip_views.push(tex.create_view(&wgpu::TextureViewDescriptor {
                            label: Some("nexus_nexusglass_mip_view"),
                            base_mip_level: level,
                            mip_level_count: Some(1),
                            ..Default::default()
                        }));
                    }

                    let mut down_uniform_bufs =
                        Vec::with_capacity(mip_count.saturating_sub(1) as usize);
                    let mut down_bind_groups =
                        Vec::with_capacity(mip_count.saturating_sub(1) as usize);
                    for level in 1..mip_count {
                        let src_w = (frame.width >> (level - 1)).max(1);
                        let src_h = (frame.height >> (level - 1)).max(1);
                        let dst_w = (frame.width >> level).max(1);
                        let dst_h = (frame.height >> level).max(1);
                        let down_u =
                            GpuNexusGlassUniforms::for_downsample(src_w, src_h, dst_w, dst_h);
                        let buf = device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("nexus_nexusglass_down_uniforms"),
                            size: 112,
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        queue.write_buffer(&buf, 0, &down_u.to_le_bytes());
                        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("nexus_nexusglass_down_bg"),
                            layout: &pipes.nexusglass_bind_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(
                                        &mip_views[(level - 1) as usize],
                                    ),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(
                                        &pipes.nexusglass_sampler,
                                    ),
                                },
                            ],
                        });
                        down_uniform_bufs.push(buf);
                        down_bind_groups.push(bg);
                    }

                    pipes.nexusglass_backdrop_tex = tex;
                    pipes.nexusglass_tex_size = (frame.width, frame.height);
                    pipes.nexusglass_mip_count = mip_count;
                    pipes.nexusglass_mip_views = mip_views;
                    pipes.nexusglass_down_uniform_bufs = down_uniform_bufs;
                    pipes.nexusglass_down_bind_groups = down_bind_groups;
                }

                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &pipes.nexusglass_backdrop_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &frame.bgra,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * frame.width),
                        rows_per_image: Some(frame.height),
                    },
                    wgpu::Extent3d {
                        width: frame.width,
                        height: frame.height,
                        depth_or_array_layers: 1,
                    },
                );

                for level in 1..(pipes.nexusglass_mip_count as usize) {
                    let mut rpass = egui_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("nexus_nexusglass_down_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &pipes.nexusglass_mip_views[level],
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(&pipes.nexusglass_down_pipeline);
                    rpass.set_bind_group(0, &pipes.nexusglass_down_bind_groups[level - 1], &[]);
                    rpass.draw(0..3, 0..1);
                }

                pipes.nexusglass_uploaded_rev = frame.revision;
            }
            u.flags[2] = 1.0;
            u.uv_rect = frame.uv_rect;
        } else {
            u.flags[2] = 0.0;
            u.uv_rect = [0.0, 0.0, 1.0, 1.0];
        }

        queue.write_buffer(&pipes.nexusglass_uniform_buf, 0, &u.to_le_bytes());
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let Some(pipes) = callback_resources.get::<CustomGpuPipelines>() else {
            return;
        };
        render_pass.set_pipeline(&pipes.nexusglass_pipeline);
        render_pass.set_bind_group(0, &pipes.nexusglass_bind_group, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

struct BenchmarkUiState {
    running: bool,
    active_suite: String,
    progress: f32,
    status: String,
    cpu_single_mops: f64,
    cpu_multi_mops: f64,
    gpu_compute_gflops: f64,
    gpu_graphics_gflops: f64,
    disk_read_mbps: f64,
    disk_write_mbps: f64,
    net_down_mbps: f64,
    net_up_mbps: f64,
    history: BenchmarkHistoryStore,
}

impl BenchmarkUiState {
    fn load() -> Self {
        let history = BenchmarkHistoryStore::load(&default_benchmark_history_path());
        let (cpu_l, cpu_r) = history
            .latest(BenchmarkCategory::CPU)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        let (gpu_l, gpu_r) = history
            .latest(BenchmarkCategory::GPU)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        let (disk_l, disk_r) = history
            .latest(BenchmarkCategory::Disk)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        let (net_l, net_r) = history
            .latest(BenchmarkCategory::Internet)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        Self {
            running: false,
            active_suite: "Idle".to_string(),
            progress: 0.0,
            status: "Ready (5.0s per pass)".to_string(),
            cpu_single_mops: cpu_l,
            cpu_multi_mops: cpu_r,
            gpu_compute_gflops: gpu_l,
            gpu_graphics_gflops: gpu_r,
            disk_read_mbps: disk_l,
            disk_write_mbps: disk_r,
            net_down_mbps: net_l,
            net_up_mbps: net_r,
            history,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BenchmarkSubTab {
    #[default]
    OverallScore,
    Cpu,
    Gpu,
    Disk,
    Internet,
}

impl BenchmarkSubTab {
    pub const ALL: [Self; 5] = [
        Self::OverallScore,
        Self::Cpu,
        Self::Gpu,
        Self::Disk,
        Self::Internet,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::OverallScore => "Overall Score",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Disk => "Disk",
            Self::Internet => "Internet",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::OverallScore => {
                "Composite 100-point Nexus baseline across CPU, GPU, and uncached Disk."
            }
            Self::Cpu => "SplitMix64 throughput (5s single-core + 5s multi-core).",
            Self::Gpu => "Offscreen Metal / wgpu compute and graphics shader throughput.",
            Self::Disk => "Uncached sequential I/O (F_NOCACHE + F_FULLFSYNC).",
            Self::Internet => "Live HTTPS transfer throughput (download & upload).",
        }
    }

    pub const fn category(self) -> Option<BenchmarkCategory> {
        match self {
            Self::OverallScore => None,
            Self::Cpu => Some(BenchmarkCategory::CPU),
            Self::Gpu => Some(BenchmarkCategory::GPU),
            Self::Disk => Some(BenchmarkCategory::Disk),
            Self::Internet => Some(BenchmarkCategory::Internet),
        }
    }

    pub fn suites(self) -> Vec<BenchmarkCategory> {
        match self.category() {
            Some(c) => vec![c],
            None => BenchmarkCategory::ALL.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct LaunchHarnessOptions {
    preset_query: Option<String>,
    popout_skin_id: Option<String>,
    popout_settings: bool,
    text_scale: Option<u16>,
    /// `--density comfortable|compact`: the density for this run (not saved).
    density: Option<crate::theme::Density>,
    window_size: Option<(u32, u32)>,
    screensaver: bool,
    test_edit_drawer: bool,
    test_configure_columns: bool,
    test_column_catalog: bool,
    /// `--test-add-page <template>`: adds a page from the template in memory and opens it.
    test_add_page: Option<String>,
    /// `--test-confirm-switch`: dirty edit, then open the Dashboard page (ConfirmLeave check).
    test_confirm_switch: bool,
    /// `--test-export <path>`: writes the shown page's saved copy to `path` (no dialog).
    test_export: Option<PathBuf>,
    /// `--test-import <path>`: imports `path` as a new page (no dialog, in memory only).
    test_import: Option<PathBuf>,
    /// `--nexusglass`: enables opt-in NexusGlass for this run without saving prefs.
    nexusglass: bool,
    /// `--nexusglass-freeze`: holds the last backdrop frame behind the window.
    nexusglass_freeze: bool,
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
    }
}

/// The action that met a dirty page edit (Edit Page spec, `ConfirmLeave { intent }`). It runs
/// after Save or Discard and is dropped by Keep editing.
#[derive(Debug, Clone, PartialEq)]
enum EditIntent {
    /// The Edit toggle or Esc.
    CloseEditor,
    /// Navigate to another view.
    OpenView(GuiView),
    /// A command palette action that leaves the page.
    PaletteAction(u8),
    /// Quit the app (window close, tray or IPC quit, updater relaunch).
    Quit,
    /// Open another page (sidebar PAGES section).
    OpenPage(crate::pages::model::PageId),
    /// Add a page from a template; the new page opens in Editing.
    AddPage(crate::pages::model::TemplateId),
    /// Add an imported page that already passed the import checks; it opens in Viewing.
    ImportPage(Box<crate::pages::model::Page>),
}

/// A page action dialog (Edit Page spec, "Pages and templates").
#[derive(Debug, Clone, PartialEq)]
enum PageDialog {
    AddPage,
    Rename {
        id: crate::pages::model::PageId,
        text: String,
    },
    ConfirmReset(crate::pages::model::PageId),
    ConfirmDelete(crate::pages::model::PageId),
    /// A plain message, for example why an import was refused. Drawn at top level, so it
    /// shows on every view.
    Notice {
        title: String,
        text: String,
    },
}

/// Work a page dialog button schedules; it runs after the modal closes.
type PageDialogRun = Box<dyn FnOnce(&mut GuiApp)>;

/// A page action picked in a menu; applied after the menu closes.
#[derive(Debug, Clone, PartialEq)]
enum PageMenuAction {
    Dialog(PageDialog),
    Move(crate::pages::model::PageId, isize),
    SetHidden(crate::pages::model::PageId, bool),
    /// Export Page: the saved copy of this page to a `.nexuspage` file.
    Export(crate::pages::model::PageId),
    /// Import Page: a `.nexuspage` file as a new page.
    Import,
    /// Use Studio Dashboard: render the built-in Dashboard concept again instead of the
    /// saved custom tiles.
    UseStudioDashboard,
}

/// What an open page file dialog is for.
enum PageFileOp {
    /// The export bytes, made from the saved page when the dialog opened.
    Export {
        title: String,
        bytes: Vec<u8>,
    },
    Import,
    /// Export System Info report as UTF-8 `.txt`.
    SysInfoExport {
        content: String,
    },
}

/// An open native file dialog (rfd) for page export or import. rfd's guidance for windowed
/// apps: create the async dialog on the main thread and await it on another thread. The
/// dialog runs beside the UI (a sheet on macOS), so the frame loop never blocks on it. The
/// chosen path (`None` = cancelled) arrives on `rx`, read once per frame.
struct PendingPageFileDialog {
    op: PageFileOp,
    rx: std::sync::mpsc::Receiver<Option<PathBuf>>,
}

/// Drives one dialog future to completion on the current (helper) thread. Nothing else runs
/// on that thread, so a park and unpark waker is enough; no async runtime is needed.
fn block_on_dialog<F: std::future::Future>(fut: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl std::task::Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        if let std::task::Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

/// What the edit drawer shows (one drawer pattern for the page and for tiles).
#[derive(Debug, Clone, PartialEq)]
enum PageDrawer {
    Page,
    Tile(crate::pages::model::NodeId),
}

/// One picker row: path, label and the lowercased text the search matches.
struct PickerEntry {
    path: String,
    label: CompactString,
    kind: crate::faces::ValueKind,
    key: String,
}

/// Tile drawer picker data, valid for one discovery signature and one tile.
struct PickerCache {
    sig: u64,
    tile: crate::pages::model::NodeId,
    entries: Vec<PickerEntry>,
    kinds: HashMap<String, crate::faces::ValueKind>,
}

/// An edit action collected while the page draws; applied after the loop.
#[derive(Debug, Clone)]
enum PageEditOp {
    SelectRow(crate::pages::model::NodeId),
    SelectTile(crate::pages::model::NodeId),
    RemoveRow(crate::pages::model::NodeId),
    MoveRow {
        id: crate::pages::model::NodeId,
        target: crate::pages::model::NodeId,
    },
    AddColumn(crate::pages::model::NodeId),
    RemoveColumn(crate::pages::model::NodeId),
    AddSection(crate::pages::model::NodeId),
    RemoveSection(crate::pages::model::NodeId),
    AddTile(crate::pages::model::NodeId),
    MoveTile {
        id: crate::pages::model::NodeId,
        section: crate::pages::model::NodeId,
        before: Option<crate::pages::model::NodeId>,
    },
}

/// Drag payloads of the page editor. The mutation runs on release only.
#[derive(Debug, Clone)]
struct RowDrag(crate::pages::model::NodeId);
#[derive(Debug, Clone)]
struct TileDrag(crate::pages::model::NodeId);

/// The payload released over `resp`, taken only when it has type `T`. egui's take removes
/// the payload before the type check, so an unguarded call for the wrong type would destroy
/// a row drag released over a section or a tile.
fn release_payload<T: std::any::Any + Send + Sync>(resp: &egui::Response) -> Option<Arc<T>> {
    if egui::DragAndDrop::has_payload_of_type::<T>(&resp.ctx) {
        resp.dnd_release_payload::<T>()
    } else {
        None
    }
}

/// Collapsed sidebar icon rail width (outer, including margins).
const SIDEBAR_RAIL_W: f32 = 56.0;
/// Expanded Instrument Console sidebar width (outer).
const SIDEBAR_CONSOLE_W: f32 = 240.0;
/// Expanded Bento Studio sidebar width (outer).
const SIDEBAR_BENTO_W: f32 = 220.0;
/// Instrument Console auto-collapses to the rail below this viewport width.
const SIDEBAR_AUTO_COLLAPSE_BELOW: f32 = 960.0;
/// Below this animated width the sidebar draws rail content (monograms) instead of rows.
const SIDEBAR_RAIL_CONTENT_BELOW: f32 = 150.0;
/// Width spring stiffness: settles in roughly 250 ms.
const SIDEBAR_WIDTH_OMEGA: f32 = 16.0;

/// Top toolbar height per workspace layout (outer, including margins).
fn toolbar_height(layout: crate::style::WorkspaceLayout) -> f32 {
    match layout {
        crate::style::WorkspaceLayout::InstrumentConsole => 38.0,
        crate::style::WorkspaceLayout::BentoStudio => 42.0,
    }
}

/// Target sidebar width (outer).
///
/// - Instrument Console: a 56 px rail when the user collapsed it, the active view is
///   Settings, or the viewport is narrower than 960 px. Otherwise 240 px. Hover and pin
///   do not apply.
/// - Bento Studio: a 56 px rail by default, 220 px while hovered or pinned.
fn sidebar_target_width(
    layout: crate::style::WorkspaceLayout,
    view_is_settings: bool,
    viewport_w: f32,
    collapsed: bool,
    hovered: bool,
    pinned: bool,
) -> f32 {
    match layout {
        crate::style::WorkspaceLayout::InstrumentConsole => {
            if collapsed || view_is_settings || viewport_w < SIDEBAR_AUTO_COLLAPSE_BELOW {
                SIDEBAR_RAIL_W
            } else {
                SIDEBAR_CONSOLE_W
            }
        }
        crate::style::WorkspaceLayout::BentoStudio => {
            if view_is_settings {
                SIDEBAR_RAIL_W
            } else if hovered || pinned {
                SIDEBAR_BENTO_W
            } else {
                SIDEBAR_RAIL_W
            }
        }
    }
}

/// A sidebar section caption ("Overview", "Pages", ...), sentence case, no tracking.
fn sidebar_section_title(ui: &mut egui::Ui, title: &str) {
    let weak = ui.visuals().weak_text_color();
    let muted = Color32::from_rgba_unmultiplied(weak.r(), weak.g(), weak.b(), 210);
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 10,
            right: 8,
            top: 2,
            bottom: 3,
        })
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .font(crate::theme::spacing::font_semibold(12.0))
                        .color(muted),
                )
                .selectable(false),
            );
        });
}

/// Visual inputs shared by every sidebar row in one frame.
#[derive(Clone, Copy)]
struct SidebarRowStyle<'a> {
    spec: &'a crate::style::StyleSpec,
    tokens: &'a crate::style::ResolvedStyleTokens,
    /// Row corner radius (`inner_radius(panel_radius, pad)` inside a floating panel).
    radius: f32,
    /// Draw as a compact icon-rail row.
    rail: bool,
}

/// One sidebar row. Expanded: 14 px label. Rail: >= 28x28 monogram tile with a tooltip.
/// The active row uses the optical row highlight; keyboard focus draws a 2 px ring.
fn sidebar_nav_row(
    ui: &mut egui::Ui,
    title: &str,
    selected: bool,
    accent: Color32,
    row: SidebarRowStyle<'_>,
) -> egui::Response {
    let is_dark = ui.visuals().dark_mode;
    let h = if row.rail { 32.0 } else { 26.5 };
    let w = ui.available_width().max(28.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let resp = if row.rail {
        resp.on_hover_text(title)
    } else {
        resp
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, title));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            crate::style_painters::draw_optical_row_highlight(
                painter, rect, row.spec, row.tokens, 0.0,
            );
        } else if resp.hovered() {
            let hover_fill = if is_dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 15)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 11)
            };
            painter.rect_filled(rect, CornerRadius::same(row.radius as u8), hover_fill);
        }
        let color = if selected {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().text_color()
        };
        if row.rail {
            rail_icons::paint_rail_icon(
                painter,
                rail_icons::rail_icon_for(title),
                rect.center(),
                if selected { accent } else { color },
            );
        } else {
            let font = if selected {
                crate::theme::spacing::font_medium(14.0)
            } else {
                FontId::proportional(14.0)
            };
            let galley = painter.layout_no_wrap(title.to_string(), font, color);
            let pos = Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
            painter.with_clip_rect(rect).galley(pos, galley, color);
        }
        if resp.has_focus() {
            crate::style_painters::draw_focus_ring(
                painter,
                rect.shrink(2.0),
                row.radius,
                row.tokens,
            );
        }
    }
    resp
}

/// Reads a measured metric value, `None` when unavailable.
fn metric_value(m: &nexus_core::Metric<f64>) -> Option<f64> {
    match m.reading {
        nexus_core::MetricReading::Measured { value, .. } => Some(value),
        nexus_core::MetricReading::Unavailable(_) => None,
    }
}

/// Bento Studio load pill text, e.g. "CPU 33% · MEM 77%" ("--" when unavailable).
/// Monospace rendering supplies the slashed zero.
fn toolbar_load_text(cpu: Option<f64>, mem: Option<f64>) -> String {
    let pct = |v: Option<f64>| {
        v.filter(|v| v.is_finite())
            .map_or_else(|| "--".to_string(), |v| format!("{v:.0}%"))
    };
    crate::style_painters::format_slashed_zero_telemetry(&format!(
        "CPU {} · MEM {}",
        pct(cpu),
        pct(mem)
    ))
}

/// Bento Studio temperature pill text, e.g. "62°C". `None` (pill omitted) when unavailable.
fn toolbar_temp_text(temp_c: Option<f64>) -> Option<String> {
    temp_c
        .filter(|t| t.is_finite() && *t > 0.0)
        .map(|t| crate::style_painters::format_slashed_zero_telemetry(&format!("{t:.0}°C")))
}

/// A compact clickable monospace telemetry pill (>= 24 px tall, 2 px focus ring).
/// Text uses the contrast-solved `pill_fg` on `pill_bg`.
fn telemetry_pill(
    ui: &mut egui::Ui,
    text: &str,
    tokens: &crate::style::ResolvedStyleTokens,
    spec: &crate::style::StyleSpec,
) -> egui::Response {
    let radius = spec.geometry.pill_radius.clamp(0.0, 13.0);
    let resp = ui
        .add(
            egui::Button::new(
                RichText::new(text)
                    .font(FontId::monospace(12.0))
                    .color(tokens.pill_fg),
            )
            .fill(tokens.pill_bg)
            .corner_radius(CornerRadius::same(radius as u8))
            .min_size(Vec2::new(0.0, 26.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.has_focus() {
        crate::style_painters::draw_focus_ring(ui.painter(), resp.rect, radius, tokens);
    }
    resp
}

/// Three-bar sidebar toggle glyph with hover fill and a 2 px focus ring.
fn paint_sidebar_toggle_glyph(
    ui: &egui::Ui,
    rect: Rect,
    resp: &egui::Response,
    color: Color32,
    tokens: &crate::style::ResolvedStyleTokens,
) {
    let painter = ui.painter();
    if resp.hovered() {
        let c = ui.visuals().widgets.hovered.weak_bg_fill;
        painter.rect_filled(rect, CornerRadius::same(6), c);
    }
    let stroke = Stroke::new(1.6, color);
    let cx = rect.center().x;
    let cy = rect.center().y;
    for dy in [-5.0, 0.0, 5.0] {
        painter.line_segment(
            [Pos2::new(cx - 7.0, cy + dy), Pos2::new(cx + 7.0, cy + dy)],
            stroke,
        );
    }
    if resp.has_focus() {
        crate::style_painters::draw_focus_ring(painter, rect, 6.0, tokens);
    }
}

/// Style-specific top chrome painted over the luminance-floored toolbar fill:
/// XP Luna gradient band, Windows 7 / Vista Aero top sheen, Minimalist bottom hairline,
/// Retro terminal strip, Futuristic HUD accent rail. Other styles keep the plain fill.
fn paint_toolbar_chrome(
    painter: &egui::Painter,
    rect: Rect,
    spec: &crate::style::StyleSpec,
    tokens: &crate::style::ResolvedStyleTokens,
) {
    use crate::style::UiStyle;
    match spec.style {
        UiStyle::WindowsXp => {
            // Vertical Luna gradient in 12 bands; the header fg is WCAG-solved upstream
            // (`classic_header_fg`).
            const BANDS: usize = 12;
            let top = tokens.classic_header_bg_top;
            let bot = tokens.classic_header_bg_bottom;
            let h = rect.height() / BANDS as f32;
            for i in 0..BANDS {
                let t = i as f32 / (BANDS - 1) as f32;
                let c = Color32::from_rgb(
                    lerp_u8(top.r(), bot.r(), t),
                    lerp_u8(top.g(), bot.g(), t),
                    lerp_u8(top.b(), bot.b(), t),
                );
                let band = Rect::from_min_max(
                    Pos2::new(rect.left(), rect.top() + h * i as f32),
                    Pos2::new(rect.right(), rect.top() + h * (i + 1) as f32 + 0.5),
                );
                painter.rect_filled(band, CornerRadius::ZERO, c);
            }
        }
        UiStyle::Windows7 | UiStyle::WindowsVista => {
            let sheen = Rect::from_min_max(
                rect.min,
                Pos2::new(rect.right(), rect.top() + rect.height() * 0.45),
            );
            let s = tokens.specular;
            painter.rect_filled(
                sheen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(s.r(), s.g(), s.b(), 22),
            );
        }
        UiStyle::Minimalist => {
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(spec.geometry.hairline_width.max(0.5), tokens.border),
            );
        }
        UiStyle::Retro => {
            painter.hline(
                rect.x_range(),
                rect.bottom() - 1.0,
                Stroke::new(1.0, tokens.accent),
            );
        }
        UiStyle::Futuristic => {
            let a = tokens.accent;
            painter.hline(
                rect.x_range(),
                rect.bottom() - 1.0,
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 140),
                ),
            );
            let tick = Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 2.5),
                Vec2::new(rect.width() * 0.18, 2.5),
            );
            painter.rect_filled(tick, CornerRadius::ZERO, a);
        }
        _ => {}
    }
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8
}

#[derive(Clone, PartialEq)]
struct CachedThemeSignature {
    display_mode: DisplayMode,
    instrument_style: nexus_core::InstrumentStyle,
    glass_preset: CrystalGlassPreset,
    custom_preset: Option<ThemePresetMetadata>,
    nexusglass_enabled: bool,
    display_saturation_bits: u32,
    system_is_dark: bool,
    density: Density,
    text_size_percent: u16,
    glass_alpha: u8,
    nexusglass_surface_wash: u8,
    accent: Color32,
    /// Wallpaper opacity floor quantized to 8 bits (`round(clamp(floor) * 255)`).
    opacity_floor_q: u8,
    ui_style: crate::style::UiStyle,
    workspace_layout: crate::style::WorkspaceLayout,
    instrument_style_override: crate::style::InstrumentStyleOverride,
    os_reduced_motion: bool,
    os_reduced_transparency: bool,
    on_battery: bool,
}

/// Quantizes the wallpaper opacity floor to the 8-bit value used for painting and caching.
fn quantize_opacity_floor(floor: f64) -> u8 {
    if floor.is_finite() {
        (floor.clamp(0.0, 1.0) * 255.0).round() as u8
    } else {
        0
    }
}

/// Native material hint matching a style's `GlassPreference`.
fn glass_material_hint(pref: crate::style::GlassPreference) -> nexus_glass::GlassMaterialHint {
    use crate::style::GlassPreference;
    use nexus_glass::GlassMaterialHint;
    match pref {
        GlassPreference::Preferred => GlassMaterialHint::Default,
        GlassPreference::Subtle => GlassMaterialHint::Sidebar,
        GlassPreference::AeroGloss => GlassMaterialHint::HudWindow,
        GlassPreference::Opaque => GlassMaterialHint::Opaque,
    }
}

/// Native glass configuration for the active `UiStyle`.
fn glass_config_for(theme: &crate::theme::ThemeEngine) -> nexus_glass::GlassConfig {
    let spec = theme.ui_style.spec();
    nexus_glass::GlassConfig {
        corner_radius: Some(spec.geometry.window_radius),
        material_hint: glass_material_hint(spec.surface.glass_preference),
    }
}

/// Resolves contrast-safe style tokens from the theme state and the environment inputs.
/// Every input read here must also be part of `CachedThemeSignature`.
fn resolve_theme_tokens(
    theme: &crate::theme::ThemeEngine,
    floor_q: u8,
    reduced_motion: bool,
    on_battery: bool,
) -> (
    crate::style::ResolvedStyleTokens,
    &'static crate::style::StyleSpec,
) {
    let meta = theme.active_preset_metadata();
    let env = crate::style::EnvFlags {
        dark_mode: meta.is_dark || theme.display_mode.forces_dark_appearance(),
        reduced_motion,
        reduced_transparency: theme.os_reduced_transparency,
        wallpaper_opacity_floor: f32::from(floor_q) / 255.0,
        on_battery,
    };
    let tokens = crate::style::resolve_surface_tokens(
        theme.ui_style,
        &meta,
        theme.display_mode,
        theme.display_saturation,
        env,
    );
    (tokens, theme.ui_style.spec())
}

const HISTORY_GRACE_WINDOW: Duration = Duration::from_secs(120);
const HISTORY_EMERGENCY_CAP: usize = 512;

struct TrackedHistoryEntry {
    graph: CompressedHistoryGraph,
    last_seen: Instant,
}

fn prune_history_map(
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

struct GuiApp {
    window: Option<Arc<Window>>,
    window_visible: bool,
    hidden_since: Option<Instant>,
    hidden_trimmed: bool,
    /// True while the OS reports the main window fully covered (winit `Occluded`).
    window_occluded: bool,
    /// Start time of the last main-window frame; floors the redraw interval.
    last_frame_start: Instant,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    painter: Painter,
    target_format: wgpu::TextureFormat,
    main_surface_transparent: bool,
    glass_controller: nexus_glass::GlassWindowController,
    last_glass_applied: Option<(bool, bool, nexus_glass::GlassConfig)>,
    /// Contrast-safe tokens for the active style; recomputed on a theme-signature miss.
    style_tokens: crate::style::ResolvedStyleTokens,
    style_spec: &'static crate::style::StyleSpec,
    latest_backdrop_frame: Option<Arc<nexus_glass::BackdropFrame>>,
    backdrop_poll_only: bool,
    next_egui_repaint_at: Option<Instant>,
    tokio_rt: tokio::runtime::Runtime,
    event_proxy: EventLoopProxy<UserEvent>,
    /// Earliest time an unsaved preference change was recorded (debounced write).
    prefs_dirty_at: Option<Instant>,
    /// True once edits to the built-in Dashboard page are saved: the saved custom tiles
    /// render instead of the Studio concept (persisted in `UserPreferences`).
    dashboard_uses_custom_tiles: bool,

    tray: Option<TrayMenuState>,
    _ipc_guard: Option<SingleInstanceGuard>,
    prefs_path: PathBuf,
    preferred_interval_ms: u64,
    show_popout_overlay: bool,
    popout_settings_open: bool,
    elevation_notice_dismissed: bool,
    popout_hovered: bool,
    popout_window: Option<Arc<Window>>,
    popout_egui_ctx: egui::Context,
    popout_egui_state: Option<egui_winit::State>,
    popout_painter: Option<Painter>,
    window_size: (u32, u32),
    popout_pos_x: Option<i32>,
    popout_pos_y: Option<i32>,
    popout_last_skin_size: Option<(u32, u32)>,
    popout_pos_dirty_at: Option<Instant>,
    popout_frame_count: u64,
    popout_screenshot_mode: bool,
    last_tint_mode: DisplayMode,
    new_rule_pattern: String,
    new_rule_cpu_threshold: f64,

    app: TaskManagerApp,
    active_view: GuiView,
    perf_subtab: PerfSubTab,
    scroll_to_perf_subtab: bool,
    sysinfo_category: SysInfoCategory,
    selected_pid: Option<i32>,
    scroll_to_selected_pid: bool,
    settings_tab: SettingsTab,
    snapshot: Arc<SystemSnapshot>,
    ui_inbox: tokio::sync::watch::Receiver<Arc<SystemSnapshot>>,
    _cadence_lease: CadenceLease,
    cadence_coord: CadenceCoordinator,
    last_lease_state: (Duration, DomainMask),
    cached_theme_state: Option<(CachedThemeSignature, ThemePresetMetadata, Color32)>,

    // Multi-Series Performance Telemetry History
    perf_cpu_user_history: CompressedHistoryGraph,
    perf_cpu_sys_history: CompressedHistoryGraph,
    perf_mem_history: CompressedHistoryGraph,
    perf_gpu_history: CompressedHistoryGraph,
    perf_npu_history: CompressedHistoryGraph,
    perf_pkg_watts_history: CompressedHistoryGraph,
    perf_cpu_watts_history: CompressedHistoryGraph,
    perf_gpu_watts_history: CompressedHistoryGraph,
    perf_ane_watts_history: CompressedHistoryGraph,
    perf_dram_watts_history: CompressedHistoryGraph,
    perf_thermal_history: CompressedHistoryGraph,
    perf_disk_read_history: CompressedHistoryGraph,
    perf_disk_write_history: CompressedHistoryGraph,
    perf_net_down_history: CompressedHistoryGraph,
    perf_net_up_history: CompressedHistoryGraph,
    perf_core_sparklines: Vec<VecDeque<f64>>,
    // 60-sample mini sparkline buffers for the Performance master rail
    perf_cpu_sparkline: VecDeque<f32>,
    perf_mem_sparkline: VecDeque<f32>,
    perf_disk_sparkline: VecDeque<f32>,
    perf_net_sparkline: VecDeque<f32>,
    perf_gpu_sparkline: VecDeque<f32>,
    perf_npu_sparkline: VecDeque<f32>,
    perf_energy_sparkline: VecDeque<f32>,
    perf_thermal_sparkline: VecDeque<f32>,

    // Dashboard page edit mode (Edit Page spec, "Edit mode state machine") & tile histories
    page_editor: crate::pages::edit::PageEditor<EditIntent>,
    /// What the right drawer shows while editing: the page settings or one tile.
    page_drawer: Option<PageDrawer>,
    /// The row Add Row and Add Title insert below. `None` appends at the end.
    selected_row: Option<crate::pages::model::NodeId>,
    /// Set when a Quit intent completes after a Save or Discard prompt.
    pending_quit: bool,
    /// Every listed page and `index.json` (PR 7). Edits stage in `page_editor` and reach the
    /// library and `pages/<id>.json` only through Save. The legacy `page_engine` is frozen
    /// and still written to preferences for downgrade safety.
    page_library: crate::pages::library::PageLibrary,
    /// The page the Dashboard view (`Destination::Summary`) shows, and the one an open edit
    /// session belongs to.
    active_page: crate::pages::model::PageId,
    page_dialog: Option<PageDialog>,
    /// Error from the last page action (add, rename, move, hide, reset, delete).
    page_action_error: Option<String>,
    /// The open export or import file dialog, at most one.
    page_file_dialog: Option<PendingPageFileDialog>,
    face_registry: crate::pages::registry::FaceRegistry,
    /// Render view-model of the staged page while editing, else of `dashboard_page`. Rebuilt
    /// on page change and on discovery change
    /// (`page_view_sig`), never per frame (Edit Page spec, risk 8).
    page_view: Arc<crate::pages::view::ResolvedPage>,
    page_view_sig: Option<u64>,
    tile_histories: HashMap<CompactString, TrackedHistoryEntry>,
    sensor_histories: HashMap<CompactString, TrackedHistoryEntry>,
    last_history_prune_at: Instant,
    /// The health report of the snapshot with this `sampled_at_ns`, scored once per tick
    /// (toolbar chip, health gauge and host summary share it).
    health_cache: Option<(u64, Arc<nexus_core::SystemHealthReport>)>,
    /// Top-5 CPU process indices cached once per snapshot (`(sampled_at_ns, [idx; 5], count)`).
    top_cpu_cache: Option<(u64, [usize; 5], usize)>,
    picker_search: String,
    /// Discovered sensors, kinds and lowercased search keys for the tile drawer picker. Built
    /// once per discovery change or tile, never per frame.
    picker_cache: Option<Arc<PickerCache>>,
    /// Shown after a Save that wrote the page but not the index.
    page_save_warning: Option<String>,
    picker_pattern: String,
    picker_bind_target: crate::pages::model::BindingRole,
    color_wheel: ColorWheelState,
    saved_custom_presets: Vec<ThemePresetMetadata>,

    // Modals & Overlays
    command_palette_open: bool,
    /// Instrument Console: the user collapsed the sidebar to the icon rail (session-only).
    sidebar_user_collapsed: bool,
    /// Bento Studio: the rail is pinned open (session-only).
    sidebar_pinned: bool,
    /// Animated sidebar outer width and its spring velocity.
    sidebar_anim_w: f32,
    sidebar_anim_v: f32,
    /// Last frame's sidebar rect, for Bento hover-to-expand.
    sidebar_last_rect: Option<Rect>,
    command_palette_query: String,
    welcome_seen: bool,
    welcome_tour: WelcomeTourState,
    screensaver_active: bool,
    screensaver_last_pointer_activity: Instant,
    last_snapshot_received_at: Instant,
    shared_telemetry: Arc<parking_lot::Mutex<SharedScreensaverTelemetry>>,

    // Companion Remote Server & Opt-In Bridges
    remote_server: Option<RemoteServerHandle>,
    remote_allow_cgnat: bool,
    remote_advertise_bonjour: bool,
    sensor_ai: SensorAndAiSettings,

    // Flight Recorder & DB
    flight_recorder: VecDeque<Arc<SystemSnapshot>>,
    scrub_index: Option<usize>,
    snapshot_db: SnapshotDatabase,
    baseline_snapshot: Option<Arc<SystemSnapshot>>,
    last_diff_summary: String,
    trace_recorder: NexusTraceRecorder,
    trace_player: Option<NexusTracePlayer>,
    trace_path_input: String,
    trace_saved_files: Vec<PathBuf>,
    shutdown_done: bool,

    // Automation & Services
    gaming_mode: GamingModeService,
    rules_engine: RulesEngine,
    autobalance: AutoBalanceService,
    idle_throttle: IdleThrottleService,
    quiet_hours: QuietHoursService,
    perf_profiles: PerformanceProfileService,
    mem_reclaim: MemoryReclaimService,
    action_coord: ActionCoordinator,
    action_status: String,
    eco_qos_rx: Option<std::sync::mpsc::Receiver<String>>,
    file_lock_finder: FileLockFinderState,
    pending_dropped_paths: Vec<PathBuf>,
    confirm_skips: crate::confirm::ConfirmSkips,
    pending_confirm: Option<PendingConfirm>,
    priority_dialog: Option<PriorityDialog>,
    affinity_dialog: Option<AffinityDialog>,
    automation_auto_execute: bool,
    sleep_preventing: bool,
    alerts_cpu_thresh: f64,
    alerts_mem_thresh: f64,
    alerts_temp_thresh: f64,
    alerts_disk_thresh: f64,
    alerts_webhook_buf: String,
    preset_json_buf: String,
    auto_config_shared: Arc<Mutex<SharedAutomationConfig>>,
    auto_runtime_shared: Arc<Mutex<AutomationRuntimeState>>,

    // Async Platform & Wireless Caches
    platform_cache: PlatformDataCache,
    wifi_async_slot: Arc<Mutex<Option<WirelessScanReport>>>,
    lan_async_slot: Arc<Mutex<Option<LanRadarReport>>>,
    wallpaper_rgb_slot: Arc<Mutex<Option<Vec<u8>>>>,

    // Disk Space Subviews
    disk_subtab: DiskSubTab,
    disk_report: Arc<DiskScanReport>,
    disk_blobs: Vec<GpuDiskBlob>,
    disk_shader_mode: i32,
    disk_patterned: bool,
    disk_scan_rx: Option<std::sync::mpsc::Receiver<DiskScanUpdate>>,
    disk_scan_cancel: Arc<AtomicBool>,
    disk_scanning: bool,
    disk_scan_started: bool,
    disk_scan_progress: f32,
    disk_scan_completion: f32,
    disk_scan_completed_at: Option<Instant>,
    disk_water_level: f32,
    disk_omissions: DiskScanOmissions,
    disk_selected_category: Option<DiskCategory>,
    disk_hovered_category: Option<DiskCategory>,
    disk_scan_path_input: String,
    storage_inspector: Vec<StorageInspectorEntry>,
    proc_details: crate::process_details::DetailsCache,
    storage_inspector_slot: Arc<Mutex<Option<Vec<StorageInspectorEntry>>>>,
    storage_inspector_loading: bool,
    treemap_rects: Vec<TreemapRect>,
    treemap_last_size: Option<Vec2>,
    dup_groups_slot: Arc<Mutex<Vec<DuplicateGroup>>>,
    dup_scanning: bool,
    disk_store: DiskSnapshotStore,
    disk_snapshots: Vec<DiskSnapshotInfo>,
    disk_diff: Option<DiskSnapshotDiff>,
    edr_headroom: f32,
    bench_state: Arc<Mutex<BenchmarkUiState>>,
    bench_cancel: Arc<AtomicBool>,
    bench_history_filter: Option<BenchmarkCategory>,
    benchmark_subtab: BenchmarkSubTab,

    start_instant: Instant,
    last_frame_instant: Instant,
    frame_count: u64,
    screenshot_out: Option<PathBuf>,
    screenshot_saved: bool,
    /// Screenshot runs only: the page layout measured on the last frame (page margin, first
    /// card padding), printed when the screenshot is taken.
    layout_probe: String,
    auto_exit_ms: Option<u64>,
    skip_save_prefs: bool,
    update: crate::update_ui::UpdateController,
}

impl GuiApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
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
        let initial_snap = Arc::new(collector.collect());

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
        std::thread::spawn(move || {
            let store = MetricsHistoryStore::open_path(&default_telemetry_db_path())
                .or_else(|_| MetricsHistoryStore::open_in_memory())
                .ok();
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
                Path::new("/System/Applications")
            }
            #[cfg(not(target_os = "macos"))]
            {
                Path::new("/usr")
            }
        } else {
            Path::new("/Users/josh/Github/nexus-system-monitor-rs")
        };
        let fallback_dir = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    PathBuf::from("C:\\")
                } else {
                    PathBuf::from("/")
                }
            });
        let scan_target = if default_scan_dir.exists() {
            default_scan_dir.to_path_buf()
        } else {
            fallback_dir
        };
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

        let disk_store = DiskSnapshotStore::open_path(&default_disk_snapshots_db_path())
            .or_else(|_| DiskSnapshotStore::open_in_memory())
            .expect("disk snapshot store");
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
            platform_cache.volumes = collect_mounted_volumes();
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
        let skip_save_prefs = screenshot_out.is_some() || harness.is_test_mode();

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
        );
        let mut app_obj = Self {
            window: None,
            prefs_dirty_at: None,
            dashboard_uses_custom_tiles: saved_prefs.dashboard_uses_custom_tiles,
            window_visible: true,
            hidden_since: None,
            hidden_trimmed: false,
            window_occluded: false,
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
            settings_tab: SettingsTab::default(),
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
            sidebar_anim_w: if initial_view == GuiView::Dest(Destination::Settings)
                || saved_prefs.workspace_layout == crate::style::WorkspaceLayout::BentoStudio
            {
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
            trace_recorder: NexusTraceRecorder::new(),
            trace_player: None,
            trace_path_input: String::new(),
            trace_saved_files: list_trace_files(&default_traces_dir()),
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
            disk_subtab: DiskSubTab::Visualizer,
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
            bench_state: Arc::new(Mutex::new(BenchmarkUiState::load())),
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

    fn start_disk_scan(&mut self, root: PathBuf) {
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

    fn poll_disk_scan_updates(&mut self) {
        if let Some(insp) = self
            .storage_inspector_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            self.storage_inspector = insp;
            self.storage_inspector_loading = false;
        }

        let mut finished = false;
        if let Some(rx) = &self.disk_scan_rx {
            while let Ok(upd) = rx.try_recv() {
                self.disk_omissions = upd.omissions.clone();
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

                if let Some(report) = upd.report {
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

    fn sync_automation_config(&self) {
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
    fn save_preferences(&self) -> bool {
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
    fn mark_prefs_dirty(&mut self) {
        self.sync_automation_config();
        if self.prefs_dirty_at.is_none() {
            self.prefs_dirty_at = Some(Instant::now());
        }
    }

    /// Writes preferences when dirty and the debounce window passed, or always when `force`.
    fn flush_prefs_if_dirty(&mut self, force: bool) {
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
    fn init_tray_if_needed(&mut self) {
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
    fn init_tray_if_needed(&mut self) {}

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn update_tray_telemetry(&mut self) {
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
    fn update_tray_telemetry(&mut self) {}

    fn activate_main_window(&mut self) {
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

    fn evict_hidden_view_caches(&mut self) {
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

    fn toggle_popout_mode(&mut self) {
        self.show_popout_overlay = !self.show_popout_overlay;
        self.app.theme.popout_mode = if self.show_popout_overlay {
            PopoutMode::TopMost
        } else {
            PopoutMode::Off
        };
        self.sync_window_level();
        self.mark_prefs_dirty();
    }

    fn sync_window_level(&self) {
        if let Some(w) = &self.window {
            w.set_window_level(WindowLevel::Normal);
        }
        if let Some(pop_win) = &self.popout_window {
            let level = match self.app.theme.popout_mode {
                PopoutMode::TopMost => WindowLevel::AlwaysOnTop,
                PopoutMode::Desktop => WindowLevel::AlwaysOnBottom,
                _ => WindowLevel::Normal,
            };
            pop_win.set_window_level(level);
        }
    }

    fn flush_popout_pos_if_dirty(&mut self) {
        if let Some(dirty_at) = self.popout_pos_dirty_at
            && dirty_at.elapsed() >= Duration::from_millis(400)
        {
            self.popout_pos_dirty_at = None;
            self.mark_prefs_dirty();
        }
    }

    fn sync_popout_window(&mut self, event_loop: &ActiveEventLoop) {
        let want_popout = self.show_popout_overlay && self.app.theme.popout_mode != PopoutMode::Off;
        if want_popout {
            let resolved = self
                .app
                .theme
                .resolve_popout(self.popout_hovered, self.gaming_mode.active);
            let cols = (resolved.columns as usize).clamp(1, 2);
            let rows = resolved.quadrants.len().div_ceil(cols).max(1) as f32;
            let settings_h = if self.popout_settings_open { 92.0 } else { 0.0 };
            let w = resolved.width.max(324.0);
            let h = (64.0 + rows * 52.0 + settings_h)
                .max(resolved.height + settings_h)
                .max(180.0);
            let target_size = (w as u32, h as u32);
            let level = match self.app.theme.popout_mode {
                PopoutMode::TopMost => WindowLevel::AlwaysOnTop,
                PopoutMode::Desktop => WindowLevel::AlwaysOnBottom,
                _ => WindowLevel::Normal,
            };

            if let Some(pop_win) = &self.popout_window {
                if self.popout_last_skin_size != Some(target_size) {
                    let _ =
                        pop_win.request_inner_size(LogicalSize::new(f64::from(w), f64::from(h)));
                    self.popout_last_skin_size = Some(target_size);
                }
                pop_win.set_window_level(level);
                if let Some(main_win) = &self.window {
                    main_win.set_window_level(WindowLevel::Normal);
                }
                return;
            }

            let base_attrs = Window::default_attributes()
                .with_title(format!("Nexus Popout · {}", resolved.skin_name))
                .with_decorations(false)
                .with_resizable(false)
                .with_transparent(true)
                .with_inner_size(LogicalSize::new(f64::from(w), f64::from(h)))
                .with_window_level(level)
                .with_window_icon(load_winit_window_icon());
            let attrs = if let (Some(px), Some(py)) = (self.popout_pos_x, self.popout_pos_y) {
                base_attrs.with_position(winit::dpi::PhysicalPosition::new(px, py))
            } else {
                base_attrs.with_position(winit::dpi::LogicalPosition::new(960.0, 96.0))
            };

            let pop_win = Arc::new(
                event_loop
                    .create_window(attrs)
                    .expect("create popout window"),
            );
            self.popout_egui_ctx = egui::Context::default();
            configure_bundled_fonts(&self.popout_egui_ctx);

            let wgpu_cfg = if let Some(rs) = self.painter.render_state() {
                egui_wgpu::WgpuConfiguration {
                    wgpu_setup: egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting {
                        instance: rs.instance.clone(),
                        adapter: rs.adapter.clone(),
                        device: rs.device.clone(),
                        queue: rs.queue.clone(),
                    }),
                    ..Default::default()
                }
            } else {
                egui_wgpu::WgpuConfiguration::default()
            };

            let mut pop_painter = self.tokio_rt.block_on(Painter::new(
                self.popout_egui_ctx.clone(),
                wgpu_cfg.clone(),
                cfg!(target_os = "macos"),
                egui_wgpu::RendererOptions::default(),
            ));
            if self
                .tokio_rt
                .block_on(pop_painter.set_window(ViewportId::ROOT, Some(Arc::clone(&pop_win))))
                .is_err()
            {
                pop_painter = self.tokio_rt.block_on(Painter::new(
                    self.popout_egui_ctx.clone(),
                    wgpu_cfg,
                    false,
                    egui_wgpu::RendererOptions::default(),
                ));
                let _ = self
                    .tokio_rt
                    .block_on(pop_painter.set_window(ViewportId::ROOT, Some(Arc::clone(&pop_win))));
            }

            let pop_state = egui_winit::State::new(
                self.popout_egui_ctx.clone(),
                ViewportId::ROOT,
                event_loop,
                Some(pop_win.scale_factor() as f32),
                event_loop.system_theme(),
                pop_painter.max_texture_side(),
            );
            pop_win.request_redraw();
            self.popout_window = Some(pop_win);
            self.popout_egui_state = Some(pop_state);
            self.popout_painter = Some(pop_painter);
            self.popout_last_skin_size = Some(target_size);
            self.popout_frame_count = 0;
            if let Some(main_win) = &self.window {
                main_win.set_window_level(WindowLevel::Normal);
            }
        } else if self.popout_window.is_some() {
            self.popout_egui_state = None;
            self.popout_painter = None;
            self.popout_window = None;
            self.popout_last_skin_size = None;
            self.popout_hovered = false;
        }
    }

    // ----- Page edit mode (Edit Page spec, "Edit mode state machine") -----------------------

    /// Viewing to Editing: stages a copy of the saved Dashboard page.
    fn begin_page_edit(&mut self) {
        self.page_save_warning = None;
        self.page_editor
            .begin(self.page_library.page_or_dashboard(&self.active_page));
        self.page_drawer = None;
        self.selected_row = None;
        self.refresh_page_view(true);
    }

    /// The Edit toggle, Esc and the palette edit action.
    fn toggle_page_edit(&mut self) {
        if self.page_editor.is_editing() {
            self.leave_page_edit(EditIntent::CloseEditor);
        } else {
            self.active_view = GuiView::Dest(Destination::Summary);
            self.begin_page_edit();
        }
    }

    /// Every exit path calls this. A clean session closes and the intent runs now. A dirty
    /// session opens the ConfirmLeave prompt. Nothing here commits.
    fn leave_page_edit(&mut self, intent: EditIntent) {
        let was_editing = self.page_editor.is_editing();
        if let Some(intent) = self.page_editor.request_leave(intent) {
            if was_editing {
                self.after_page_edit_closed();
            }
            self.run_edit_intent(intent);
        } else if self.page_editor.is_confirming() {
            // The prompt draws on the Dashboard.
            self.active_view = GuiView::Dest(Destination::Summary);
        }
    }

    /// True when the app may quit now. With a dirty page edit it opens the prompt instead and
    /// the quit runs after Save or Discard.
    fn quit_allowed(&mut self) -> bool {
        if !self.page_editor.is_editing() {
            return true;
        }
        self.leave_page_edit(EditIntent::Quit);
        self.pending_quit
    }

    fn after_page_edit_closed(&mut self) {
        self.page_drawer = None;
        self.picker_cache = None;
        self.selected_row = None;
        self.refresh_page_view(true);
    }

    fn run_edit_intent(&mut self, intent: EditIntent) {
        match intent {
            EditIntent::CloseEditor => {}
            EditIntent::OpenView(v) => self.active_view = v,
            EditIntent::PaletteAction(code) => self.run_palette_action(code),
            EditIntent::Quit => self.pending_quit = true,
            EditIntent::OpenPage(id) => self.open_page(id),
            EditIntent::AddPage(t) => self.run_add_page(&t),
            EditIntent::ImportPage(page) => self.run_import_page(*page),
        }
    }

    /// The saved copy of the page the Dashboard view shows.
    fn active_saved_page(&self) -> &crate::pages::model::Page {
        self.page_library.page_or_dashboard(&self.active_page)
    }

    fn active_page_is_dashboard(&self) -> bool {
        self.active_page.as_str() == crate::pages::store::DASHBOARD_PAGE_ID
    }

    /// Shows page `id`. Callers make sure no edit session is open (they go through
    /// `request_open_page`, which uses ConfirmLeave). Resolves the page once here, never per
    /// frame.
    fn open_page(&mut self, id: crate::pages::model::PageId) {
        let id = if self.page_library.contains(&id) {
            id
        } else {
            self.page_library.start_page()
        };
        self.active_view = GuiView::Dest(Destination::Summary);
        if self.active_page != id {
            self.active_page = id;
            self.page_drawer = None;
            self.selected_row = None;
            self.picker_cache = None;
            self.refresh_page_view(true);
        }
    }

    /// Sidebar click on a page. While a page is in Editing this goes through ConfirmLeave.
    fn request_open_page(&mut self, id: crate::pages::model::PageId) {
        if self.active_view == GuiView::Dest(Destination::Summary) && self.active_page == id {
            return;
        }
        if self.page_editor.is_editing() {
            self.leave_page_edit(EditIntent::OpenPage(id));
        } else {
            self.open_page(id);
        }
    }

    /// Add Page (from the dialog). While a page is in Editing this goes through ConfirmLeave.
    fn request_add_page(&mut self, template: crate::pages::model::TemplateId) {
        if self.page_editor.is_editing() {
            self.leave_page_edit(EditIntent::AddPage(template));
        } else {
            self.run_add_page(&template);
        }
    }

    fn run_add_page(&mut self, template: &crate::pages::model::TemplateId) {
        match self.page_library.add_page(template, &self.face_registry) {
            Ok(id) => {
                self.page_action_error = None;
                self.open_page(id);
                self.begin_page_edit();
            }
            Err(e) => self.report_page_action_error(e),
        }
    }

    fn report_page_action_error(&mut self, e: crate::pages::library::PageOpError) {
        eprintln!("nexus: pages: {e}");
        self.page_action_error = Some(e.to_string());
    }

    /// True when `id` is the page with an open edit session. Rename, Hide, Reset and Delete
    /// are disabled for it (spec, "Edit mode state machine").
    fn page_is_being_edited(&self, id: &crate::pages::model::PageId) -> bool {
        self.page_editor.is_editing() && *id == self.active_page
    }

    /// After an action that may hide or delete the shown page: show the start page instead.
    fn ensure_active_page_visible(&mut self) {
        let visible = self
            .page_library
            .entries()
            .iter()
            .any(|e| e.id == self.active_page && !e.hidden);
        if !visible && !self.page_is_being_edited(&self.active_page.clone()) {
            let start = self.page_library.start_page();
            if self.active_view == GuiView::Dest(Destination::Summary) {
                self.open_page(start);
            } else {
                self.active_page = start;
                self.refresh_page_view(true);
            }
        }
    }

    fn apply_page_menu_action(&mut self, action: PageMenuAction) {
        match action {
            PageMenuAction::Dialog(d) => {
                self.page_action_error = None;
                self.page_dialog = Some(d);
            }
            PageMenuAction::Move(id, delta) => match self.page_library.move_page(&id, delta) {
                Ok(_) => self.page_action_error = None,
                Err(e) => self.report_page_action_error(e),
            },
            PageMenuAction::SetHidden(id, hidden) => {
                if hidden && self.page_is_being_edited(&id) {
                    return;
                }
                match self.page_library.set_hidden(&id, hidden) {
                    Ok(()) => {
                        self.page_action_error = None;
                        self.ensure_active_page_visible();
                    }
                    Err(e) => self.report_page_action_error(e),
                }
            }
            PageMenuAction::Export(id) => self.start_page_export(&id),
            PageMenuAction::Import => self.start_page_import(),
            PageMenuAction::UseStudioDashboard => {
                self.dashboard_uses_custom_tiles = false;
                self.mark_prefs_dirty();
            }
        }
    }

    // ----- Page export and import (Edit Page spec, "Export and import", PR 8) -------------

    /// Export Page: serializes the SAVED copy of `id` now (never the staged edit) and opens
    /// the native save dialog. The bytes are written when a path comes back.
    fn start_page_export(&mut self, id: &crate::pages::model::PageId) {
        if self.page_file_dialog.is_some() || self.page_library.save_blocked(id).is_some() {
            return;
        }
        let Some(page) = self.page_library.page(id) else {
            return;
        };
        match crate::pages::transfer::export_page_bytes(page) {
            Ok(bytes) => {
                let title = page.title.clone();
                let name = crate::pages::transfer::default_export_file_name(&title);
                let dialog = self.page_rfd_dialog("Export Page").set_file_name(name);
                self.spawn_page_file_dialog(
                    PageFileOp::Export { title, bytes },
                    dialog.save_file(),
                );
            }
            Err(e) => self.show_page_notice(
                "Export failed",
                format!("The page could not be exported: {e}"),
            ),
        }
    }

    /// Import Page: opens the native open dialog. The file is checked when a path comes back.
    fn start_page_import(&mut self) {
        if self.page_file_dialog.is_some() {
            return;
        }
        let dialog = self.page_rfd_dialog("Import Page");
        self.spawn_page_file_dialog(PageFileOp::Import, dialog.pick_file());
    }

    fn start_sysinfo_export(&mut self, content: String, filename: &str) {
        if self.page_file_dialog.is_some() {
            return;
        }
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Export System Information Report")
            .set_file_name(filename)
            .add_filter("Text files", &["txt"]);
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        self.spawn_page_file_dialog(PageFileOp::SysInfoExport { content }, dialog.save_file());
    }

    fn page_rfd_dialog(&self, title: &str) -> rfd::AsyncFileDialog {
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(title)
            .add_filter("Nexus page", &[crate::pages::transfer::PAGE_FILE_EXTENSION]);
        // Parent to the main window, so the macOS sheet never attaches to the popout.
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window.as_ref());
        }
        dialog
    }

    /// Awaits the dialog future (already created on this, the main, thread) on a helper
    /// thread and hands the chosen path back through a channel.
    fn spawn_page_file_dialog(
        &mut self,
        op: PageFileOp,
        fut: impl std::future::Future<Output = Option<rfd::FileHandle>> + Send + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = self.egui_ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("nexus-page-file-dialog".to_string())
            .spawn(move || {
                let path = block_on_dialog(fut).map(|h| h.path().to_path_buf());
                let _ = tx.send(path);
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.page_file_dialog = Some(PendingPageFileDialog { op, rx }),
            Err(e) => self.show_page_notice(
                "File dialog",
                format!("The file dialog could not open: {e}"),
            ),
        }
    }

    /// Once per frame: takes the result of a finished file dialog. Cancel does nothing.
    fn poll_page_file_dialog(&mut self) {
        let Some(pending) = &self.page_file_dialog else {
            return;
        };
        let result = match pending.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        let Some(pending) = self.page_file_dialog.take() else {
            return;
        };
        let Some(path) = result else {
            return;
        };
        match pending.op {
            PageFileOp::Export { title, bytes } => match Self::write_page_export(&bytes, path) {
                Ok(path) => self.show_page_notice(
                    "Page exported",
                    format!("\"{title}\" was saved to {}.", path.display()),
                ),
                Err(e) => self.show_page_notice("Export failed", e),
            },
            PageFileOp::Import => {
                self.request_import_file(&path);
            }
            PageFileOp::SysInfoExport { content } => {
                let final_path = if path.extension().is_none() {
                    path.with_extension("txt")
                } else {
                    path
                };
                match std::fs::write(&final_path, content.as_bytes()) {
                    Ok(()) => {
                        let name = final_path
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        self.platform_cache.sysinfo_export_status =
                            Some((format!("Exported {name}"), false, Instant::now()));
                    }
                    Err(e) => {
                        self.platform_cache.sysinfo_export_status =
                            Some((format!("Export failed: {e}"), true, Instant::now()));
                    }
                }
            }
        }
    }

    /// Writes export bytes (tmp file and rename). Adds `.nexuspage` to a path with no
    /// extension. Returns the written path. When the extension was added and that file
    /// already exists, nothing is written: the OS dialog confirmed only the name without it.
    fn write_page_export(bytes: &[u8], path: PathBuf) -> Result<PathBuf, String> {
        let chosen = path;
        let path = crate::pages::transfer::with_page_extension(chosen.clone());
        if path != chosen && path.exists() {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            return Err(format!(
                "A file named {name} already exists. Export again and pick that name to replace it."
            ));
        }
        match crate::pages::transfer::write_export(&path, bytes) {
            Ok(()) => {
                eprintln!("nexus: pages: exported a page to {}", path.display());
                Ok(path)
            }
            Err(e) => {
                eprintln!("nexus: pages: export to {}: {e}", path.display());
                Err(format!(
                    "The page could not be saved to {}: {e}",
                    path.display()
                ))
            }
        }
    }

    /// The one import path (file dialog and harness). The file is read and checked first; a
    /// bad file shows one message and changes nothing. A good page is added now, or, while a
    /// page is in Editing, after the ConfirmLeave prompt (Save or Discard; Keep editing drops
    /// the import). Returns true when the file passed the checks.
    fn request_import_file(&mut self, path: &Path) -> bool {
        match crate::pages::transfer::read_import_file(path, &self.face_registry) {
            Err(e) => {
                eprintln!("nexus: pages: import {} refused: {e}", path.display());
                self.show_page_notice("Import failed", e.to_string());
                false
            }
            Ok(page) => {
                if self.page_editor.is_confirming() {
                    // The open prompt keeps its own intent and would drop this one silently.
                    eprintln!(
                        "nexus: pages: import {} refused: a Save or Discard prompt is open",
                        path.display()
                    );
                    self.show_page_notice(
                        "Import not started",
                        "Finish the Save or Discard prompt, then import the page again."
                            .to_string(),
                    );
                    return false;
                }
                if self.page_editor.is_editing() {
                    self.leave_page_edit(EditIntent::ImportPage(Box::new(page)));
                } else {
                    self.run_import_page(page);
                }
                true
            }
        }
    }

    /// Adds a checked page through the page library (new ids, free title, file then index)
    /// and opens it.
    fn run_import_page(&mut self, page: crate::pages::model::Page) {
        match self.page_library.import_page(page, &self.face_registry) {
            Ok(id) => {
                self.page_action_error = None;
                eprintln!("nexus: pages: imported a page as `{}`", id.as_str());
                self.open_page(id);
            }
            Err(e) => {
                eprintln!("nexus: pages: import: {e}");
                self.show_page_notice("Import failed", e.to_string());
            }
        }
    }

    fn show_page_notice(&mut self, title: &str, text: String) {
        self.page_dialog = Some(PageDialog::Notice {
            title: title.to_string(),
            text: crate::pages::transfer::cap_notice(&text),
        });
    }

    /// Save: the only path that writes `pages/dashboard.json`. Harness runs keep the saved page
    /// in memory only. A failed write stays in Editing (dirty) with the error banner.
    fn save_page_edit(&mut self) {
        if let Some(msg) = self.page_library.save_blocked(&self.active_page) {
            self.page_editor.error = Some(msg.to_string());
            return;
        }
        // The library writes `pages/<id>.json` (memory only in harness runs, where it was
        // opened with writes off) and keeps the index whole.
        let library = &mut self.page_library;
        let registry = &self.face_registry;
        let mut warning: Option<String> = None;
        let outcome = self
            .page_editor
            .save(|page| library.save_page(page, registry).map(|w| warning = w));
        match outcome {
            crate::pages::edit::SaveOutcome::Saved { page, intent } => {
                if let Some(w) = &warning {
                    eprintln!("nexus: pages: {w}");
                }
                self.page_save_warning = warning;
                debug_assert_eq!(page.id, self.active_page);
                if self.active_page_is_dashboard() {
                    self.dashboard_uses_custom_tiles = true;
                    self.mark_prefs_dirty();
                }
                self.after_page_edit_closed();
                if let Some(intent) = intent {
                    self.run_edit_intent(intent);
                }
                self.prune_page_histories_at(Instant::now());
            }
            crate::pages::edit::SaveOutcome::Failed { error } => {
                eprintln!("nexus: pages: could not save the page: {error}");
            }
            crate::pages::edit::SaveOutcome::NotEditing => {}
        }
    }

    /// Discard: drops the staged page with no prompt (Discard is the explicit choice).
    fn discard_page_edit(&mut self) {
        let intent = self.page_editor.discard();
        self.after_page_edit_closed();
        if let Some(intent) = intent {
            self.run_edit_intent(intent);
        }
    }

    /// One discrete staged mutation (one undo entry). Re-resolves the view when it changed.
    fn page_edit_mutate<R>(
        &mut self,
        f: impl FnOnce(&mut crate::pages::model::Page) -> R,
    ) -> Option<R> {
        let session = self.page_editor.session_mut()?;
        let (changed, r) = session.mutate(f);
        if changed {
            self.refresh_page_view(true);
        }
        Some(r)
    }

    /// A staged mutation that coalesces with the open gesture `key` (one drag or one text
    /// field focus is one undo entry).
    fn page_edit_mutate_coalesced(
        &mut self,
        key: egui::Id,
        f: impl FnOnce(&mut crate::pages::model::Page),
    ) {
        let Some(session) = self.page_editor.session_mut() else {
            return;
        };
        if session.mutate_coalesced(key.value(), f) {
            self.refresh_page_view(true);
        }
    }

    fn page_edit_undo(&mut self) {
        if self
            .page_editor
            .session_mut()
            .is_some_and(crate::pages::edit::PageEditSession::undo)
        {
            self.refresh_page_view(true);
        }
    }

    fn page_edit_redo(&mut self) {
        if self
            .page_editor
            .session_mut()
            .is_some_and(crate::pages::edit::PageEditSession::redo)
        {
            self.refresh_page_view(true);
        }
    }

    /// Re-resolves the Dashboard page when `force` is set or the set of matchable sensors
    /// changed. Called where the page or the snapshot changes, never from a draw path.
    fn refresh_page_view(&mut self, force: bool) {
        use crate::pages::view::{
            Discovery, ResolvedRow, core_groups, discovery_signature, legacy_member_label,
            resolve_page,
        };
        let sig = discovery_signature(&self.snapshot);
        if !force && self.page_view_sig == Some(sig) {
            return;
        }
        let snap = Arc::clone(&self.snapshot);
        let sensors = SensorRegistry::discover(&snap);
        let groups = core_groups(&snap);
        let label = |sp: &SensorPath| legacy_member_label(sp, &snap);
        let disc = Discovery {
            sensors: &sensors,
            groups: &groups,
            label: &label,
        };
        // While editing, the staged page draws (by reference, no clone).
        let page = self.page_editor.session().map_or(
            self.page_library.page_or_dashboard(&self.active_page),
            |s| s.current(),
        );
        let mut view = resolve_page(page, &disc);
        for row in &mut view.rows {
            let ResolvedRow::Tiles(cols) = row else {
                continue;
            };
            for tile in cols.iter_mut().flat_map(|c| &mut c.sections).flatten() {
                tile.subtitle = match (&tile.subtitle_path, &tile.legacy) {
                    (Some(sp), _) => human_sensor_subtitle(sp, &snap),
                    (None, Some(lt)) => lt.face.label().to_string(),
                    (None, None) => tile.face_id.clone(),
                };
            }
        }
        self.page_view = Arc::new(view);
        self.page_view_sig = Some(sig);
    }

    fn prune_page_histories_at(&mut self, now: Instant) {
        use crate::pages::model::{RowKind, SensorSelector};
        use crate::pages::patterns::Pattern;
        use crate::pages::view::{core_groups, legacy_face};
        use std::collections::HashSet;

        let mut keep_sensors: HashSet<CompactString> = HashSet::new();
        let mut keep_tiles: HashSet<CompactString> = HashSet::new();

        for tile in self.page_view.tiles() {
            for sp in &tile.all_members {
                keep_sensors.insert(CompactString::from(sp.as_path_string()));
            }
            if let Some(lt) = &tile.legacy
                && lt.face == FaceKind::CompressedHistoryGraph
            {
                keep_tiles.insert(lt.id.clone());
            }
        }

        let sensors = SensorRegistry::discover(&self.snapshot);
        let groups = core_groups(&self.snapshot);
        for page in self.page_library.pages() {
            for row in &page.rows {
                if !matches!(row.kind, RowKind::Tiles) {
                    continue;
                }
                for col in &row.columns {
                    for sec in &col.sections {
                        for tile in &sec.tiles {
                            if legacy_face(tile) == Some(FaceKind::CompressedHistoryGraph) {
                                keep_tiles.insert(CompactString::from(tile.id.as_str()));
                            }
                            for binding in &tile.bindings {
                                match &binding.selector {
                                    SensorSelector::Exact { path } => {
                                        if !path.starts_with("collection/") {
                                            keep_sensors.insert(CompactString::from(path.as_str()));
                                        }
                                    }
                                    SensorSelector::Pattern { expr } => {
                                        if let Ok(pat) = Pattern::parse(expr) {
                                            for s in sensors.iter().filter(|s| !s.path.is_group()) {
                                                if pat.matches_path(&s.path, &groups) {
                                                    keep_sensors.insert(CompactString::from(
                                                        s.path.as_path_string(),
                                                    ));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        prune_history_map(&mut self.sensor_histories, &keep_sensors, now);
        prune_history_map(&mut self.tile_histories, &keep_tiles, now);
        self.last_history_prune_at = now;
    }

    /// A command palette action. The edit toggle and the actions that leave the page go
    /// through the page editor's ConfirmLeave when a page edit is open.
    fn palette_action(&mut self, code: u8) {
        match code {
            2 => self.toggle_page_edit(),
            1 | 4 | 6 if self.page_editor.is_editing() => {
                self.leave_page_edit(EditIntent::PaletteAction(code));
            }
            _ => self.run_palette_action(code),
        }
    }

    fn run_palette_action(&mut self, code: u8) {
        match code {
            0 => self.toggle_gaming_mode(),
            1 => self.toggle_popout_mode(),
            2 => self.toggle_page_edit(),
            3 => {
                self.sleep_preventing = !self.sleep_preventing;
                self.mark_prefs_dirty();
            }
            4 => self.screensaver_active = true,
            5 => self.optimize_memory_dry_run(),
            6 => {
                self.active_view = GuiView::Dest(Destination::Benchmarks);
            }
            7 => self.file_lock_finder.open_dialog(),
            8 => self.welcome_tour.replay(),
            _ => {
                self.active_view = GuiView::Dest(Destination::Benchmarks);
            }
        }
    }

    fn poll_eco_qos_result(&mut self) {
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

    fn start_file_lock_scan(&mut self, paths: Vec<PathBuf>) {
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

    fn spawn_file_lock_picker(&mut self, folder: bool) {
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

    fn spawn_file_lock_terminate(&mut self, pid: u32, key: ProcessKey) {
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

    fn optimize_memory_dry_run(&mut self) {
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

    fn desired_cadence(&self) -> (Duration, DomainMask) {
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

    fn sync_cadence_lease(&mut self) {
        let next = self.desired_cadence();
        if next != self.last_lease_state {
            self._cadence_lease.update(next.0, next.1);
            self.last_lease_state = next;
        }
    }

    fn toggle_gaming_mode(&mut self) {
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

    fn record_all_histories_from_snapshot(&mut self, snap: &SystemSnapshot, seed_two_points: bool) {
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
    fn health_report(&mut self) -> Arc<nexus_core::SystemHealthReport> {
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

    fn update_live_process_and_health_caches(&mut self, snap: &SystemSnapshot) {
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

    fn ingest_latest_snapshot(&mut self) {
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
            self.platform_cache.wifi_report = Some(rep);
            self.platform_cache.wifi_scanning = false;
        }
        if let Some(lan) = self
            .lan_async_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            self.platform_cache.lan_report = Some(lan);
            self.platform_cache.lan_scanning = false;
        }

        if self.ui_inbox.has_changed().unwrap_or(false) {
            let newest = Arc::clone(&*self.ui_inbox.borrow_and_update());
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
    fn glass_active(&self) -> bool {
        self.app.theme.effective_nexusglass_enabled()
            && self.app.theme.ui_style.spec().surface.glass_preference
                != crate::style::GlassPreference::Opaque
    }

    /// Single shared predicate: the main window is shown, not occluded and not minimized.
    /// Gates redraw requests, collection cadence and frame pacing.
    fn should_render(&self) -> bool {
        self.window_visible
            && !self.window_occluded
            && !self
                .window
                .as_ref()
                .is_some_and(|w| w.is_minimized().unwrap_or(false))
    }

    fn active_accent_color32(&self) -> Color32 {
        if self.app.theme.display_mode == DisplayMode::Color {
            // WCAG >= 4.5:1 accent text; tokens already apply display saturation.
            self.style_tokens.text_accent
        } else {
            let srgb = self.app.theme.primary_vfd_srgb();
            srgb_to_color32([srgb[0], srgb[1], srgb[2]])
        }
    }

    fn open_settings_view(&mut self) {
        self.command_palette_open = false;
        self.screensaver_active = false;
        self.active_view = GuiView::Dest(Destination::Settings);
        self.platform_cache
            .ensure_loaded_sync_for_view(self.active_view);
    }

    fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let dt_s = now
            .duration_since(self.last_frame_instant)
            .as_secs_f64()
            .clamp(0.001, 0.25);
        self.last_frame_instant = now;

        self.platform_cache.poll_async_workers();
        self.poll_eco_qos_result();
        if !self.pending_dropped_paths.is_empty() {
            let dropped = std::mem::take(&mut self.pending_dropped_paths);
            self.start_file_lock_scan(dropped);
        }
        if let Some(picked) = self.file_lock_finder.poll_channels() {
            self.start_file_lock_scan(vec![picked]);
        }
        if self.platform_cache.app_live_usage.is_empty()
            && !self.platform_cache.installed_apps.is_empty()
        {
            self.platform_cache.update_app_live_usage(&self.snapshot);
        }
        self.app.theme.luminance_analyzer.step(dt_s);
        self.app.step_meters(&self.snapshot, dt_s);
        let mut accent = self.active_accent_color32();
        let mut prefs_dirty = false;

        let view_at_frame_start = self.active_view;
        let esc_was_free =
            !self.command_palette_open && !self.welcome_tour.open && !self.screensaver_active;

        // Global Keyboard Shortcuts: Cmd/Ctrl+K Command Palette, Cmd/Ctrl+, Settings, F12 Screensaver & Escape
        let mut open_settings_shortcut = false;
        ui.ctx().input(|inp| {
            if (inp.modifiers.command || inp.modifiers.ctrl) && inp.key_pressed(Key::K) {
                self.command_palette_open = !self.command_palette_open;
                self.command_palette_query.clear();
            }
            if (inp.modifiers.command || inp.modifiers.ctrl) && inp.key_pressed(Key::Comma) {
                open_settings_shortcut = true;
            }
            if inp.key_pressed(Key::F12) {
                self.screensaver_active = !self.screensaver_active;
                if self.screensaver_active {
                    self.screensaver_last_pointer_activity = Instant::now();
                }
            }
            if inp.key_pressed(Key::Escape) {
                if self.command_palette_open {
                    self.command_palette_open = false;
                } else if self.welcome_tour.open {
                    self.welcome_tour.dismiss();
                    self.welcome_seen = true;
                    prefs_dirty = true;
                } else if self.screensaver_active {
                    self.screensaver_active = false;
                }
            }
        });
        if open_settings_shortcut {
            self.open_settings_view();
        }

        // Fullscreen F12 VFD Vector Tunnel Screensaver with 5s honesty & 8s auto-fade HUD
        if self.screensaver_active {
            self.draw_screensaver_overlay(ui, accent);
            return;
        }

        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let win_resize_dir = {
            let vp_rect = ui.ctx().viewport_rect();
            let caption_rect = ui
                .ctx()
                .data(|d| d.get_temp::<Rect>(egui::Id::unique("nexus_win_caption_rect")));
            let (hover_pos, primary_pressed) = ui
                .ctx()
                .input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
            let is_maximized = self.window.as_ref().is_some_and(|w| w.is_maximized());
            let dir = if !is_maximized {
                hover_pos.and_then(|pos| {
                    let border = if caption_rect.is_some_and(|r| r.contains(pos)) {
                        3.0
                    } else {
                        6.0
                    };
                    crate::frameless_chrome::border_resize_direction(pos, vp_rect, border)
                })
            } else {
                None
            };
            if primary_pressed
                && !ui.ctx().egui_is_using_pointer()
                && !ui.ctx().any_popup_open()
                && let (Some(d), Some(win)) = (dir, &self.window)
            {
                let _ = win.drag_resize_window(d);
            }
            dir
        };

        let active_meta = self.app.theme.active_preset_metadata();
        let active_dark =
            active_meta.is_dark || self.app.theme.display_mode.forces_dark_appearance();
        // Refresh live OS Reduced Transparency on the UI thread via native AppKit probe.
        self.app.theme.os_reduced_transparency = crate::theme::os_prefers_reduced_transparency();
        // OS reduced transparency: `glass_active()` goes through
        // `effective_nexusglass_enabled()`, so the saved preference stays untouched.
        let glass_on = self.glass_active();
        let glass_cfg = glass_config_for(&self.app.theme);
        if self.last_glass_applied != Some((glass_on, active_dark, glass_cfg))
            && let Some(window) = &self.window
        {
            #[cfg(target_os = "macos")]
            window.set_transparent(glass_on);
            if let Ok(handle) = window.window_handle() {
                self.app.theme.glass_backend = self.glass_controller.apply_config(
                    handle,
                    glass_on,
                    active_dark,
                    10.0,
                    &glass_cfg,
                );
            }
            self.last_glass_applied = Some((glass_on, active_dark, glass_cfg));
        }
        if let Some(window) = &self.window
            && let Ok(handle) = window.window_handle()
        {
            if glass_on {
                let prev_rev = self.latest_backdrop_frame.as_ref().map(|f| f.revision);
                self.latest_backdrop_frame = self.glass_controller.poll_backdrop_frame(
                    handle,
                    true,
                    self.app.theme.nexusglass_freeze_behind,
                    window.has_focus(),
                );
                self.app.theme.glass_backend = self.glass_controller.kind();
                let new_rev = self.latest_backdrop_frame.as_ref().map(|f| f.revision);
                if new_rev.is_some() && new_rev != prev_rev {
                    ui.ctx().request_repaint();
                }
            } else if self.latest_backdrop_frame.is_some() {
                let _ = self
                    .glass_controller
                    .poll_backdrop_frame(handle, false, false, false);
                self.latest_backdrop_frame = None;
                self.app.theme.glass_backend = self.glass_controller.kind();
            }
        }

        // Apply DisplayMode window background, Crystal-Glass adaptive surfaces & specular borders
        // Cached by theme signature so idle/live frames skip rebuilding egui::Visuals and styles.
        let glass_alpha = if glass_on {
            let (win_wash, _) =
                crate::theme::glass_washes(active_dark, self.app.theme.nexusglass_surface_wash);
            (win_wash * 255.0).round().clamp(0.0, 255.0) as u8
        } else {
            255
        };
        let opacity_floor_q =
            quantize_opacity_floor(self.app.theme.luminance_analyzer.current_opacity_floor);
        let os_reduced_motion = crate::theme::os_prefers_reduced_motion();
        let on_battery = crate::theme::os_on_battery_power();
        let mut theme_sig = CachedThemeSignature {
            display_mode: self.app.theme.display_mode,
            instrument_style: self.app.theme.effective_instrument_style(),
            glass_preset: self.app.theme.glass_preset,
            custom_preset: self.app.theme.custom_preset.clone(),
            nexusglass_enabled: glass_on,
            display_saturation_bits: self.app.theme.display_saturation.to_bits(),
            system_is_dark: self.app.theme.system_is_dark,
            density: self.app.theme.density,
            text_size_percent: self.app.theme.text_size_percent,
            glass_alpha,
            nexusglass_surface_wash: self.app.theme.nexusglass_surface_wash,
            accent,
            opacity_floor_q,
            ui_style: self.app.theme.ui_style,
            workspace_layout: self.app.theme.workspace_layout,
            instrument_style_override: self.app.theme.instrument_style_override,
            os_reduced_motion,
            os_reduced_transparency: self.app.theme.os_reduced_transparency,
            on_battery,
        };
        let (meta, win_bg) = if let Some((cached_sig, cached_meta, cached_win_bg)) =
            &self.cached_theme_state
            && *cached_sig == theme_sig
        {
            (cached_meta.clone(), *cached_win_bg)
        } else {
            // Tokens first: the accent (a signature field) derives from them.
            let (tokens, spec) = resolve_theme_tokens(
                &self.app.theme,
                opacity_floor_q,
                os_reduced_motion,
                on_battery,
            );
            crate::liquid::set_focus_ring_color(&self.egui_ctx, tokens.focus_ring);
            crate::liquid::set_focus_ring_color(&self.popout_egui_ctx, tokens.focus_ring);
            crate::desktop_views::publish_ui_style(&self.egui_ctx, spec.style, tokens);
            crate::desktop_views::publish_ui_style(&self.popout_egui_ctx, spec.style, tokens);
            self.style_tokens = tokens;
            self.style_spec = spec;
            accent = self.active_accent_color32();
            theme_sig.accent = accent;
            let meta = self.app.theme.active_preset_metadata();
            let is_dark = meta.is_dark || self.app.theme.display_mode.forces_dark_appearance();
            let mut visuals = if is_dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let (win_wash, card_wash) =
                crate::theme::glass_washes(is_dark, self.app.theme.nexusglass_surface_wash);
            let (win_alpha, card_alpha) = if glass_on {
                let raw_win = (win_wash * 255.0).round().clamp(0.0, 255.0) as u8;
                let card_alpha = if self.app.theme.ui_style == crate::style::UiStyle::ModernGlass {
                    255
                } else {
                    let raw_card = (card_wash * 255.0).round().clamp(0.0, 255.0) as u8;
                    // Keep vibrancy on the sidebar/backdrop while keeping content cards calm and readable.
                    let min_card = if is_dark { 222 } else { 236 };
                    raw_card.max(min_card)
                };
                // Luminance floor: never let the window surface drop below the wallpaper floor.
                (raw_win.max(opacity_floor_q), card_alpha)
            } else {
                (255, 255)
            };
            let win_bg = if let Some(bg) = self.app.theme.display_mode.window_background_srgb() {
                let c = srgb_rgba_to_color32(bg);
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), win_alpha)
            } else if self.app.theme.ui_style != crate::style::UiStyle::ModernGlass {
                // Non-default styles: drive the window surface from the resolved style
                // tokens (contrast-conditioned fill). Alpha keeps the luminance floor clamp.
                let t = tokens.window_fill;
                Color32::from_rgba_unmultiplied(t.r(), t.g(), t.b(), win_alpha)
            } else {
                let bg = self.app.theme.apply_display_saturation(meta.window_bg_srgb);
                Color32::from_rgba_unmultiplied(
                    (bg[0] * 255.0) as u8,
                    (bg[1] * 255.0) as u8,
                    (bg[2] * 255.0) as u8,
                    win_alpha,
                )
            };
            let surf_rgb = self
                .app
                .theme
                .apply_display_saturation(meta.surface_bg_srgb);
            let surf_col = Color32::from_rgba_unmultiplied(
                (surf_rgb[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                (surf_rgb[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                (surf_rgb[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                card_alpha,
            );
            let control_fill = stepped_control_fill(surf_col, is_dark);
            let faint_alpha = if glass_on { card_alpha.max(28) } else { 215 };
            let faint_col = Color32::from_rgba_unmultiplied(
                surf_col.r(),
                surf_col.g(),
                surf_col.b(),
                faint_alpha,
            );
            let hover_col = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 42);
            let active_col =
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 72);
            visuals.panel_fill = win_bg;
            visuals.window_fill = if glass_on {
                Color32::from_rgba_unmultiplied(
                    win_bg.r(),
                    win_bg.g(),
                    win_bg.b(),
                    win_bg.a().max(225),
                )
            } else {
                win_bg
            };
            visuals.extreme_bg_color = surf_col;
            visuals.faint_bg_color = faint_col;
            visuals.code_bg_color = surf_col;
            visuals.widgets.noninteractive.bg_fill = surf_col;
            visuals.widgets.inactive.bg_fill = control_fill;
            visuals.widgets.inactive.weak_bg_fill = control_fill;
            visuals.slider_trailing_fill = true;
            visuals.widgets.hovered.bg_fill = hover_col;
            visuals.widgets.active.bg_fill = active_col;
            visuals.widgets.open.bg_fill = control_fill;
            visuals.selection.bg_fill =
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64);
            visuals.selection.stroke = Stroke::new(1.0, accent);
            // Already saturation-adjusted and contrast-solved by the token resolver.
            visuals.hyperlink_color = self.style_tokens.text_accent;
            if meta.is_specular_enabled {
                let spec_alpha = (meta.specular_intensity.clamp(0.1, 1.0) * 24.0) as u8;
                let border_col = if is_dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, spec_alpha)
                } else {
                    Color32::from_rgba_unmultiplied(15, 23, 42, spec_alpha)
                };
                visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border_col);
            }
            let (mut primary_fg, strong_fg, mut weak_fg) = if is_dark {
                (
                    Color32::from_rgb(241, 245, 249),
                    Color32::from_rgb(255, 255, 255),
                    Color32::from_rgb(194, 206, 222),
                )
            } else {
                (
                    Color32::from_rgb(15, 23, 42),
                    Color32::from_rgb(9, 14, 26),
                    Color32::from_rgb(51, 65, 85),
                )
            };
            if self.app.theme.ui_style != crate::style::UiStyle::ModernGlass {
                // Foregrounds straight from the resolved (WCAG-solved) style tokens.
                primary_fg = tokens.text_primary;
                weak_fg = tokens.text_secondary;
            }
            visuals.override_text_color = None;
            visuals.weak_text_color = Some(weak_fg);
            visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, primary_fg);
            visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, primary_fg);
            visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, strong_fg);
            visuals.widgets.active.fg_stroke = Stroke::new(2.0, strong_fg);
            visuals.widgets.open.fg_stroke = Stroke::new(1.0, primary_fg);
            visuals.widgets.inactive.bg_stroke = Stroke::new(
                1.0,
                if is_dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 34)
                } else {
                    Color32::from_rgba_unmultiplied(15, 23, 42, 32)
                },
            );
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
            visuals.widgets.active.bg_stroke = Stroke::new(1.5, accent);
            let kde_scheme = self.app.theme.kde_scheme();
            crate::desktop_views::apply_kde_scheme_to_visuals(&mut visuals, kde_scheme.as_ref());
            crate::desktop_views::publish_kde_scheme(ui.ctx(), kde_scheme);
            ui.ctx().set_theme(if is_dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let density = self.app.theme.density;
            // `os_reduced_motion` is a signature field, so this runs only when it changes
            // (or another theme input does), and covers both the dark and light styles.
            let animation_time = if os_reduced_motion {
                0.0
            } else {
                egui::Style::default().animation_time
            };
            ui.ctx().all_styles_mut(|style| {
                crate::theme::spacing::apply_to_style(style, density);
                style.animation_time = animation_time;
                style.spacing.scroll.dormant_handle_opacity = 0.45;
                style.spacing.scroll.dormant_background_opacity = 0.15;
                style.visuals = visuals.clone();
            });
            ui.set_style(ui.ctx().global_style());
            ui.ctx().set_zoom_factor(
                (f32::from(self.app.theme.text_size_percent) / 100.0)
                    * meta.font_size_multiplier.clamp(0.75, 2.0),
            );
            self.cached_theme_state = Some((theme_sig, meta.clone(), win_bg));
            (meta, win_bg)
        };

        let health_summary = self.health_report();

        if glass_on {
            let vp_rect = ui.ctx().viewport_rect();
            let scale = ui.ctx().pixels_per_point();
            let surf_rgb = self
                .app
                .theme
                .apply_display_saturation(meta.surface_bg_srgb);
            let mut uniforms = GpuNexusGlassUniforms::from_params(
                [vp_rect.width(), vp_rect.height()],
                scale,
                10.0,
                active_dark,
                self.latest_backdrop_frame.is_some(),
                self.app.theme.nexusglass_params(),
                surf_rgb,
            );
            if let Some(frame) = &self.latest_backdrop_frame {
                uniforms.uv_rect = frame.uv_rect;
            }
            ui.ctx()
                .layer_painter(egui::LayerId::background())
                .add(Callback::new_paint_callback(
                    vp_rect,
                    NexusGlassPaintCallback {
                        format: self.target_format,
                        uniforms,
                        backdrop: self.latest_backdrop_frame.clone(),
                    },
                ));
        }

        // Unified frameless top toolbar: sidebar toggle, view title, (Bento) telemetry pills,
        // health dot, command palette pill, quick actions, quick style & theme popover.
        // Always the luminance-floored window surface, never transparent over the wallpaper.
        let top_bar_fill = win_bg;
        let layout = self.app.theme.workspace_layout;
        let is_bento = layout == crate::style::WorkspaceLayout::BentoStudio;
        let style_spec = self.style_spec;
        let style_tokens = self.style_tokens;
        let top_bar_margin = if cfg!(any(target_os = "windows", target_os = "linux")) {
            egui::Margin {
                left: SPACE_MD as i8,
                right: 4,
                top: 4,
                bottom: 4,
            }
        } else {
            egui::Margin::symmetric(SPACE_MD as i8, 4)
        };
        let active_title: String = if self.active_view == GuiView::Dest(Destination::Summary) {
            self.page_library
                .entries()
                .into_iter()
                .find(|e| e.id == self.active_page)
                .map_or_else(|| "Dashboard".to_string(), |e| e.title)
        } else if self.active_view == GuiView::Dest(Destination::Settings) {
            "Settings".to_string()
        } else {
            self.active_view.title().to_string()
        };
        let cpu_now = metric_value(&self.snapshot.system.cpu_percent);
        let mem_now = metric_value(&self.snapshot.system.mem_used_percent);
        let temp_now = metric_value(&self.snapshot.hardware_telemetry.thermals.max_die_celsius);
        let reduced_motion = os_reduced_motion;
        let mut appearance_outcome = crate::desktop_views::QuickAppearanceOutcome::default();
        let mut toolbar_page_action: Option<PageMenuAction> = None;
        egui::Panel::top("nexus_top_toolbar")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(top_bar_fill)
                    .inner_margin(top_bar_margin),
            )
            .exact_size(toolbar_height(layout))
            .resizable(false)
            .show(ui, |ui| {
                paint_toolbar_chrome(
                    ui.painter(),
                    ui.max_rect().expand2(Vec2::new(SPACE_MD, 4.0)),
                    style_spec,
                    &style_tokens,
                );
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                let top_drag_resp = ui.interact(
                    ui.max_rect().expand2(Vec2::new(SPACE_MD, 4.0)),
                    ui.scope_id().with("nexus_top_toolbar_drag"),
                    egui::Sense::click_and_drag(),
                );
                // macOS: the transparent titlebar overlays the toolbar, so the
                // background is a drag handle and the traffic lights need room.
                #[cfg(target_os = "macos")]
                let top_drag_resp = ui.interact(
                    ui.max_rect().expand2(Vec2::new(SPACE_MD, SPACE_SM)),
                    ui.scope_id().with("nexus_top_toolbar_drag"),
                    egui::Sense::click_and_drag(),
                );
                ui.horizontal_centered(|ui| {
                    #[cfg(target_os = "macos")]
                    ui.add_space(MACOS_TRAFFIC_LIGHT_INSET);
                    let header_fg = if style_spec.surface.luna_header_gradient {
                        style_tokens.classic_header_fg
                    } else {
                        style_tokens.text_primary
                    };
                    // Sidebar collapse (Instrument Console) / pin (Bento Studio) toggle.
                    let (toggle_rect, toggle_resp) =
                        ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                    let toggle_tip = if is_bento {
                        if self.sidebar_pinned {
                            "Unpin sidebar"
                        } else {
                            "Pin sidebar open"
                        }
                    } else if self.sidebar_user_collapsed {
                        "Expand sidebar"
                    } else {
                        "Collapse sidebar to icons"
                    };
                    let toggle_resp = toggle_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(toggle_tip);
                    toggle_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, toggle_tip)
                    });
                    paint_sidebar_toggle_glyph(ui, toggle_rect, &toggle_resp, header_fg, &style_tokens);
                    if toggle_resp.clicked() {
                        if is_bento {
                            self.sidebar_pinned = !self.sidebar_pinned;
                        } else {
                            self.sidebar_user_collapsed = !self.sidebar_user_collapsed;
                        }
                    }
                    ui.add_space(SPACE_XS);
                    let title_text = if is_bento {
                        format!("Nexus › {active_title}")
                    } else {
                        active_title.clone()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(title_text)
                                .font(crate::theme::spacing::font_semibold(TEXT_SECTION))
                                .color(header_fg),
                        )
                        .selectable(false)
                        .truncate(),
                    );
                    if is_bento {
                        ui.add_space(SPACE_MD);
                        let load_text = toolbar_load_text(cpu_now, mem_now);
                        if telemetry_pill(ui, &load_text, &style_tokens, style_spec)
                            .on_hover_text("Open CPU and memory telemetry in Performance")
                            .clicked()
                        {
                            self.navigate_to_perf_subtab(PerfSubTab::Cpu);
                        }
                        if let Some(temp_text) = toolbar_temp_text(temp_now)
                            && telemetry_pill(ui, &temp_text, &style_tokens, style_spec)
                                .on_hover_text("Open Thermals in Performance")
                                .clicked()
                        {
                            self.navigate_to_perf_subtab(PerfSubTab::Thermals);
                        }
                    }
                    ui.add_space(SPACE_SM);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        #[cfg(any(target_os = "windows", target_os = "linux"))]
                        {
                            use crate::frameless_chrome::{CaptionKind, draw_caption_button};
                            let prev_gap = ui.spacing().item_spacing.x;
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let is_maximized =
                                self.window.as_ref().is_some_and(|w| w.is_maximized());
                            let close_tip = if self.tray.is_some() && self.auto_exit_ms.is_none() {
                                "Close to tray"
                            } else {
                                "Close"
                            };
                            let close_resp =
                                draw_caption_button(ui, CaptionKind::Close, active_dark, header_fg)
                                    .on_hover_text(close_tip);
                            let max_resp = draw_caption_button(
                                ui,
                                CaptionKind::Maximize {
                                    maximized: is_maximized,
                                },
                                active_dark,
                                header_fg,
                            )
                            .on_hover_text(if is_maximized { "Restore" } else { "Maximize" });
                            let min_resp = draw_caption_button(
                                ui,
                                CaptionKind::Minimize,
                                active_dark,
                                header_fg,
                            )
                            .on_hover_text("Minimize");
                            ui.spacing_mut().item_spacing.x = prev_gap;
                            ui.add_space(SPACE_SM);

                            let strip_rect = min_resp.rect.union(close_resp.rect);
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::unique("nexus_win_caption_rect"),
                                    strip_rect,
                                );
                            });

                            if min_resp.clicked()
                                && let Some(win) = &self.window
                            {
                                win.set_minimized(true);
                            }
                            if max_resp.clicked()
                                && let Some(win) = &self.window
                            {
                                win.set_maximized(!win.is_maximized());
                            }
                            if close_resp.clicked() {
                                if self.tray.is_some() && self.auto_exit_ms.is_none() {
                                    let win_opt = self.window.clone();
                                    self.mark_prefs_dirty();
                                    self.flush_prefs_if_dirty(true);
                                    self.window_visible = false;
                                    self.hidden_since = Some(Instant::now());
                                    self.hidden_trimmed = false;
                                    self.sync_cadence_lease();
                                    if let Some(win) = win_opt {
                                        win.set_visible(false);
                                    }
                                } else if self.quit_allowed() {
                                    self.pending_quit = true;
                                }
                            }
                        }

                        // Quick Style & Theme popover (rightmost, left of the caption buttons).
                        let out = crate::desktop_views::draw_quick_appearance_popover(
                            ui,
                            &mut self.app.theme,
                            &mut self.color_wheel,
                            &mut self.last_tint_mode,
                            accent,
                            reduced_motion,
                        );
                        appearance_outcome.changed |= out.changed;
                        appearance_outcome.open_settings |= out.open_settings;

                        // Quick actions: the former "More Features" items plus page actions.
                        let actions_btn = egui::Button::new(
                            RichText::new("     Actions").font(FontId::proportional(13.0)),
                        )
                        .min_size(Vec2::new(0.0, 26.0));
                        let (actions_resp, _) =
                            egui::containers::menu::MenuButton::from_button(actions_btn).ui(ui, |ui| {
                            let gm_label = if self.gaming_mode.active {
                                "Gaming Mode: ON"
                            } else {
                                "Gaming Mode"
                            };
                            if ui
                                .button(gm_label)
                                .on_hover_text(
                                    "Gaming Mode: pause background shaders and throttle background hogs for maximum frame rate",
                                )
                                .clicked()
                            {
                                self.toggle_gaming_mode();
                                ui.close();
                            }
                            let popout_on = self.show_popout_overlay
                                && self.app.theme.popout_mode != PopoutMode::Off;
                            let popout_lbl = if popout_on {
                                "Dock Popout (On Desktop)"
                            } else {
                                "Launch Popout Window"
                            };
                            if ui
                                .button(popout_lbl)
                                .on_hover_text(
                                    "Open or close the independent floating .nexusskin desktop mini-monitor window",
                                )
                                .clicked()
                            {
                                self.toggle_popout_mode();
                                ui.close();
                            }
                            if ui
                                .button("Optimize Memory (dry run)")
                                .on_hover_text(
                                    "Identify heavy memory consumers eligible for background working-set trim",
                                )
                                .clicked()
                            {
                                self.optimize_memory_dry_run();
                                ui.close();
                            }
                            if ui
                                .button("Fullscreen Screensaver (F12)")
                                .on_hover_text(
                                    "Launch fullscreen 3D Vector Tunnel telemetry screensaver (F12)",
                                )
                                .clicked()
                            {
                                self.screensaver_active = true;
                                self.screensaver_last_pointer_activity = Instant::now();
                                ui.close();
                            }
                            if ui
                                .button(format!(
                                    "Text Zoom: {}%",
                                    self.app.theme.text_size_percent
                                ))
                                .on_hover_text("Cycle interface text zoom scale (100% - 200%)")
                                .clicked()
                            {
                                let pct = if self.app.theme.text_size_percent >= 200 {
                                    self.app.theme.text_size_percent = 100;
                                    100
                                } else {
                                    self.app.theme.increase_text_size()
                                };
                                ui.ctx().set_zoom_factor(
                                    (f32::from(pct) / 100.0)
                                        * meta.font_size_multiplier.clamp(0.75, 2.0),
                                );
                                prefs_dirty = true;
                            }
                            if self.active_view == GuiView::Dest(Destination::Summary) {
                                ui.separator();
                                let editing = self.page_editor.is_editing();
                                if ui
                                    .button(if editing {
                                        "Finish editing page"
                                    } else {
                                        "Edit page"
                                    })
                                    .on_hover_text("Add, reorder, remove, or configure tiles on this page")
                                    .clicked()
                                {
                                    self.toggle_page_edit();
                                    ui.close();
                                }
                                ui.menu_button("Page actions", |ui| {
                                    let id = self.active_page.clone();
                                    toolbar_page_action = self.page_actions_menu(ui, &id, true);
                                });
                            }
                        });
                        let actions_resp = actions_resp.on_hover_text(
                            "Quick actions: gaming mode, popout, optimize memory, screensaver, text zoom, page actions",
                        );
                        let icon_rect = Rect::from_center_size(
                            Pos2::new(actions_resp.rect.left() + 15.0, actions_resp.rect.center().y),
                            Vec2::splat(14.0),
                        );
                        crate::liquid::draw_settings_icon(
                            ui.painter(),
                            icon_rect,
                            crate::liquid::SettingsIcon::Sparkles,
                            ui.visuals().text_color(),
                        );
                        if actions_resp.has_focus() {
                            crate::style_painters::draw_focus_ring(
                                ui.painter(),
                                actions_resp.rect,
                                6.0,
                                &style_tokens,
                            );
                        }

                        // Command palette trigger pill.
                        let palette_label = if cfg!(target_os = "macos") {
                            "Cmd+K"
                        } else {
                            "Ctrl+K"
                        };
                        let palette_resp = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("Search  {palette_label}"))
                                        .font(FontId::proportional(12.5))
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .corner_radius(CornerRadius::same(13))
                                .min_size(Vec2::new(0.0, 26.0)),
                            )
                            .on_hover_text(format!(
                                "Open the command palette: go to any view or run an action ({palette_label})"
                            ));
                        if palette_resp.has_focus() {
                            crate::style_painters::draw_focus_ring(
                                ui.painter(),
                                palette_resp.rect,
                                13.0,
                                &style_tokens,
                            );
                        }
                        if palette_resp.clicked() {
                            self.command_palette_open = !self.command_palette_open;
                            self.command_palette_query.clear();
                        }

                        // Compact health status: dot + concise text, no loud badge.
                        ui.add_space(SPACE_XS);
                        let h_word = match health_summary.overall_level {
                            HealthLevel::Excellent => "Optimal",
                            HealthLevel::Good => "Good",
                            HealthLevel::Fair => "Fair",
                            HealthLevel::Poor => "Degraded",
                            HealthLevel::Critical => "Critical",
                        };
                        let h_col = health_level_hig_color(ui, health_summary.overall_level);
                        let status_fg = if style_spec.surface.luna_header_gradient {
                            style_tokens.classic_header_fg
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{h_word} · {:.0}",
                                        health_summary.overall_score
                                    ))
                                    .font(FontId::proportional(12.5))
                                    .color(status_fg),
                                )
                                .selectable(false),
                            )
                            .on_hover_text("System health score");
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 4.0, h_col);
                    });
                });
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                if let Some(win) = &self.window {
                    if top_drag_resp.double_clicked_by(egui::PointerButton::Primary) {
                        win.set_maximized(!win.is_maximized());
                    } else if top_drag_resp.drag_started_by(egui::PointerButton::Primary)
                        && win_resize_dir.is_none()
                        && !ui.ctx().any_popup_open()
                    {
                        let _ = win.drag_window();
                    }
                }
                #[cfg(target_os = "macos")]
                if let Some(win) = &self.window
                    && top_drag_resp.drag_started_by(egui::PointerButton::Primary)
                    && !ui.ctx().any_popup_open()
                {
                    let _ = win.drag_window();
                }
            });
        // Same write path as the Settings appearance controls: mutate `self.app.theme`,
        // then mark prefs dirty (flushed by the frame's `prefs_dirty` handling).
        if appearance_outcome.changed {
            prefs_dirty = true;
        }
        if appearance_outcome.open_settings {
            self.settings_tab = SettingsTab::StyleAndTheme;
            self.active_view = GuiView::Dest(Destination::Settings);
            self.platform_cache
                .ensure_loaded_sync_for_view(self.active_view);
        }
        if let Some(action) = toolbar_page_action {
            self.apply_page_menu_action(action);
        }

        // Quiet Bottom Health Strip
        let rt_state = self
            .auto_runtime_shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        egui::Panel::bottom("nexus_status_bar")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(win_bg)
                    .inner_margin(egui::Margin {
                        left: SPACE_MD as i8,
                        right: SPACE_MD as i8,
                        top: SPACE_XS as i8,
                        bottom: SPACE_SM as i8,
                    }),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let status_text = format_status_bar_text(
                        &self.snapshot,
                        self.platform_cache.primary_ip.as_deref(),
                        rt_state.recent_alerts.len(),
                        &self.action_status,
                    );
                    ui.label(
                        RichText::new(status_text)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            });

        // Left 4-Section Grouped macOS Sidebar (navigation + pinned bottom footer)
        let sidebar_alpha = if glass_on {
            ((crate::theme::glass_bar_wash(active_dark, self.app.theme.nexusglass_surface_wash)
                * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8)
                .max(opacity_floor_q)
        } else {
            255
        };
        let sidebar_rgb = self
            .app
            .theme
            .apply_display_saturation(meta.sidebar_bg_srgb);
        let sidebar_base = if self.app.theme.display_mode == DisplayMode::Color
            && self.app.theme.ui_style != crate::style::UiStyle::ModernGlass
        {
            // Non-default styles: sidebar surface from the resolved style tokens.
            style_tokens.sidebar_fill
        } else if self.app.theme.display_mode == DisplayMode::Color {
            srgb_to_color32(sidebar_rgb)
        } else {
            win_bg
        };
        let sidebar_fill = Color32::from_rgba_unmultiplied(
            sidebar_base.r(),
            sidebar_base.g(),
            sidebar_base.b(),
            sidebar_alpha,
        );
        let mut page_click: Option<crate::pages::model::PageId> = None;
        let mut sidebar_action: Option<PageMenuAction> = None;
        // Sidebar choreography: target width from layout + state, smoothed by a critically
        // damped spring (snaps under reduced motion).
        let viewport_w = ui.ctx().viewport_rect().width();
        let pointer_over_sidebar = self.sidebar_last_rect.is_some_and(|r| {
            ui.ctx()
                .pointer_hover_pos()
                .is_some_and(|p| r.expand(2.0).contains(p))
        });
        // Keep Bento expanded while a popup (page context menu) is open from it.
        let sidebar_hovered = pointer_over_sidebar
            || (is_bento
                && self.sidebar_anim_w > SIDEBAR_RAIL_W + 1.0
                && ui.ctx().any_popup_open());
        let target_w = sidebar_target_width(
            layout,
            self.active_view == GuiView::Dest(Destination::Settings),
            viewport_w,
            self.sidebar_user_collapsed,
            sidebar_hovered,
            self.sidebar_pinned,
        );
        let dt = ui.input(|i| i.stable_dt);
        self.sidebar_anim_w = crate::style_painters::critically_damped_step(
            self.sidebar_anim_w,
            &mut self.sidebar_anim_v,
            target_w,
            dt,
            SIDEBAR_WIDTH_OMEGA,
            os_reduced_motion,
        );
        if (self.sidebar_anim_w - target_w).abs() < 0.25 {
            self.sidebar_anim_w = target_w;
            self.sidebar_anim_v = 0.0;
        } else {
            ui.ctx().request_repaint();
        }
        let sidebar_w = self.sidebar_anim_w.round();
        let rail = sidebar_w < SIDEBAR_RAIL_CONTENT_BELOW;
        let floating = style_spec.geometry.sidebar_floating && !rail;
        let float_inset: i8 = 10;
        let row_pad: f32 = 6.0;
        let row_radius = if floating {
            crate::style::GeometrySpec::inner_radius(style_spec.geometry.panel_radius, row_pad)
        } else {
            style_spec.geometry.control_radius
        };
        let sidebar_frame = if floating {
            egui::Frame::new()
                .fill(sidebar_fill)
                .inner_margin(egui::Margin::same(row_pad as i8))
                .outer_margin(egui::Margin::same(float_inset))
                .corner_radius(CornerRadius::same(
                    style_spec.geometry.panel_radius.clamp(0.0, 255.0) as u8,
                ))
                .stroke(Stroke::new(
                    style_spec.geometry.hairline_width.max(0.5),
                    style_tokens.border,
                ))
                .shadow(egui::Shadow {
                    offset: [0, 2],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(if active_dark { 70 } else { 28 }),
                })
        } else {
            egui::Frame::side_top_panel(ui.style())
                .fill(sidebar_fill)
                .inner_margin(if rail {
                    egui::Margin::symmetric(8, 12)
                } else {
                    egui::Margin::symmetric(10, 12)
                })
        };
        let row_style = SidebarRowStyle {
            spec: style_spec,
            tokens: &style_tokens,
            radius: row_radius,
            rail,
        };
        let sidebar_resp = egui::Panel::left("nexus_sidebar")
            .frame(sidebar_frame)
            .exact_size(sidebar_w)
            .resizable(false)
            .show_separator_line(!floating)
            .show(ui, |ui| {
                egui::Panel::bottom("nexus_sidebar_footer")
                    .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT).inner_margin(
                        egui::Margin {
                            left: 0,
                            right: 0,
                            top: SPACE_SM as i8,
                            bottom: if floating { 0 } else { SPACE_SM as i8 },
                        },
                    ))
                    .show(ui, |ui| {
                        // Single pinned Settings row (appearance moved to the toolbar).
                        let settings_selected =
                            self.active_view == GuiView::Dest(Destination::Settings);
                        if sidebar_nav_row(ui, "Settings", settings_selected, accent, row_style)
                            .on_hover_text("Open Settings")
                            .clicked()
                        {
                            self.active_view = GuiView::Dest(Destination::Settings);
                            self.platform_cache
                                .ensure_loaded_sync_for_view(self.active_view);
                        }
                    });

                let nav_height = (ui.available_height() - 6.0).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("nav_scroll")
                    .max_height(nav_height)
                    .show(ui, |ui| {
                        // PAGES section (PR 7): shown once the user has a page other than the
                        // Dashboard, or the Dashboard is hidden. With the Dashboard alone the
                        // sidebar is unchanged.
                        let entries = self.page_library.entries();
                        let visible: Vec<_> = entries.iter().filter(|e| !e.hidden).collect();
                        let show_pages = !(visible.len() == 1 && visible[0].is_dashboard());
                        let dashboard_id = crate::pages::model::PageId(
                            crate::pages::store::DASHBOARD_PAGE_ID.to_string(),
                        );
                        if show_pages {
                            if !rail {
                                sidebar_section_title(ui, "Pages");
                            }
                            for entry in &visible {
                                let selected = self.active_view
                                    == GuiView::Dest(Destination::Summary)
                                    && self.active_page == entry.id;
                                let resp =
                                    sidebar_nav_row(ui, &entry.title, selected, accent, row_style);
                                if resp.clicked() {
                                    page_click = Some(entry.id.clone());
                                }
                                resp.context_menu(|ui| {
                                    if let Some(a) = self.page_actions_menu(ui, &entry.id, true) {
                                        sidebar_action = Some(a);
                                    }
                                });
                            }
                            ui.add_space(SPACE_SM);
                        }
                        for (sec_idx, (section_title, views)) in
                            GuiView::SIDEBAR_SECTIONS.iter().enumerate()
                        {
                            if rail {
                                if sec_idx > 0 {
                                    ui.add_space(SPACE_XS);
                                    ui.separator();
                                    ui.add_space(SPACE_XS);
                                }
                            } else {
                                if sec_idx > 0 {
                                    ui.add_space(SPACE_SM);
                                }
                                sidebar_section_title(ui, section_title);
                            }
                            for &nav in *views {
                                let is_page_host = nav == GuiView::Dest(Destination::Summary);
                                if is_page_host && show_pages {
                                    continue;
                                }
                                let selected = self.active_view == nav;
                                // The page host row shows the Dashboard page's title, so a
                                // rename shows even when it is the only page.
                                let title = if is_page_host {
                                    entries
                                        .iter()
                                        .find(|e| e.is_dashboard())
                                        .map_or(nav.title(), |e| e.title.as_str())
                                } else {
                                    nav.title()
                                };
                                let resp = sidebar_nav_row(ui, title, selected, accent, row_style);
                                if is_page_host {
                                    resp.context_menu(|ui| {
                                        if let Some(a) =
                                            self.page_actions_menu(ui, &dashboard_id, true)
                                        {
                                            sidebar_action = Some(a);
                                        }
                                    });
                                    if resp.clicked() {
                                        page_click = Some(dashboard_id.clone());
                                    }
                                    continue;
                                }
                                if resp.clicked() {
                                    self.active_view = nav;
                                    self.platform_cache.ensure_loaded_sync_for_view(nav);
                                }
                            }
                        }
                        ui.add_space(SPACE_XS);
                    });
            });
        self.sidebar_last_rect = Some(sidebar_resp.response.rect);
        if let Some(id) = page_click {
            self.request_open_page(id);
            if self.active_view == GuiView::Dest(Destination::Summary) {
                self.platform_cache
                    .ensure_loaded_sync_for_view(GuiView::Dest(Destination::Summary));
            }
        }
        if let Some(action) = sidebar_action {
            self.apply_page_menu_action(action);
        }

        // Unified Right Inspector Drawer (merges Process Details & Inspector)
        if self.app.process_table.inspector_open {
            self.proc_details.poll();
            let sel_key = self
                .app
                .process_table
                .selection
                .primary()
                .copied()
                .or(self.app.process_table.selected_key);
            let dossier =
                sel_key.and_then(|k| self.app.process_table.inspect_process(&self.snapshot, k));
            egui::Panel::right("nexus_process_inspector")
                .resizable(true)
                .default_size(340.0)
                .min_size(280.0)
                .show(ui, |ui| {
                    hig_card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let weak = ui.visuals().weak_text_color();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Process Inspector")
                                    .font(FontId::proportional(TEXT_SECTION))
                                    .strong(),
                            );
                            if let Some(ref d) = dossier {
                                let st_col = if d.status_label == "Exited" {
                                    hig_red(ui)
                                } else {
                                    hig_green(ui)
                                };
                                hig_status_pill(ui, d.status_label.as_str(), st_col);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Close").clicked() {
                                        self.app.process_table.inspector_open = false;
                                        self.app.process_table.details_open = false;
                                    }
                                },
                            );
                        });
                        ui.add_space(SPACE_XS);
                        let Some(d) = dossier else {
                            ui.label(
                                RichText::new("Select a process to inspect its live telemetry and command details.")
                                    .color(weak),
                            );
                            return;
                        };
                        let is_live = d.status_label != "Exited";
                        if is_live {
                            self.proc_details.request(d.key, ui.ctx());
                        }
                        let det = self.proc_details.get(&d.key).cloned();
                        let spark = self.platform_cache.process_sparklines.get(&d.key).cloned();
                        let pending = det.is_none() && is_live;
                        let det = det.unwrap_or_default();
                        let na = if det.ended {
                            "Process ended"
                        } else if !is_live {
                            "Exited"
                        } else if pending {
                            "Loading..."
                        } else {
                            "Not available"
                        };
                        egui::ScrollArea::vertical()
                            .id_salt("process_inspector_scroll")
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let empty: std::collections::VecDeque<f32> = std::collections::VecDeque::new();
                                ui.label(RichText::new("CPU history").font(FontId::proportional(TEXT_CAPTION)).color(weak));
                                crate::desktop_views::draw_history_line(
                                    ui,
                                    spark.as_ref().map_or(&empty, |s| &s.cpu),
                                    Vec2::new(ui.available_width().max(160.0), ROW_HEIGHT * 1.25),
                                    false,
                                );
                                ui.add_space(SPACE_XS);
                                ui.label(RichText::new("Memory history (MiB)").font(FontId::proportional(TEXT_CAPTION)).color(weak));
                                crate::desktop_views::draw_history_line(
                                    ui,
                                    spark.as_ref().map_or(&empty, |s| &s.mem_mib),
                                    Vec2::new(ui.available_width().max(160.0), ROW_HEIGHT * 1.25),
                                    false,
                                );
                                ui.add_space(SPACE_SM);
                                egui::Grid::new("inspector_facts_grid")
                                    .num_columns(2)
                                    .striped(true)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        let row = |ui: &mut egui::Ui, k: &str, v: String, strong: bool| {
                                            ui.label(RichText::new(k).color(weak));
                                            let txt = if strong {
                                                RichText::new(v).strong()
                                            } else {
                                                RichText::new(v)
                                            };
                                            ui.add(egui::Label::new(txt).wrap().selectable(true));
                                            ui.end_row();
                                        };
                                        row(ui, "Name", d.name.to_string(), true);
                                        row(ui, "PID / Parent", format!("{} / {}", d.key.pid, d.ppid), false);
                                        row(ui, "Creation Token", format!("{} us", d.key.creation_token_us), false);
                                        row(ui, "Coalition Group", d.group_key.to_string(), false);
                                        row(ui, "User", det.user.clone().unwrap_or_else(|| na.into()), false);
                                        row(ui, "Started", det.started.clone().unwrap_or_else(|| na.into()), false);
                                        row(ui, "Command", det.command.clone().unwrap_or_else(|| na.into()), false);
                                        if let Some(n) = det.open_files {
                                            row(ui, "Open files", n.to_string(), false);
                                        }
                                        row(ui, "CPU Load", d.cpu_formatted.clone(), false);
                                        row(ui, "Phys Footprint", d.phys_footprint_formatted.clone(), false);
                                        row(ui, "Resident (RSS)", d.resident_formatted.clone(), false);
                                    });

                                ui.add_space(SPACE_SM);
                                ui.separator();
                                ui.add_space(SPACE_XS);
                                ui.label(
                                    RichText::new("PID-Reuse-Safe Controls")
                                        .font(FontId::proportional(TEXT_BODY))
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(
                                        "Verifies PID and creation token, then confirms before acting.",
                                    )
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(weak),
                                );
                                ui.add_space(SPACE_XS);
                                ui.horizontal_wrapped(|ui| {
                                    let style_spec = self.style_spec;
                                    let style_tokens = self.style_tokens;
                                    let reduced_motion = crate::theme::os_prefers_reduced_motion();
                                    for (label, action) in [
                                        ("Hold to Quit", ProcAction::Quit),
                                        ("Hold to Force Quit", ProcAction::ForceQuit),
                                    ] {
                                        let (resp, confirmed) =
                                            crate::style_painters::hold_to_confirm_button(
                                                ui,
                                                label,
                                                crate::style_painters::DEFAULT_HOLD_SECS,
                                                style_spec,
                                                &style_tokens,
                                                reduced_motion,
                                            );
                                        resp.on_hover_text(
                                            "Press and hold (pointer, Space or Enter) for about 0.7 s",
                                        );
                                        if confirmed {
                                            self.request_process_action(
                                                vec![(d.key, d.name.to_string())],
                                                action,
                                                None,
                                            );
                                        }
                                    }
                                    if ui.button("Suspend").clicked() {
                                        self.request_process_action(
                                            vec![(d.key, d.name.to_string())],
                                            ProcAction::Suspend,
                                            None,
                                        );
                                    }
                                    if ui.button("Resume").clicked() {
                                        self.request_process_action(
                                            vec![(d.key, d.name.to_string())],
                                            ProcAction::Resume,
                                            None,
                                        );
                                    }
                                });
                                ui.add_space(SPACE_XS);
                                ui.horizontal_wrapped(|ui| {
                                    for &nice in &PRIORITY_PRESET_VALUES {
                                        if ui.button(format!("Nice {nice:+}")).clicked() {
                                            self.request_process_action(
                                                vec![(d.key, d.name.to_string())],
                                                ProcAction::SetPriority,
                                                Some(nice),
                                            );
                                        }
                                    }
                                });
                            });
                    });
                });
        }

        // Right edit drawer (page settings or one tile) while the Dashboard page is in Editing.
        if self.active_view == GuiView::Dest(Destination::Summary)
            && self.page_editor.is_editing()
            && self.page_drawer.is_some()
        {
            self.draw_page_drawer(ui);
        }

        // Main Central Panel dispatching all 18 views
        // The page view uses the page's own outer margin (density token); every other view
        // keeps egui's central panel frame.
        let central_frame = if self.active_view == GuiView::Dest(Destination::Summary) {
            let m = self.app.theme.density.page_margin(self.page_view.margin);
            egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::same(m as i8))
        } else {
            egui::Frame::central_panel(ui.style())
        };
        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| match self.active_view {
                GuiView::Dest(Destination::Summary) => self.draw_summary_view(ui, accent),
                GuiView::Dest(Destination::Performance) => self.draw_performance_view(ui, accent),
                GuiView::Dest(Destination::Processes) => {
                    if self.draw_processes_view(ui, accent) {
                        prefs_dirty = true;
                    }
                }
                GuiView::Dest(Destination::Services) => {
                    draw_services_view(
                        ui,
                        &mut self.platform_cache,
                        &mut self.action_status,
                        accent,
                    );
                }
                GuiView::Dest(Destination::Startup) => {
                    draw_startup_view(
                        ui,
                        &mut self.platform_cache,
                        &mut self.action_status,
                        accent,
                    );
                }
                GuiView::Dest(Destination::Connections) => {
                    draw_connections_view(ui, &mut self.platform_cache, accent);
                }
                GuiView::WirelessRadar => {
                    draw_wireless_radar_view(
                        ui,
                        &mut self.platform_cache,
                        &self.wifi_async_slot,
                        &self.lan_async_slot,
                        accent,
                    );
                }
                GuiView::Dest(Destination::AppleSilicon) => {
                    self.draw_apple_silicon_view(ui, accent);
                }
                GuiView::Dest(Destination::DiskSpace) => self.draw_disk_space_view(ui, accent),
                GuiView::Dest(Destination::FlightRecorder) => {
                    self.draw_flight_recorder_view(ui, accent);
                }
                GuiView::Dest(Destination::Benchmarks) => self.draw_benchmarks_view(ui, accent),
                GuiView::Dest(Destination::SystemInfo) => {
                    if self.storage_inspector.is_empty() && !self.storage_inspector_loading {
                        self.storage_inspector_loading = true;
                        let slot = Arc::clone(&self.storage_inspector_slot);
                        std::thread::spawn(move || {
                            let data = collect_storage_inspector();
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
                        });
                    }
                    if let Some((report, filename)) = draw_system_info_and_health_view(
                        ui,
                        &self.snapshot,
                        &mut self.platform_cache,
                        &self.storage_inspector,
                        &mut self.sysinfo_category,
                        &self.wifi_async_slot,
                        accent,
                    ) {
                        self.start_sysinfo_export(report, &filename);
                    }
                }
                GuiView::Dest(Destination::Users) => {
                    draw_users_view(ui, &mut self.platform_cache, accent);
                }
                GuiView::Dest(Destination::InstalledApps) => {
                    if draw_installed_apps_view(ui, &mut self.platform_cache, accent) {
                        prefs_dirty = true;
                    }
                }
                GuiView::Dest(Destination::Drivers) => {
                    draw_drivers_view(ui, &mut self.platform_cache, accent);
                }
                GuiView::Dest(Destination::PowerAndFreq) => {
                    let prev_sleep = self.sleep_preventing;
                    draw_power_and_freq_view(
                        ui,
                        &self.snapshot,
                        &mut self.sleep_preventing,
                        &mut self.perf_profiles,
                        &mut self.action_status,
                        accent,
                    );
                    if self.sleep_preventing != prev_sleep {
                        prefs_dirty = true;
                    }
                }
                GuiView::Dest(Destination::Settings) => {
                    let mut chrome_actions: Vec<ChromeAction> = Vec::new();
                    let mut chrome_dirty = false;
                    let mut rules_dirty = false;
                    let mut reset_confirmations = false;
                    let rate_ms = self.preferred_interval_ms;
                    let gaming_active = self.gaming_mode.active;
                    let popout_active =
                        self.show_popout_overlay && self.app.theme.popout_mode != PopoutMode::Off;
                    let skips_set = self.confirm_skips.any();
                    let snap = &self.snapshot;
                    let rules_engine = &mut self.rules_engine;
                    let mem_reclaim = &self.mem_reclaim;
                    let new_rule_pattern = &mut self.new_rule_pattern;
                    let new_rule_cpu_threshold = &mut self.new_rule_cpu_threshold;
                    let last_tint_mode = &mut self.last_tint_mode;
                    let mut replay_welcome = false;
                    let settings_dirty = {
                        let mut settings_ctx = SettingsViewCtx {
                            active_tab: &mut self.settings_tab,
                            theme: &mut self.app.theme,
                            color_wheel: &mut self.color_wheel,
                            saved_custom_presets: &mut self.saved_custom_presets,
                            preset_json_buf: &mut self.preset_json_buf,
                            quiet_hours: &mut self.quiet_hours,
                            autobalance: &mut self.autobalance,
                            idle_throttle: &mut self.idle_throttle,
                            automation_auto_execute: &mut self.automation_auto_execute,
                            alerts_cpu_thresh: &mut self.alerts_cpu_thresh,
                            alerts_mem_thresh: &mut self.alerts_mem_thresh,
                            alerts_temp_thresh: &mut self.alerts_temp_thresh,
                            alerts_disk_thresh: &mut self.alerts_disk_thresh,
                            alerts_webhook_buf: &mut self.alerts_webhook_buf,
                            runtime_state: &rt_state,
                            remote_server: &mut self.remote_server,
                            remote_allow_cgnat: &mut self.remote_allow_cgnat,
                            remote_advertise_bonjour: &mut self.remote_advertise_bonjour,
                            sensor_ai: &mut self.sensor_ai,
                            tokio_handle: self.tokio_rt.handle(),
                            status_out: &mut self.action_status,
                            replay_welcome: &mut replay_welcome,
                            accent,
                            popout_display: &mut |ui, theme, card| {
                                let (dirty, actions) = if card == "pop.popout" {
                                    draw_popout_card(ui, theme, popout_active, accent)
                                } else {
                                    draw_display_cadence_card(
                                        ui,
                                        theme,
                                        last_tint_mode,
                                        rate_ms,
                                        gaming_active,
                                        accent,
                                    )
                                };
                                chrome_dirty |= dirty;
                                chrome_actions.extend(actions);
                            },
                            automation_extra: &mut |ui, card| {
                                if card == "auto.confirm" {
                                    if draw_confirmations_card(ui, skips_set, accent) {
                                        reset_confirmations = true;
                                    }
                                } else if draw_watchdog_rules_card(
                                    ui,
                                    snap,
                                    rules_engine,
                                    mem_reclaim,
                                    new_rule_pattern,
                                    new_rule_cpu_threshold,
                                    accent,
                                ) {
                                    rules_dirty = true;
                                }
                            },
                            updates: &mut |ui| self.update.settings_controls(ui),
                        };
                        draw_settings_view(ui, &mut settings_ctx)
                    };
                    if replay_welcome {
                        self.welcome_tour.replay();
                    }
                    if reset_confirmations {
                        chrome_actions.push(ChromeAction::ResetConfirmations);
                    }
                    if settings_dirty || chrome_dirty || rules_dirty {
                        prefs_dirty = true;
                    }
                    if self.apply_chrome_actions(chrome_actions) {
                        prefs_dirty = true;
                    }
                }
                GuiView::Honesty => self.draw_honesty_view(ui, accent),
            });

        // Cmd+K Command Palette Modal
        if self.command_palette_open {
            self.draw_command_palette_modal(ui, accent);
        }

        // First-launch / replay Welcome & Feature Intro Modal
        let welcome_outcome = draw_welcome_tour_modal(
            ui.ctx(),
            &mut self.welcome_tour,
            &mut self.app.theme,
            accent,
        );
        if welcome_outcome.completed_or_skipped {
            self.welcome_seen = true;
        }
        if welcome_outcome.prefs_dirty {
            prefs_dirty = true;
        }

        let update_ctx = ui.ctx().clone();
        self.update.show(&update_ctx);
        self.draw_process_dialogs(&update_ctx);
        self.draw_process_confirm(&update_ctx);
        let file_lock_actions =
            draw_file_lock_finder_modal(&update_ctx, &mut self.file_lock_finder, accent);
        for action in file_lock_actions {
            match action {
                FileLockModalAction::PickFile => self.spawn_file_lock_picker(false),
                FileLockModalAction::PickFolder => self.spawn_file_lock_picker(true),
                FileLockModalAction::Recheck => {
                    let paths = self.file_lock_finder.target_paths.clone();
                    self.start_file_lock_scan(paths);
                }
                FileLockModalAction::Terminate { pid, key } => {
                    self.spawn_file_lock_terminate(pid, key);
                }
            }
        }

        // Page edit shortcuts: Cmd/Ctrl+Z, Shift+Cmd/Ctrl+Z and Esc. They run after every
        // dialog and modal of the frame, so a dialog that closes on Esc takes the key first,
        // and only when no text field has focus and no popup, prompt or palette is open.
        if self.page_editor.is_editing()
            && !self.page_editor.is_confirming()
            && esc_was_free
            && !self.command_palette_open
            && !self.welcome_tour.open
            && self.page_dialog.is_none()
            && self.active_view == GuiView::Dest(Destination::Summary)
            && !ui.ctx().egui_wants_keyboard_input()
            && !ui.ctx().any_popup_open()
        {
            // Esc is consumed so the ConfirmLeave modal it may open does not read the same
            // press as its own close (Keep editing).
            let (redo, undo, esc) = ui.ctx().input_mut(|i| {
                let redo = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
                let undo = i.consume_key(egui::Modifiers::COMMAND, Key::Z);
                (
                    redo,
                    undo,
                    i.consume_key(egui::Modifiers::NONE, Key::Escape),
                )
            });
            if redo {
                self.page_edit_redo();
            } else if undo {
                self.page_edit_undo();
            }
            if redo || undo {
                self.drop_stale_page_selection();
            }
            if esc {
                self.leave_page_edit(EditIntent::CloseEditor);
            }
        }

        // Navigation guard: any path that switched away from the Dashboard this frame while
        // its page is in Editing goes through ConfirmLeave (no path commits silently).
        if self.page_editor.is_editing()
            && view_at_frame_start == GuiView::Dest(Destination::Summary)
            && self.active_view != view_at_frame_start
        {
            let target = self.active_view;
            self.active_view = view_at_frame_start;
            self.leave_page_edit(EditIntent::OpenView(target));
        }
        self.poll_page_file_dialog();
        self.draw_page_confirm_leave(&update_ctx);
        if !self.page_editor.is_confirming() {
            self.draw_page_dialog(&update_ctx);
        }

        // Close the open edit gesture once its pointer is up and its widget lost focus.
        if let Some(session) = self.page_editor.session_mut()
            && let Some(key) = session.gesture()
        {
            let down = update_ctx.input(|i| i.pointer.any_down());
            let focused = update_ctx.memory(|m| m.focused()).map(|id| id.value());
            if !down && focused != Some(key) {
                session.end_gesture();
            }
        }

        if view_at_frame_start == GuiView::Dest(Destination::DiskSpace)
            && self.active_view != GuiView::Dest(Destination::DiskSpace)
        {
            self.treemap_rects.clear();
            self.treemap_rects.shrink_to_fit();
            self.treemap_last_size = None;
        }

        self.sync_cadence_lease();

        if prefs_dirty {
            self.mark_prefs_dirty();
        }

        #[cfg(any(target_os = "windows", target_os = "linux"))]
        if let Some(dir) = win_resize_dir
            && !ui.ctx().egui_is_using_pointer()
            && !ui.ctx().any_popup_open()
        {
            ui.ctx()
                .set_cursor_icon(crate::frameless_chrome::resize_cursor(dir));
        }
    }

    /// Applies actions requested from the Settings chrome card. Returns true when prefs changed.
    fn apply_chrome_actions(&mut self, actions: Vec<ChromeAction>) -> bool {
        let mut dirty = false;
        for action in actions {
            match action {
                ChromeAction::SetRate(ms) => {
                    self.preferred_interval_ms = ms;
                    self.sync_cadence_lease();
                    dirty = true;
                }
                ChromeAction::ToggleGaming => self.toggle_gaming_mode(),
                ChromeAction::TogglePopout => self.toggle_popout_mode(),
                ChromeAction::ResetConfirmations => {
                    self.confirm_skips.reset();
                    self.action_status = "Process action confirmations are back on.".to_string();
                    dirty = true;
                }
                ChromeAction::ResetPopoutPosition => {
                    self.popout_pos_x = None;
                    self.popout_pos_y = None;
                    self.popout_pos_dirty_at = None;
                    if let Some(pop_win) = &self.popout_window {
                        pop_win.set_outer_position(winit::dpi::LogicalPosition::new(960.0, 96.0));
                    }
                    dirty = true;
                }
            }
        }
        dirty
    }

    fn draw_native_popout_window(&mut self, pop_win: &Arc<Window>, event_loop: &ActiveEventLoop) {
        if !self.window_visible {
            let now = Instant::now();
            let dt_s = now
                .duration_since(self.last_frame_instant)
                .as_secs_f64()
                .clamp(0.001, 0.25);
            self.last_frame_instant = now;
            self.app.step_meters(&self.snapshot, dt_s);
        }

        self.popout_frame_count += 1;
        if self.popout_screenshot_mode && !self.screenshot_saved && self.popout_frame_count >= 5 {
            let out_path = self.screenshot_out.clone();
            self.popout_egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |image: Arc<egui::ColorImage>| {
                        if let Some(path) = &out_path {
                            save_color_image_png(&image, path);
                        }
                    }),
                ));
        }

        let Some(mut raw_input) = self
            .popout_egui_state
            .as_mut()
            .map(|st| st.take_egui_input(pop_win))
        else {
            return;
        };

        let pop_ctx = self.popout_egui_ctx.clone();
        let mut pop_dirty = false;
        let mut full_output = pop_ctx.run_ui(raw_input.take(), |ui| {
            pop_dirty = self.draw_popout_window_contents(ui, pop_win);
        });

        if let Some(st) = self.popout_egui_state.as_mut() {
            st.handle_platform_output_with_event_loop(
                pop_win,
                event_loop,
                full_output.platform_output,
            );
        }

        let mut screenshot_callbacks = Vec::new();
        for (vp_id, vp_output) in full_output.viewport_output {
            if vp_id == ViewportId::ROOT {
                for cmd in vp_output.commands {
                    if let egui::ViewportCommand::Screenshot(cb) = cmd {
                        screenshot_callbacks.push(cb);
                    }
                }
            }
        }

        let primitives = self
            .popout_egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        if let Some(pop_painter) = self.popout_painter.as_mut() {
            let _ = pop_painter.paint_and_update_textures(
                ViewportId::ROOT,
                full_output.pixels_per_point,
                [0.0, 0.0, 0.0, 0.0],
                &primitives,
                &mut full_output.textures_delta,
                screenshot_callbacks,
                pop_win,
            );
            if self.popout_screenshot_mode
                && !self.screenshot_saved
                && self.popout_frame_count >= 5
                && let Some(rs) = pop_painter.render_state()
            {
                let _ = rs.device.poll(wgpu::PollType::wait_indefinitely());
                self.screenshot_saved = true;
            }
        }

        if pop_dirty {
            self.mark_prefs_dirty();
        }
        self.sync_popout_window(event_loop);
    }

    fn draw_popout_window_contents(&mut self, ui: &mut egui::Ui, pop_win: &Arc<Window>) -> bool {
        let mut dirty = false;
        let accent = self.active_accent_color32();
        let pop: ResolvedPopoutView = self
            .app
            .theme
            .resolve_popout(self.popout_hovered, self.gaming_mode.active);

        let alpha = pop.effective_opacity;
        let apply_alpha = |rgba: [f32; 4]| -> Color32 {
            srgb_rgba_to_color32([
                rgba[0],
                rgba[1],
                rgba[2],
                (rgba[3] * alpha).clamp(0.15, 1.0),
            ])
        };
        // The popout paints directly over the wallpaper, so it honors the luminance floor too.
        let opacity_floor = f32::from(quantize_opacity_floor(
            self.app.theme.luminance_analyzer.current_opacity_floor,
        )) / 255.0;
        let win_alpha = if alpha >= 0.70 {
            (pop.window_bg_rgba[3].max(0.95) * alpha.max(0.94)).clamp(0.88, 1.0)
        } else {
            (pop.window_bg_rgba[3] * alpha).clamp(0.35, 1.0)
        }
        .max(opacity_floor);
        let win_bg = srgb_rgba_to_color32([
            pop.window_bg_rgba[0],
            pop.window_bg_rgba[1],
            pop.window_bg_rgba[2],
            win_alpha,
        ]);
        let win_stroke = apply_alpha(pop.window_stroke_rgba);
        let tile_bg = apply_alpha(pop.tile_bg_rgba);
        let tile_stroke = apply_alpha(pop.tile_stroke_rgba);
        let title_ink = apply_alpha(pop.title_ink_rgba);
        let primary_ink = apply_alpha(pop.primary_ink_rgba);
        let secondary_ink = apply_alpha(pop.secondary_ink_rgba);

        let pop_is_dark =
            pop.window_bg_rgba[0] + pop.window_bg_rgba[1] + pop.window_bg_rgba[2] < 1.5;
        let pop_control_fill = stepped_control_fill(tile_bg, pop_is_dark);
        let mut visuals = if pop_is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = win_bg;
        visuals.window_fill = win_bg;
        visuals.extreme_bg_color = tile_bg;
        visuals.faint_bg_color = tile_bg;
        visuals.widgets.noninteractive.bg_fill = tile_bg;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, primary_ink);
        visuals.widgets.inactive.bg_fill = pop_control_fill;
        visuals.widgets.inactive.weak_bg_fill = pop_control_fill;
        visuals.slider_trailing_fill = true;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, primary_ink);
        visuals.widgets.hovered.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.widgets.active.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 110);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.selection.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 96);
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        ui.ctx().set_visuals(visuals);

        let net_mbps = sum_measured_metrics(
            self.snapshot
                .networks
                .iter()
                .flat_map(|n| [&n.rx_bytes_per_sec, &n.tx_bytes_per_sec]),
        )
        .map(|b| b * 8.0 / 1_000_000.0);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let bg_drag_resp = ui.interact(
                    ui.max_rect(),
                    ui.make_persistent_id("popout_bg_drag"),
                    egui::Sense::drag(),
                );
                let mut header_drag_resp: Option<egui::Response> = None;

                egui::Frame::new()
                    .fill(win_bg)
                    .stroke(Stroke::new(1.5, win_stroke))
                    .corner_radius(CornerRadius::same(pop.corner_radius.clamp(0.0, 20.0) as u8))
                    .inner_margin(egui::Margin::same(SPACE_SM as i8))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());

                        // Skin Header Bar + Close / Dock button
                        egui::Frame::new()
                            .fill(apply_alpha(pop.header_bg_rgba))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let hdr = ui.add(
                                        egui::Label::new(
                                            RichText::new(pop.skin_name.as_str())
                                                .font(FontId::new(
                                                    11.0,
                                                    FontFamily::Name("michroma".into()),
                                                ))
                                                .color(title_ink),
                                        )
                                        .sense(egui::Sense::drag()),
                                    );
                                    header_drag_resp = Some(hdr);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("Close / Dock")
                                                .on_hover_text(
                                                    "Close floating desktop mini-monitor",
                                                )
                                                .clicked()
                                            {
                                                self.show_popout_overlay = false;
                                                self.app.theme.popout_mode = PopoutMode::Off;
                                                dirty = true;
                                            }
                                            if ui
                                                .selectable_label(
                                                    self.popout_settings_open,
                                                    RichText::new("Options")
                                                        .font(FontId::proportional(TEXT_CAPTION)),
                                                )
                                                .on_hover_text(
                                                    "Show or hide popout skin, window level, and opacity options",
                                                )
                                                .clicked()
                                            {
                                                self.popout_settings_open =
                                                    !self.popout_settings_open;
                                            }
                                        },
                                    );
                                });
                            });

                        ui.add_space(SPACE_XS);

                        if self.popout_settings_open {
                            // Skin Selector Pills
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = SPACE_XS;
                                for (skin_id, short_lbl) in [
                                    ("com.nexus.console", "Console"),
                                    ("com.nexus.traces", "Traces"),
                                    ("winamp", "Winamp"),
                                    ("mediaPlayer", "WMP"),
                                    ("com.nexus.wintaskman", "Win2000"),
                                ] {
                                    let is_cur = self.app.theme.active_skin_id.as_str() == skin_id;
                                    if ui
                                        .selectable_label(
                                            is_cur,
                                            RichText::new(short_lbl)
                                                .font(FontId::proportional(TEXT_CAPTION)),
                                        )
                                        .clicked()
                                    {
                                        self.app.theme.active_skin_id = CompactString::from(skin_id);
                                        dirty = true;
                                    }
                                }
                            });

                            // Window Level Pills
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = SPACE_XS;
                                for (pm, lbl) in [
                                    (PopoutMode::TopMost, "TopMost"),
                                    (PopoutMode::Normal, "Normal"),
                                    (PopoutMode::Desktop, "Desktop"),
                                ] {
                                    if ui
                                        .selectable_label(
                                            self.app.theme.popout_mode == pm,
                                            RichText::new(lbl)
                                                .font(FontId::proportional(TEXT_CAPTION)),
                                        )
                                        .clicked()
                                    {
                                        self.app.theme.popout_mode = pm;
                                        dirty = true;
                                    }
                                }
                            });

                            // Opacity Slider + Hover=100%
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Opacity")
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(secondary_ink),
                                );
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.app.theme.popout_opacity,
                                            0.20..=1.0,
                                        )
                                        .show_value(false),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                }
                                if ui
                                    .checkbox(
                                        &mut self.app.theme.popout_opaque_on_hover,
                                        RichText::new("Hover=100%")
                                            .font(FontId::proportional(TEXT_CAPTION)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                }
                            });

                            ui.add_space(SPACE_XS);
                        }

                        // .nexusskin Quadrants Grid with VFD digital readouts
                        let cols = (pop.columns as usize).clamp(1, 2);
                        egui::ScrollArea::vertical()
                            .id_salt("popout_quadrants_scroll")
                            .show(ui, |ui| {
                                ui.columns(cols, |columns| {
                                    for (idx, q) in pop.quadrants.iter().enumerate() {
                                        let col_ui = &mut columns[idx % cols];
                                        let (val_str, norm_opt) = match q.as_str() {
                                            "cpu" => (
                                                self.snapshot
                                                    .system
                                                    .cpu_percent
                                                    .format_with_unit(1, "%"),
                                                Some(self.app.cpu_meter.displayed_level),
                                            ),
                                            "memory" => (
                                                self.snapshot
                                                    .system
                                                    .mem_used_percent
                                                    .format_with_unit(1, "%"),
                                                Some(self.app.mem_meter.displayed_level),
                                            ),
                                            "gpu" => (
                                                self.snapshot
                                                    .system
                                                    .gpu_utilization_percent
                                                    .format_with_unit(1, "%"),
                                                Some(self.app.gpu_meter.displayed_level),
                                            ),
                                            "thermal" => {
                                                let m = &self
                                                    .snapshot
                                                    .hardware_telemetry
                                                    .thermals
                                                    .max_die_celsius;
                                                (m.format_with_unit(1, "C"), None)
                                            }
                                            "power" => {
                                                let m = &self
                                                    .snapshot
                                                    .hardware_telemetry
                                                    .soc_power
                                                    .package_watts;
                                                (m.format_with_unit(1, "W"), None)
                                            }
                                            "disk" => {
                                                let str_v =
                                                    self.snapshot.disks.first().map_or_else(
                                                        || "-".to_string(),
                                                        |d| {
                                                            d.root_used_percent
                                                                .format_with_unit(0, "%")
                                                        },
                                                    );
                                                (str_v, None)
                                            }
                                            "network" => {
                                                let str_v = net_mbps.map_or_else(
                                                    || "-".to_string(),
                                                    |m| {
                                                        if m < 1.0 {
                                                            format!("{:.0} Kbps", m * 1000.0)
                                                        } else {
                                                            format!("{m:.1} Mbps")
                                                        }
                                                    },
                                                );
                                                (str_v, None)
                                            }
                                            _ => ("-".to_string(), None),
                                        };
                                        let val_str = if val_str.eq_ignore_ascii_case("Unavailable")
                                        {
                                            "—".to_string()
                                        } else {
                                            val_str
                                        };
                                        let q_accent = pop
                                            .channel_colors
                                            .get(q)
                                            .and_then(|c| c.lit.as_deref().or(c.accent.as_deref()))
                                            .and_then(crate::theme::parse_hex_rgba)
                                            .map(apply_alpha)
                                            .unwrap_or(accent);
                                        egui::Frame::new()
                                            .fill(tile_bg)
                                            .stroke(Stroke::new(1.0, tile_stroke))
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(egui::Margin::symmetric(
                                                SPACE_SM as i8,
                                                SPACE_XS as i8,
                                            ))
                                            .show(col_ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(q.to_ascii_uppercase())
                                                                .font(FontId::new(
                                                                    9.0,
                                                                    FontFamily::Name(
                                                                        "michroma".into(),
                                                                    ),
                                                                ))
                                                                .color(primary_ink),
                                                        )
                                                        .truncate(),
                                                    );
                                                    let val_font_size = if val_str.len() > 6 {
                                                        11.0
                                                    } else {
                                                        12.5
                                                    };
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(val_str).font(
                                                                        FontId::new(
                                                                            val_font_size,
                                                                            FontFamily::Name(
                                                                                "led".into(),
                                                                            ),
                                                                        ),
                                                                    )
                                                                    .color(q_accent),
                                                                )
                                                                .wrap_mode(
                                                                    egui::TextWrapMode::Extend,
                                                                ),
                                                            );
                                                        },
                                                    );
                                                });
                                                if let Some(lvl) = norm_opt {
                                                    let (bar_r, _) = ui.allocate_exact_size(
                                                        Vec2::new(
                                                            ui.available_width().max(32.0),
                                                            5.0,
                                                        ),
                                                        egui::Sense::hover(),
                                                    );
                                                    let fill_w = bar_r.width()
                                                        * (lvl as f32).clamp(0.0, 1.0);
                                                    ui.painter().rect_filled(
                                                        bar_r,
                                                        CornerRadius::same(1),
                                                        apply_alpha(pop.ground_rgba),
                                                    );
                                                    ui.painter().rect_filled(
                                                        Rect::from_min_size(
                                                            bar_r.min,
                                                            Vec2::new(fill_w, 5.0),
                                                        ),
                                                        CornerRadius::same(1),
                                                        q_accent,
                                                    );
                                                }
                                            });
                                        col_ui.add_space(SPACE_XS);
                                    }
                                });
                            });
                    });

                let hdr_dragged = header_drag_resp
                    .is_some_and(|r| r.drag_started_by(egui::PointerButton::Primary));
                if hdr_dragged || bg_drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    let _ = pop_win.drag_window();
                }
            });

        dirty
    }

    fn draw_command_palette_modal(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let modal_id = egui::Id::unique("nexus_command_palette_modal");
        // Detect the first frame after opening: the modal was not shown on the previous frame.
        let frame_nr = ui.ctx().cumulative_frame_nr();
        let shown_key = modal_id.with("last_shown_frame");
        let just_opened = ui.ctx().data_mut(|d| {
            let prev = d.get_temp::<u64>(shown_key);
            d.insert_temp(shown_key, frame_nr);
            prev.is_none_or(|p| p.saturating_add(1) < frame_nr)
        });
        let modal = egui::Modal::new(modal_id)
            .backdrop_color(Color32::from_black_alpha(150))
            .area(
                egui::Modal::default_area(modal_id)
                    .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 72.0)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new("Command Palette (Cmd+K / Ctrl+K)").strong());
                ui.add_space(4.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.command_palette_query)
                        .hint_text("Type a destination or action...")
                        .desired_width(ui.available_width()),
                );
                if just_opened {
                    resp.request_focus();
                }
                ui.separator();
                let q = self.command_palette_query.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(250.0)
                    .show(ui, |ui| {
                        for nav in GuiView::ALL_SIDEBAR
                            .into_iter()
                            .chain(std::iter::once(GuiView::Dest(Destination::Settings)))
                        {
                            let label = format!("Go to: {}", nav.title());
                            if (q.is_empty() || label.to_ascii_lowercase().contains(&q))
                                && ui
                                    .selectable_label(false, RichText::new(label).color(accent))
                                    .clicked()
                            {
                                self.command_palette_open = false;
                                if nav == GuiView::Dest(Destination::Summary) {
                                    // "Go to: Dashboard" opens the Dashboard page, through
                                    // ConfirmLeave when another page is in Edit.
                                    self.request_open_page(crate::pages::model::PageId(
                                        crate::pages::store::DASHBOARD_PAGE_ID.to_string(),
                                    ));
                                } else {
                                    self.active_view = nav;
                                }
                                self.platform_cache.ensure_loaded_sync_for_view(nav);
                            }
                        }
                        let sleep_lbl = match HostPlatform::current() {
                            HostPlatform::MacOs => "Action: Toggle Prevent Sleep (caffeinate -di)",
                            HostPlatform::Windows => {
                                "Action: Toggle Prevent Sleep (SetThreadExecutionState)"
                            }
                            HostPlatform::Linux => "Action: Toggle Prevent Sleep (systemd-inhibit)",
                        };
                        let actions: [(&str, u8); 9] = [
                            ("Action: Toggle Gaming Mode", 0),
                            ("Action: Toggle Popout Mini-Monitor Window", 1),
                            ("Action: Toggle Edit Dashboard Page", 2),
                            (sleep_lbl, 3),
                            ("Action: Launch F12 Tempest Tunnel Screensaver", 4),
                            ("Action: Optimize Memory (dry run)", 5),
                            ("Action: Run Benchmark", 6),
                            ("Action: File Lock Finder", 7),
                            ("Action: Replay Welcome Tour", 8),
                        ];
                        let mut palette_pick: Option<u8> = None;
                        for (lbl, code) in actions {
                            if (q.is_empty() || lbl.to_ascii_lowercase().contains(&q))
                                && ui.selectable_label(false, lbl).clicked()
                            {
                                palette_pick = Some(code);
                                self.command_palette_open = false;
                            }
                        }
                        if let Some(code) = palette_pick {
                            self.palette_action(code);
                        }
                    });
            });
        // Escape (top modal, no popup open) or a backdrop click closes the palette.
        if modal.should_close() {
            self.command_palette_open = false;
        }
    }

    /// Ends the open edit gesture when its widget finished (drag release or focus loss).
    fn end_page_gesture_if(&mut self, r: &egui::Response) {
        if (r.drag_stopped() || r.lost_focus())
            && let Some(s) = self.page_editor.session_mut()
        {
            s.end_gesture();
        }
    }

    /// Right drawer of the page editor: the page settings or one tile. One drawer pattern for
    /// both (spec, "Configure Page"). Tile fields read face capabilities from the registry and
    /// never match on a face id.
    fn draw_page_drawer(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.page_drawer.clone() else {
            return;
        };
        let mut close = false;
        egui::Panel::right("nexus_page_edit_drawer")
            .default_size(340.0)
            .show(ui, |ui| {
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let heading = match &target {
                        PageDrawer::Page => "Configure Page",
                        PageDrawer::Tile(_) => "Configure Tile",
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(heading)
                                .font(FontId::proportional(15.0))
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("page_edit_drawer_scroll")
                        .show(ui, |ui| match &target {
                            PageDrawer::Page => self.draw_page_config_fields(ui),
                            PageDrawer::Tile(id) => {
                                if !self.draw_tile_config_fields(ui, id) {
                                    close = true;
                                }
                            }
                        });
                });
            });
        if close {
            self.page_drawer = None;
        }
    }

    /// Configure Page: title, icon, margin and load mode, all staged.
    fn draw_page_config_fields(&mut self, ui: &mut egui::Ui) {
        use crate::pages::model::{LoadMode, PageMargin};
        let Some(page) = self.page_editor.session().map(|s| s.current()) else {
            return;
        };
        let mut title = page.title.clone();
        let mut icon = page.icon.clone().unwrap_or_default();
        let (old_margin, old_load) = (page.margin, page.load);
        let (mut margin, mut load) = (old_margin, old_load);

        ui.label("Title");
        let r = ui.add(
            egui::TextEdit::singleline(&mut title)
                .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                .desired_width(f32::INFINITY),
        );
        if r.changed() {
            self.page_edit_mutate_coalesced(r.id, move |p| p.title = title);
        }
        self.end_page_gesture_if(&r);

        ui.label("Icon");
        let r = ui.add(
            egui::TextEdit::singleline(&mut icon)
                .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                .hint_text("gauge")
                .desired_width(f32::INFINITY),
        );
        if r.changed() {
            let v = icon.trim().to_string();
            self.page_edit_mutate_coalesced(r.id, move |p| {
                p.icon = (!v.is_empty()).then_some(v);
            });
        }
        self.end_page_gesture_if(&r);

        ui.add_space(SPACE_SM);
        egui::ComboBox::from_label("Margin")
            .selected_text(format!("{margin:?}"))
            .show_ui(ui, |ui| {
                for m in [PageMargin::None, PageMargin::Small, PageMargin::Large] {
                    ui.selectable_value(&mut margin, m, format!("{m:?}"));
                }
            });
        egui::ComboBox::from_label("Load")
            .selected_text(match load {
                LoadMode::OnStart => "On start",
                LoadMode::OnDemand => "On demand",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut load, LoadMode::OnDemand, "On demand");
                ui.selectable_value(&mut load, LoadMode::OnStart, "On start");
            });
        if margin != old_margin || load != old_load {
            self.page_edit_mutate(|p| {
                p.margin = margin;
                p.load = load;
            });
        }
    }

    /// The picker data for the tile drawer. Rebuilt only when the discovery signature changes
    /// or the drawer shows another tile; every other frame returns the cached `Arc`.
    fn picker_cache_for(&mut self, tile: &crate::pages::model::NodeId) -> Arc<PickerCache> {
        let sig = crate::pages::view::discovery_signature(&self.snapshot);
        if let Some(c) = &self.picker_cache
            && c.sig == sig
            && &c.tile == tile
        {
            return Arc::clone(c);
        }
        let discovered = SensorRegistry::discover(&self.snapshot);
        let mut kinds = HashMap::with_capacity(discovered.len());
        let entries: Vec<PickerEntry> = discovered
            .iter()
            .map(|d| {
                let path = d.path.as_path_string().to_string();
                let key = format!(
                    "{}\n{}",
                    d.label.to_ascii_lowercase(),
                    path.to_ascii_lowercase()
                );
                kinds.entry(path.clone()).or_insert(d.kind);
                PickerEntry {
                    path,
                    label: d.label.clone(),
                    kind: d.kind,
                    key,
                }
            })
            .collect();
        let cache = Arc::new(PickerCache {
            sig,
            tile: tile.clone(),
            entries,
            kinds,
        });
        self.picker_cache = Some(Arc::clone(&cache));
        cache
    }

    /// The tile drawer (spec, "Tile drawer", in order): title and Show title, display style,
    /// sensors, legend, range, columns, nested face, style options, update interval. Returns
    /// false when the tile no longer exists. Every change is staged.
    fn draw_tile_config_fields(
        &mut self,
        ui: &mut egui::Ui,
        id: &crate::pages::model::NodeId,
    ) -> bool {
        use crate::pages::edit::{fresh_ids, tile_mut};
        use crate::pages::editor_api::{BindingInfo, ignored_bindings, picker_accepts};
        use crate::pages::model::{
            BindingRole, ColumnsConfig, FaceId, RangeConfig, SensorBinding, SensorSelector,
        };
        use crate::pages::registry::{ColumnsCap, SensorsCap, StyleOption};

        let Some(tile) = self
            .page_editor
            .session()
            .and_then(|s| crate::pages::edit::tile(s.current(), id))
            .cloned()
        else {
            return false;
        };
        let tid = id.clone();
        let spec = self.face_registry.get(&tile.face.0).copied();

        // 1. Title and Show title.
        ui.label("Title");
        let mut title = tile.title.clone();
        let r = ui.add(
            egui::TextEdit::singleline(&mut title)
                .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                .desired_width(f32::INFINITY),
        );
        if r.changed() {
            let t_id = tid.clone();
            self.page_edit_mutate_coalesced(r.id, move |p| {
                if let Some(t) = tile_mut(p, &t_id) {
                    t.title = title;
                }
            });
        }
        self.end_page_gesture_if(&r);
        let mut show = tile.show_title;
        if ui.checkbox(&mut show, "Show title").changed() {
            self.page_edit_mutate(|p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.show_title = show;
                }
            });
        }

        // 2. Display style. A swap keeps bindings, colors and config.
        let mut face = tile.face.0.clone();
        egui::ComboBox::from_label("Display style")
            .selected_text(spec.map_or("Display style not available", |s| s.label))
            .show_ui(ui, |ui| {
                for s in self.face_registry.iter() {
                    ui.selectable_value(&mut face, s.id.to_string(), s.label);
                }
            });
        if face != tile.face.0 {
            self.page_edit_mutate(|p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.face = FaceId(face);
                }
            });
        }

        // 3. Sensors: one chip per binding. Bindings the style ignores stay, greyed.
        ui.add_space(SPACE_SM);
        ui.label(RichText::new("Sensors").strong());
        let picker = self.picker_cache_for(id);
        let kind_of = |path: &str| picker.kinds.get(path).copied();
        let infos: Vec<BindingInfo> = tile
            .bindings
            .iter()
            .map(|b| BindingInfo {
                role: b.role,
                kind: match &b.selector {
                    SensorSelector::Exact { path } => kind_of(path),
                    SensorSelector::Pattern { .. } => None,
                },
            })
            .collect();
        let ignored = spec.map_or_else(
            || (0..tile.bindings.len()).collect(),
            |s| ignored_bindings(&s.caps, &infos),
        );
        let mut remove_binding: Option<usize> = None;
        let mut recolor: Option<(usize, [u8; 3], egui::Id)> = None;
        let colors = spec.is_some_and(|s| matches!(s.caps.sensors, SensorsCap::Accepts { .. }));
        if tile.bindings.is_empty() {
            ui.label(RichText::new("No sensors").weak());
        }
        for (i, b) in tile.bindings.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if colors {
                    // The color sits on the binding, so a face swap never changes it. A
                    // pattern color covers every member without its own color.
                    let mut c = b.color.map_or([128, 128, 128], |c| [c.r, c.g, c.b]);
                    let r = ui.color_edit_button_srgb(&mut c);
                    if r.changed() {
                        recolor = Some((i, c, r.id));
                    }
                }
                let role = match b.role {
                    BindingRole::Primary => "",
                    BindingRole::Total => "Total: ",
                    BindingRole::LowPriority => "Low priority: ",
                };
                let text = match &b.selector {
                    SensorSelector::Exact { path } => b.label.clone().unwrap_or(path.clone()),
                    SensorSelector::Pattern { expr } => {
                        format!("{} (pattern)", b.label.as_deref().unwrap_or(expr))
                    }
                };
                let mut rt = RichText::new(format!("{role}{text}"));
                let is_ignored = ignored.contains(&i);
                if is_ignored {
                    rt = rt.weak();
                }
                ui.label(rt);
                if is_ignored {
                    ui.label(RichText::new("Not shown by this style").weak().small());
                }
                if ui.small_button("Remove").clicked() {
                    remove_binding = Some(i);
                }
            });
        }
        if let Some((i, [r, g, b], key)) = recolor {
            let t_id = tid.clone();
            self.page_edit_mutate_coalesced(key, move |p| {
                if let Some(t) = tile_mut(p, &t_id)
                    && let Some(binding) = t.bindings.get_mut(i)
                {
                    binding.color = Some(crate::pages::model::Rgb { r, g, b });
                }
            });
        }
        if let Some(i) = remove_binding {
            self.page_edit_mutate(|p| {
                if let Some(t) = tile_mut(p, &tid)
                    && i < t.bindings.len()
                {
                    t.bindings.remove(i);
                }
            });
        }

        // 4. Add sensor: role, search, kind filter from the face capabilities, custom pattern.
        let mut add: Option<(SensorSelector, BindingRole)> = None;
        if let Some(caps) = spec.map(|s| s.caps)
            && matches!(caps.sensors, SensorsCap::Accepts { .. })
        {
            if (self.picker_bind_target == BindingRole::Total && !caps.total)
                || (self.picker_bind_target == BindingRole::LowPriority && !caps.low_priority)
            {
                self.picker_bind_target = BindingRole::Primary;
            }
            ui.horizontal(|ui| {
                ui.label("Add as");
                ui.selectable_value(&mut self.picker_bind_target, BindingRole::Primary, "Sensor");
                if caps.total {
                    ui.selectable_value(&mut self.picker_bind_target, BindingRole::Total, "Total");
                }
                if caps.low_priority {
                    ui.selectable_value(
                        &mut self.picker_bind_target,
                        BindingRole::LowPriority,
                        "Low priority",
                    );
                }
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.picker_search)
                    .hint_text("Search sensors")
                    .desired_width(f32::INFINITY),
            );
            let q = self.picker_search.trim().to_ascii_lowercase();
            let role = self.picker_bind_target;
            egui::ScrollArea::vertical()
                .id_salt("page_drawer_picker")
                .max_height(180.0)
                .show(ui, |ui| {
                    for d in picker
                        .entries
                        .iter()
                        .filter(|d| picker_accepts(&caps, d.kind))
                        .filter(|d| q.is_empty() || d.key.contains(&q))
                        .take(200)
                    {
                        if ui
                            .selectable_label(false, format!("+ {}", d.label))
                            .on_hover_text(d.path.as_str())
                            .clicked()
                        {
                            add = Some((
                                SensorSelector::Exact {
                                    path: d.path.clone(),
                                },
                                role,
                            ));
                        }
                    }
                });
            ui.label("Custom pattern");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.picker_pattern)
                        .char_limit(crate::pages::store::MAX_PATH_CHARS)
                        .hint_text("network/*/rx_bps !network/lo*/*")
                        .desired_width(200.0),
                );
                let expr = self.picker_pattern.trim().to_string();
                let parsed = crate::pages::patterns::Pattern::parse(&expr);
                if ui
                    .add_enabled(parsed.is_ok(), egui::Button::new("Add"))
                    .clicked()
                {
                    add = Some((SensorSelector::Pattern { expr }, role));
                }
            });
        }
        if let Some((selector, role)) = add {
            self.page_edit_mutate(|p| {
                let Some(bid) = fresh_ids(p, 1).pop() else {
                    return;
                };
                if let Some(t) = tile_mut(p, &tid)
                    && t.bindings.len() < crate::pages::store::MAX_BINDINGS_PER_TILE
                {
                    if role == BindingRole::Total {
                        // One Total, as the legacy drawer did.
                        t.bindings.retain(|b| b.role != BindingRole::Total);
                    }
                    if !t
                        .bindings
                        .iter()
                        .any(|b| b.role == role && b.selector == selector)
                    {
                        t.bindings.push(SensorBinding {
                            id: bid,
                            selector,
                            role,
                            ..SensorBinding::default()
                        });
                    }
                }
            });
        }

        // 5. Generic option blocks, each shown only when the face declares it.
        let Some(spec) = spec else {
            return true;
        };
        let caps = spec.caps;
        let cfg = &tile.face_config;
        if caps.legend {
            let mut legend = cfg.legend.unwrap_or(false);
            if ui.checkbox(&mut legend, "Show legend").changed() {
                self.page_edit_mutate(|p| {
                    if let Some(t) = tile_mut(p, &tid) {
                        t.face_config.legend = Some(legend);
                    }
                });
            }
        }
        if caps.range {
            let mut range = cfg.range.unwrap_or(RangeConfig {
                auto: true,
                from: 0.0,
                to: 100.0,
            });
            let before = range;
            ui.checkbox(&mut range.auto, "Automatic range");
            let mut gesture: Option<egui::Response> = None;
            if !range.auto {
                ui.horizontal(|ui| {
                    ui.label("From");
                    let a = ui.add(egui::DragValue::new(&mut range.from).speed(1.0));
                    ui.label("To");
                    let b = ui.add(egui::DragValue::new(&mut range.to).speed(1.0));
                    gesture = Some(if a.changed() || a.drag_stopped() || a.lost_focus() {
                        a
                    } else {
                        b
                    });
                });
            }
            if !range.auto {
                // From stays below To: the edited field gives way, so a Save never fails on
                // the range.
                if range.from >= range.to {
                    if range.to == before.to {
                        range.from = range.to - 1.0;
                    } else {
                        range.to = range.from + 1.0;
                    }
                }
            }
            if range != before {
                if range.auto != before.auto {
                    self.page_edit_mutate(|p| {
                        if let Some(t) = tile_mut(p, &tid) {
                            t.face_config.range = Some(range);
                        }
                    });
                } else if let Some(r) = &gesture {
                    let t_id = tid.clone();
                    self.page_edit_mutate_coalesced(r.id, move |p| {
                        if let Some(t) = tile_mut(p, &t_id) {
                            t.face_config.range = Some(range);
                        }
                    });
                }
            }
            if let Some(r) = &gesture {
                self.end_page_gesture_if(r);
            }
        }
        if caps.columns == ColumnsCap::Count {
            let mut n = match &cfg.columns {
                Some(ColumnsConfig::Count { n }) => *n,
                _ => 0,
            };
            let before = n;
            let r = ui
                .horizontal(|ui| {
                    ui.label("Columns (0 = auto)");
                    ui.add(egui::DragValue::new(&mut n).range(0..=12))
                })
                .inner;
            if n != before {
                self.page_edit_mutate_coalesced(r.id, |p| {
                    if let Some(t) = tile_mut(p, &tid) {
                        t.face_config.columns = Some(ColumnsConfig::Count { n });
                    }
                });
            }
            self.end_page_gesture_if(&r);
        }
        if caps.nests {
            let current = cfg.nested_face.clone().map(|f| f.0).unwrap_or_default();
            let mut nested = current.clone();
            let label = self
                .face_registry
                .get(&nested)
                .map_or("Default", |s| s.label);
            egui::ComboBox::from_label("Nested style")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for s in crate::pages::editor_api::nestable_faces(&self.face_registry) {
                        ui.selectable_value(&mut nested, s.id.to_string(), s.label);
                    }
                });
            if nested != current {
                self.page_edit_mutate(|p| {
                    if let Some(t) = tile_mut(p, &tid) {
                        t.face_config.nested_face = Some(FaceId(nested));
                    }
                });
            }
        }
        for opt in spec.style_options {
            let key = opt.key();
            let value = cfg.style.get(key);
            match *opt {
                StyleOption::Toggle { label, default, .. } => {
                    let mut v = value
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(default);
                    if ui.checkbox(&mut v, label).changed() {
                        self.page_edit_mutate(|p| {
                            if let Some(t) = tile_mut(p, &tid) {
                                t.face_config.style.insert(key.to_string(), v.into());
                            }
                        });
                    }
                }
                StyleOption::Choice { label, values, .. } => {
                    let cur = value
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_else(|| values.first().copied().unwrap_or(""))
                        .to_string();
                    let mut v = cur.clone();
                    egui::ComboBox::from_label(label)
                        .selected_text(v.clone())
                        .show_ui(ui, |ui| {
                            for choice in values {
                                ui.selectable_value(&mut v, (*choice).to_string(), *choice);
                            }
                        });
                    if v != cur {
                        self.page_edit_mutate(|p| {
                            if let Some(t) = tile_mut(p, &tid) {
                                t.face_config.style.insert(key.to_string(), v.into());
                            }
                        });
                    }
                }
                StyleOption::Slider {
                    label, min, max, ..
                } => {
                    let cur = value
                        .and_then(serde_json::Value::as_f64)
                        .map_or(min, |f| f as f32);
                    let mut v = cur;
                    let r = ui.add(egui::Slider::new(&mut v, min..=max).text(label));
                    if (v - cur).abs() > f32::EPSILON {
                        self.page_edit_mutate_coalesced(r.id, |p| {
                            if let Some(t) = tile_mut(p, &tid) {
                                t.face_config.style.insert(key.to_string(), v.into());
                            }
                        });
                    }
                    self.end_page_gesture_if(&r);
                }
            }
        }

        // 6. Update interval.
        let mut ms = tile.min_update_ms;
        ui.label("Update interval (ms, 0 = every sample)");
        let r = ui.add(
            egui::Slider::new(&mut ms, 0..=crate::pages::migrate::MAX_MIN_UPDATE_MS).step_by(100.0),
        );
        if ms != tile.min_update_ms {
            self.page_edit_mutate_coalesced(r.id, |p| {
                if let Some(t) = tile_mut(p, &tid) {
                    t.min_update_ms = ms;
                }
            });
        }
        self.end_page_gesture_if(&r);

        ui.add_space(SPACE_SM);
        ui.separator();
        if ui.button("Remove tile").clicked() {
            self.page_edit_mutate(|p| crate::pages::edit::remove_tile(p, &tid));
            return false;
        }
        true
    }

    fn draw_summary_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        if self.screenshot_out.is_some() {
            let r = ui.max_rect();
            self.layout_probe = format!(
                "density={:?} page_margin_px={} content_rect=[{:.0},{:.0} {:.0}x{:.0}] (points)",
                self.app.theme.density,
                self.app.theme.density.page_margin(self.page_view.margin),
                r.min.x,
                r.min.y,
                r.width(),
                r.height()
            );
        }
        let popout = self.app.theme.resolve_popout(true, self.gaming_mode.active);
        let positional =
            popout.positional_palette || self.app.theme.display_mode == DisplayMode::Color;

        if self.platform_cache.volumes.is_empty() {
            self.platform_cache.volumes = collect_mounted_volumes();
        }

        // View Header + Right-Aligned Mode Switcher Pill Bar
        let is_dashboard = self.active_page_is_dashboard();
        let page_title = self
            .page_library
            .entries()
            .into_iter()
            .find(|e| e.id == self.active_page)
            .map_or_else(|| "Dashboard".to_string(), |e| e.title);
        let mut menu_action: Option<PageMenuAction> = None;
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                let dash_sub = if !is_dashboard {
                    "Your page. Use Edit to add rows and tiles."
                } else if cfg!(target_os = "macos") {
                    "Real-time overview of your Mac's health, processor load, memory pressure, and active applications."
                } else if cfg!(target_os = "linux") {
                    "Real-time overview of your Linux host's health, processor load, memory pressure, and active processes."
                } else {
                    "Real-time overview of your Windows system's health, processor load, memory pressure, and active processes."
                };
                hig_view_header(ui, &page_title, dash_sub, accent);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                ui.menu_button("Page actions", |ui| {
                    let id = self.active_page.clone();
                    menu_action = self.page_actions_menu(ui, &id, true);
                })
                .response
                .on_hover_text("Add, rename, reorder, and manage pages");
                let editing = self.page_editor.is_editing();
                if ui
                    .selectable_label(editing, "Edit")
                    .on_hover_text("Add, reorder, remove, or configure the Pro telemetry tiles")
                    .clicked()
                {
                    self.toggle_page_edit();
                }
            });
        });
        if let Some(action) = menu_action {
            self.apply_page_menu_action(action);
        }
        if let Some(err) = self.page_action_error.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, err);
                if ui.small_button("Dismiss").clicked() {
                    self.page_action_error = None;
                }
            });
        }
        if self.page_editor.is_editing() {
            self.draw_page_edit_toolbar(ui, accent);
        }

        // Default Dashboard renders Concept A or B for the workspace layout. Edit mode
        // (and every non-dashboard page) uses the page model path below unchanged.
        if is_dashboard && !self.page_editor.is_editing() && !self.dashboard_uses_custom_tiles {
            self.draw_dashboard_concept(ui, accent);
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("dashboard_main_scroll")
            .max_height((ui.available_height() - 4.0).max(200.0))
            .show(ui, |ui| {
                // The whole Dashboard is the page (PR 6): the builtin.dashboard template rows
                // (meters, health, overview cards, top processes), then the Pro rows.
                self.draw_dashboard_page(ui, positional, accent);
            });
    }

    fn navigate_to_perf_subtab(&mut self, subtab: PerfSubTab) {
        self.perf_subtab = subtab;
        self.scroll_to_perf_subtab = true;
        self.active_view = GuiView::Dest(Destination::Performance);
    }

    fn jump_to_process_pid(&mut self, key: ProcessKey) {
        self.selected_pid = Some(key.pid);
        self.scroll_to_selected_pid = true;
        self.app.process_table.search_query.clear();
        self.app.process_table.show_filter = crate::table_header::ShowFilter::All;
        self.app
            .process_table
            .ensure_pid_visible_in_tree(&self.snapshot, key.pid);
        self.app.process_table.selected_key = Some(key);
        self.app.process_table.selection.click(
            &key,
            crate::selection::ClickMods::default(),
            &[key],
        );
        self.page_drawer = None;
        self.active_view = GuiView::Dest(Destination::Processes);
    }

    /// Default Dashboard body (Concept A / B by `theme.workspace_layout`). Gathers the
    /// inputs, runs the headless-testable free function, and applies its single action.
    fn draw_dashboard_concept(&mut self, ui: &mut egui::Ui, accent: Color32) {
        use dashboard_concepts::{DashAction, DashInputs, draw_dashboard_concept};
        let snap = Arc::clone(&self.snapshot);
        let at = snap.sampled_at_ns;
        if self.top_cpu_cache.as_ref().is_none_or(|(t, _, _)| *t != at) {
            let top = top_cpu_indices(&snap.processes, 5);
            let mut buf = [0usize; 5];
            let cnt = top.len().min(5);
            buf[..cnt].copy_from_slice(&top[..cnt]);
            self.top_cpu_cache = Some((at, buf, cnt));
        }
        let (_, cpu_buf, cpu_cnt) = self.top_cpu_cache.unwrap_or((at, [0; 5], 0));
        let mut top_mem: Vec<usize> = (0..snap.processes.len())
            .filter(|&i| measured_opt(&snap.processes[i].phys_footprint_bytes).is_some())
            .collect();
        top_mem.sort_by(|&a, &b| {
            let ma = measured_zero(&snap.processes[a].phys_footprint_bytes);
            let mb = measured_zero(&snap.processes[b].phys_footprint_bytes);
            mb.partial_cmp(&ma).unwrap_or(std::cmp::Ordering::Equal)
        });
        top_mem.truncate(5);
        // Root volume from the platform cache, else the snapshot's root disk. No guess.
        let volume = self
            .platform_cache
            .volumes
            .iter()
            .find(|v| v.mount_point == "/")
            .or_else(|| self.platform_cache.volumes.first())
            .and_then(|v| measured_opt(&v.total_bytes).zip(measured_opt(&v.available_bytes)))
            .or_else(|| {
                snap.disks.iter().find_map(|d| {
                    measured_opt(&d.root_total_bytes).zip(measured_opt(&d.root_available_bytes))
                })
            });
        let tokens = self.style_tokens;
        let theme = &self.app.theme;
        let inputs = DashInputs {
            snap: &snap,
            cpu_history: &self.app.cpu_history,
            mem_history: &self.perf_mem_history,
            layout: theme.workspace_layout,
            spec: theme.ui_style.spec(),
            tokens: &tokens,
            instrument: theme.effective_instrument_style(),
            instrument_override: theme.instrument_style_override,
            reduced_motion: crate::theme::os_prefers_reduced_motion(),
            accent,
            top_cpu: &cpu_buf[..cpu_cnt],
            top_mem: &top_mem,
            volume,
            on_battery: crate::theme::os_on_battery_power(),
            npu_label: PerfSubTab::Npu.label(),
        };
        let action = draw_dashboard_concept(ui, &inputs);
        match action {
            Some(DashAction::Open(target)) => {
                let (_, subtab) = summary_tile_route(target);
                self.navigate_to_perf_subtab(subtab);
            }
            Some(DashAction::Inspect(key)) => {
                self.selected_pid = Some(key.pid);
                self.app.process_table.selected_key = Some(key);
                self.app.process_table.selection.click(
                    &key,
                    crate::selection::ClickMods::default(),
                    &[key],
                );
                self.app.process_table.inspector_open = true;
                self.page_drawer = None;
            }
            Some(DashAction::JumpToProcess(key)) => self.jump_to_process_pid(key),
            Some(DashAction::OpenProcesses) => {
                self.active_view = GuiView::Dest(Destination::Processes);
            }
            Some(DashAction::SetInstrument(o)) => {
                self.app.theme.instrument_style_override = o;
                self.app.theme.sync_instrument_style();
                self.mark_prefs_dirty();
            }
            None => {}
        }
    }

    /// The plain-language host summary beside the health gauge (`gauge` caption
    /// `hostSummary`). Moved from the hand-drawn Dashboard hero card.
    fn draw_host_summary(&mut self, ui: &mut egui::Ui) {
        let snap = Arc::clone(&self.snapshot);
        let health = self.health_report();
        let sp = &snap.hardware_telemetry.soc_power;
        let th = &snap.hardware_telemetry.thermals;
        let cpu_pct = measured_opt(&snap.system.cpu_percent);
        let mem_pct = measured_opt(&snap.system.mem_used_percent);
        let die_c = measured_opt(&th.max_die_celsius);
        let pkg_w = measured_opt(&sp.package_watts);
        let warn_lvl = measured_opt(&th.warning_level).unwrap_or(0.0);
        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width());
                            let host_noun = if cfg!(target_os = "macos") {
                                "Mac"
                            } else if cfg!(target_os = "linux") {
                                "Linux host"
                            } else {
                                "Windows system"
                            };
                            let headline_col = health_level_hig_color(ui, health.overall_level);
                            let headline = match health.overall_level {
                                HealthLevel::Excellent | HealthLevel::Good => {
                                    format!("Your {host_noun} is running smoothly.")
                                }
                                HealthLevel::Fair => {
                                    format!("Your {host_noun} is under moderate load.")
                                }
                                HealthLevel::Poor | HealthLevel::Critical => {
                                    "High resource pressure detected.".to_string()
                                }
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(headline)
                                        .font(FontId::proportional(TEXT_TITLE))
                                        .strong()
                                        .color(ui.visuals().strong_text_color()),
                                );
                                hig_status_pill(
                                    ui,
                                    health.overall_level.as_str(),
                                    headline_col,
                                );
                            });

                            if let Some(hw) = self.platform_cache.hardware.as_deref() {
                                let up_text = SensorPath::new("os", "system", "uptime")
                                    .resolve_value_with_hw(&self.snapshot, Some(hw))
                                    .map(|v| v.format_display(""))
                                    .unwrap_or_else(|| "n/a".to_string());
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({}) · {} {} · Host: {} · Uptime: {}",
                                        hw.chip_model,
                                        hw.architecture,
                                        hw.os_name,
                                        hw.os_version,
                                        hw.hostname,
                                        up_text
                                    ))
                                    .font(FontId::proportional(TEXT_BODY))
                                    .color(ui.visuals().weak_text_color()),
                                );
                            }
                            ui.add_space(SPACE_XS);

                            let cpu_desc = match cpu_pct {
                                Some(c) if c < 35.0 => format!("light ({c:.1}%)"),
                                Some(c) if c < 75.0 => format!("moderate ({c:.1}%)"),
                                Some(c) => format!("heavy ({c:.1}%)"),
                                None => "unavailable".to_string(),
                            };
                            let swap_used_str = format_metric_bytes(&self.snapshot.system.swap_used_bytes);
                            let mem_desc = match mem_pct {
                                Some(m) if m < 75.0 => {
                                    format!("normal ({m:.1}% used, {swap_used_str} swap)")
                                }
                                Some(m) if m < 88.0 => {
                                    format!("elevated ({m:.1}% used, {swap_used_str} swap)")
                                }
                                Some(m) => format!("high ({m:.1}% used, {swap_used_str} swap)"),
                                None => "unavailable".to_string(),
                            };
                            let temp_desc = match die_c {
                                Some(t) if t < 65.0 => format!("cool ({t:.1} C)"),
                                Some(t) if t <= 85.0 => format!("warm ({t:.1} C)"),
                                Some(t) => format!("hot ({t:.1} C)"),
                                None => "unavailable".to_string(),
                            };
                            let core_summary = if self.snapshot.system.perf_levels.len() > 2 {
                                format!(
                                    "{} cores",
                                    format_perf_levels(&self.snapshot.system.perf_levels)
                                )
                            } else {
                                let p_cnt = self.snapshot.system.performance_core_count;
                                let e_cnt = self.snapshot.system.efficiency_core_count;
                                format!("{p_cnt} Performance and {e_cnt} Efficiency cores")
                            };
                            let proc_cnt = self.snapshot.processes.len();
                            let pwr_str = pkg_w.map_or_else(
                                || "unavailable".to_string(),
                                |w| format!("{w:.1} W"),
                            );
                            let throttle_str = if warn_lvl > 0.0 || die_c.is_some_and(|t| t > 95.0) {
                                "with thermal throttling pressure active."
                            } else {
                                "with no thermal throttling."
                            };

                            let summary_prose = format!(
                                "Processor load is {cpu_desc}, memory pressure is {mem_desc}, and silicon temperatures are {temp_desc}. {proc_cnt} processes are active across {core_summary}. Power draw is {pwr_str} {throttle_str}"
                            );
                            ui.label(
                                RichText::new(summary_prose)
                                    .font(FontId::proportional(TEXT_BODY))
                                    .color(ui.visuals().text_color()),
                            );
        });
    }

    /// One Dashboard overview card (`overview` face). Moved from the hand-drawn pillars; the
    /// card draws its own frame and header.
    fn draw_overview_card(
        &mut self,
        ui: &mut egui::Ui,
        topic: crate::pages::view::OverviewTopic,
        accent: Color32,
    ) {
        use crate::pages::view::OverviewTopic;
        let snap = Arc::clone(&self.snapshot);
        let sp = &snap.hardware_telemetry.soc_power;
        let th = &snap.hardware_telemetry.thermals;
        let mem_pct = measured_opt(&snap.system.mem_used_percent);
        let gpu_pct = measured_opt(&snap.system.gpu_utilization_percent);
        let die_c = measured_opt(&th.max_die_celsius);
        let pkg_w = measured_opt(&sp.package_watts);
        match topic {
            OverviewTopic::Cpu => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Processor (CPU & Clusters)")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::Performance);
                            }
                        });
                    });
                    ui.label(
                            RichText::new("Total, user-space, and kernel utilization across Performance and Efficiency cores.")
                                .font(FontId::proportional(TEXT_BODY))
                                .color(ui.visuals().weak_text_color()),
                        );
                    ui.add_space(SPACE_SM);
                    let p_user = self
                        .perf_cpu_user_history
                        .samples
                        .back()
                        .and_then(|s| s.value);
                    let p_sys = self
                        .perf_cpu_sys_history
                        .samples
                        .back()
                        .and_then(|s| s.value);
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Total: {}",
                                self.snapshot.system.cpu_percent.format_with_unit(1, "%")
                            ),
                            accent,
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "User: {}",
                                p_user.map_or_else(|| "n/a".to_string(), |v| format!("{v:.1}%"))
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "System: {}",
                                p_sys.map_or_else(|| "n/a".to_string(), |v| format!("{v:.1}%"))
                            ),
                            hig_red(ui),
                        );
                    });
                    ui.add_space(SPACE_XS);
                    let series = [
                        ("Total CPU", accent, &self.app.cpu_history),
                        ("User", hig_blue(ui), &self.perf_cpu_user_history),
                        ("System", hig_red(ui), &self.perf_cpu_sys_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &series,
                        accent,
                        76.0,
                        false,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        false,
                        0.0,
                        100.0,
                        "%",
                    );
                    ui.add_space(SPACE_XS);
                    let p_mhz_part = measured_opt(&sp.p_cluster_mhz)
                        .map_or_else(String::new, |m| format!(" ({m:.0} MHz)"));
                    let e_mhz_part = measured_opt(&sp.e_cluster_mhz)
                        .map_or_else(String::new, |m| format!(" ({m:.0} MHz)"));
                    ui.label(
                        RichText::new(format!(
                            "P-Cluster Active Residency {}{} · E-Cluster Active Residency {}{} · 1m load {}",
                            sp.p_cluster_active_residency_percent
                                .format_with_unit(1, "%"),
                            p_mhz_part,
                            sp.e_cluster_active_residency_percent
                                .format_with_unit(1, "%"),
                            e_mhz_part,
                            self.snapshot.system.load_avg_1m.format_with_unit(2, "")
                        ))
                        .font(FontId::proportional(TEXT_BODY))
                        .color(ui.visuals().weak_text_color()),
                    );
                });
            }
            OverviewTopic::Memory => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Memory (RAM Composition)")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::Performance);
                            }
                        });
                    });
                    ui.label(
                            RichText::new("Physical memory allocation across apps, kernel wired pages, compression, and free headroom.")
                                .font(FontId::proportional(TEXT_BODY))
                                .color(ui.visuals().weak_text_color()),
                        );
                    ui.add_space(SPACE_SM);

                    let total_b = measured_zero(&self.snapshot.system.mem_total_bytes).max(1.0);
                    let active_b = measured_zero(&self.snapshot.system.mem_active_bytes);
                    let wired_b = measured_zero(&self.snapshot.system.mem_wired_bytes);
                    let comp_b = measured_zero(&self.snapshot.system.mem_compressed_bytes);
                    let cached_free_b = measured_zero(&self.snapshot.system.mem_cached_files_bytes)
                        + measured_zero(&self.snapshot.system.mem_free_bytes);
                    let (pres_lbl, pres_col) = match mem_pct {
                        Some(m) if m > 88.0 => ("High Pressure", hig_red(ui)),
                        Some(m) if m >= 75.0 => ("Moderate Pressure", hig_amber(ui)),
                        _ => ("Normal Pressure", hig_green(ui)),
                    };
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, pres_lbl, pres_col);
                        ui.label(format!(
                            "{} / {} used · Swap: {}",
                            format_metric_bytes(&self.snapshot.system.mem_used_bytes),
                            format_bytes(total_b as u64),
                            format_metric_bytes(&self.snapshot.system.swap_used_bytes),
                        ));
                    });
                    ui.add_space(SPACE_XS);
                    let mem_segs = [
                        ("App Memory", active_b, hig_blue(ui)),
                        ("Wired System", wired_b, hig_amber(ui)),
                        ("Compressed", comp_b, hig_purple(ui)),
                        ("Cached / Free", cached_free_b, hig_green(ui)),
                    ];
                    draw_stacked_bar(ui, ui.available_width(), 14.0, 4, &mem_segs, total_b);
                    ui.add_space(SPACE_XS);
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, bytes, col) in mem_segs {
                            draw_legend_item(
                                ui,
                                col,
                                &format!("{lbl}: {}", format_bytes(bytes as u64)),
                                FontId::proportional(TEXT_BODY),
                            );
                        }
                    });
                    ui.add_space(SPACE_XS);
                    let mem_series = [("Memory %", hig_blue(ui), &self.perf_mem_history)];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &mem_series,
                        accent,
                        76.0,
                        false,
                        40,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        false,
                        0.0,
                        100.0,
                        "%",
                    );
                });
            }
            OverviewTopic::Gpu => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Graphics & Silicon Power")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::AppleSilicon);
                            }
                        });
                    });
                    let gpu_sub = if HostPlatform::current().is_macos() {
                        "Apple GPU activity, package power draw, and max die thermal state."
                            .to_string()
                    } else if !self.snapshot.system.gpu_model.is_empty()
                        && !self
                            .snapshot
                            .system
                            .gpu_model
                            .eq_ignore_ascii_case("unknown")
                    {
                        format!(
                            "{} activity, board power draw, and GPU/CPU thermal state.",
                            self.snapshot.system.gpu_model
                        )
                    } else {
                        "Dedicated & integrated GPU activity, board power draw, and thermal state."
                            .to_string()
                    };
                    ui.label(
                        RichText::new(gpu_sub)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        let (temp_lbl, temp_col) = match die_c {
                            Some(t) if t > 85.0 => (format!("Hot · {t:.1} C"), hig_red(ui)),
                            Some(t) if t >= 65.0 => (format!("Warm · {t:.1} C"), hig_amber(ui)),
                            Some(t) => (format!("Cool · {t:.1} C"), hig_green(ui)),
                            None => ("Temp Unavailable".to_string(), hig_gray(ui)),
                        };
                        hig_status_pill(ui, &temp_lbl, temp_col);
                        hig_status_pill(
                            ui,
                            &format!("Package: {}", sp.package_watts.format_with_unit(1, "W")),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "GPU: {}",
                                self.snapshot
                                    .system
                                    .gpu_utilization_percent
                                    .format_with_unit(1, "%")
                            ),
                            hig_green(ui),
                        );
                    });
                    ui.add_space(SPACE_XS);
                    let gfx_series = [
                        ("GPU %", hig_green(ui), "%", &self.perf_gpu_history),
                        (
                            "Package W",
                            hig_amber(ui),
                            " W",
                            &self.perf_pkg_watts_history,
                        ),
                    ];
                    draw_multi_series_history_canvas_with_units(
                        ui,
                        "",
                        &gfx_series,
                        accent,
                        76.0,
                        false,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                    ui.add_space(SPACE_XS);
                    let gpu_explain = match (gpu_pct, pkg_w) {
                        (Some(g), Some(w)) => format!(
                            "{} is at {g:.1}% utilization while drawing {w:.1} W.",
                            self.snapshot.system.gpu_model
                        ),
                        _ => format!(
                            "Live telemetry for {} and {} power rails.",
                            self.snapshot.system.gpu_model,
                            if HostPlatform::current().is_macos() {
                                "Apple Silicon"
                            } else {
                                "processor & GPU"
                            }
                        ),
                    };
                    ui.label(
                        RichText::new(gpu_explain)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            }
            OverviewTopic::StorageNetwork => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Storage & Network")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::DiskSpace);
                            }
                        });
                    });
                    ui.label(
                        RichText::new("Root volume capacity and live disk and network throughput.")
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(SPACE_SM);

                    let (vol_total_b, vol_used_b, vol_avail_b) = if let Some(root_v) = self
                        .platform_cache
                        .volumes
                        .iter()
                        .find(|v| v.mount_point == "/")
                        .or_else(|| self.platform_cache.volumes.first())
                    {
                        let tot = measured_zero(&root_v.total_bytes) as u64;
                        let avail = measured_zero(&root_v.available_bytes) as u64;
                        let used = tot.saturating_sub(avail);
                        (tot.max(1), used, avail)
                    } else {
                        let (t, a, u) = statvfs_volume_bytes(Path::new(&self.disk_scan_path_input))
                            .unwrap_or((1, 0, 0));
                        (t.max(1), u, a)
                    };
                    let used_frac = (vol_used_b as f64 / vol_total_b as f64).clamp(0.0, 1.0) as f32;
                    let vol_col = if used_frac > 0.90 {
                        hig_red(ui)
                    } else if used_frac > 0.78 {
                        hig_amber(ui)
                    } else {
                        hig_blue(ui)
                    };
                    ui.label(
                        RichText::new(format!(
                            "{}: {} used of {} ({} free)",
                            HostPlatform::current().system_drive_title(),
                            format_bytes(vol_used_b),
                            format_bytes(vol_total_b),
                            format_bytes(vol_avail_b)
                        ))
                        .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    draw_hig_progress_bar(ui, ui.available_width(), 14.0, used_frac, vol_col);
                    ui.add_space(SPACE_SM);

                    let d_read = sum_measured_metrics(
                        self.snapshot.disks.iter().map(|d| &d.read_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        / (1024.0 * 1024.0);
                    let d_write = sum_measured_metrics(
                        self.snapshot.disks.iter().map(|d| &d.write_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        / (1024.0 * 1024.0);
                    let n_down = sum_measured_metrics(
                        self.snapshot.networks.iter().map(|n| &n.rx_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        * 8.0
                        / 1_000_000.0;
                    let n_up = sum_measured_metrics(
                        self.snapshot.networks.iter().map(|n| &n.tx_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        * 8.0
                        / 1_000_000.0;

                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, &format!("Disk Read: {d_read:.1} MB/s"), hig_blue(ui));
                        hig_status_pill(
                            ui,
                            &format!("Disk Write: {d_write:.1} MB/s"),
                            hig_amber(ui),
                        );
                        hig_status_pill(ui, &format!("Net Down: {n_down:.1} Mbps"), hig_green(ui));
                        hig_status_pill(ui, &format!("Net Up: {n_up:.1} Mbps"), hig_purple(ui));
                    });
                    ui.add_space(SPACE_SM);
                    ui.label(
                            RichText::new(format!(
                                "Volume is {:.1}% full with {:.1} MB/s total disk activity and {:.1} Mbps combined network traffic.",
                                used_frac * 100.0,
                                d_read + d_write,
                                n_down + n_up
                            ))
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                        );
                });
            }
        }
    }

    /// The top processes card (`table` face, view `top5`). Moved from the hand-drawn
    /// Dashboard section.
    fn draw_top_processes_card(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let mut throttle_action_target: Option<(ProcessKey, String)> = None;
        let mut inspect_action_target: Option<ProcessKey> = None;
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(HostPlatform::current().what_is_using_my_host_title())
                        .font(FontId::proportional(TEXT_SECTION))
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("View All Processes ›").clicked() {
                        self.active_view = GuiView::Dest(Destination::Processes);
                    }
                });
            });
            ui.label(
                        RichText::new("Top 5 active applications and processes ranked by combined processor and memory impact.")
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
            ui.add_space(SPACE_SM);

            let total_mem_mib = measured_opt(&self.snapshot.system.mem_total_bytes)
                .map_or(16_384.0, |b| (b / (1024.0 * 1024.0)).max(1.0));
            let mut ranked: Vec<(&nexus_core::ProcessSnapshot, f64, f64, f64)> = self
                .snapshot
                .processes
                .iter()
                .map(|p| {
                    let c = measured_opt(&p.cpu_percent).unwrap_or(0.0);
                    let m_mib = metric_mib(&p.phys_footprint_bytes);
                    let impact = c * 1.5 + (m_mib / 1024.0) * 10.0;
                    (p, c, m_mib, impact)
                })
                .collect();
            ranked.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));

            if ranked.is_empty() {
                ui.label("No active process metrics available in snapshot.");
            } else {
                // Phase B: no row buttons. A click on the name opens the inspector; the
                // row's context menu holds Inspect and Throttle.
                egui::Grid::new("dashboard_top_processes_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([14.0, 0.0])
                            .min_row_height(self.app.theme.density.row_height())
                            .show(ui, |ui| {
                                ui.label(RichText::new("Application / Process").strong());
                                ui.label(RichText::new("Impact").strong());
                                ui.label(RichText::new("CPU %").strong());
                                ui.label(RichText::new("Memory").strong());
                                ui.end_row();

                                for &(proc_snap, cpu_pct_val, mem_mib, _) in ranked.iter().take(5) {
                                    // Ids follow the process, not the row slot: the list re-sorts
                                    // every snapshot, and the menu must not slide to another process.
                                    ui.push_id(proc_snap.key, |ui| {
                                        ui.horizontal(|ui| {
                                            let name = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(proc_snap.name.as_str())
                                                            .strong(),
                                                    )
                                                    .sense(egui::Sense::click()),
                                                )
                                                .on_hover_text(
                                                    "Click to open the Process Inspector. Right-click for more actions.",
                                                );
                                            if name.clicked() {
                                                inspect_action_target = Some(proc_snap.key);
                                            }
                                            // Capture the target when the menu opens.
                                            let target_id = name.id.with("menu_target");
                                            if name.secondary_clicked() {
                                                ui.ctx().data_mut(|d| {
                                                    d.insert_temp(target_id, proc_snap.key)
                                                });
                                            }
                                            name.context_menu(|ui| {
                                                let captured: Option<ProcessKey> =
                                                    ui.ctx().data(|d| d.get_temp(target_id));
                                                let target = resolve_menu_target(
                                                    captured,
                                                    self.snapshot.processes.iter().map(|p| p.key),
                                                );
                                                let Some(target) = target else {
                                                    ui.label("Process has exited.");
                                                    return;
                                                };
                                                if ui.button("Inspect").clicked() {
                                                    inspect_action_target = Some(target);
                                                    ui.close();
                                                }
                                                if ui
                                                    .button("Throttle (Nice +10)")
                                                    .on_hover_text(
                                                        "Lower process scheduling priority (Nice +10, PID+token verified dry-run)",
                                                    )
                                                    .clicked()
                                                {
                                                    if let Some(p) = self
                                                        .snapshot
                                                        .processes
                                                        .iter()
                                                        .find(|p| p.key == target)
                                                    {
                                                        throttle_action_target =
                                                            Some((target, p.name.to_string()));
                                                    }
                                                    ui.close();
                                                }
                                            });
                                            ui.label(
                                                RichText::new(format!(
                                                    "PID {}",
                                                    proc_snap.key.pid
                                                ))
                                                .font(FontId::proportional(TEXT_BODY))
                                                .color(ui.visuals().weak_text_color()),
                                            );
                                        });
                                    });

                                    let (imp_lbl, imp_col) = if cpu_pct_val >= 35.0 {
                                        ("High CPU", hig_red(ui))
                                    } else if mem_mib >= 1536.0 {
                                        ("High Memory", hig_purple(ui))
                                    } else if cpu_pct_val >= 10.0 || mem_mib >= 512.0 {
                                        ("Moderate", hig_blue(ui))
                                    } else {
                                        ("Light", hig_green(ui))
                                    };
                                    hig_status_pill(ui, imp_lbl, imp_col);

                                    let cpu_lbl = proc_snap.cpu_percent.format_with_unit(1, "%");
                                    if let Some(spark) =
                                        self.platform_cache.process_sparklines.get(&proc_snap.key)
                                    {
                                        draw_inline_sparkline(
                                            ui,
                                            &spark.cpu,
                                            false,
                                            &cpu_lbl,
                                            accent,
                                        );
                                    } else {
                                        ui.label(cpu_lbl);
                                    }

                                    let mem_lbl = format!("{mem_mib:.1} MiB");
                                    let mem_frac = (mem_mib / total_mem_mib).clamp(0.0, 1.0) as f32;
                                    draw_inline_hbar(ui, mem_frac, &mem_lbl, accent);
                                    ui.end_row();
                                }
                            });
            }
        });
        if let Some(key) = inspect_action_target {
            self.selected_pid = Some(key.pid);
            self.app.process_table.selected_key = Some(key);
            self.app.process_table.selection.click(
                &key,
                crate::selection::ClickMods::default(),
                &[key],
            );
            self.app.process_table.inspector_open = true;
            self.page_drawer = None;
        }
        if let Some((key, name)) = throttle_action_target {
            self.request_process_action(vec![(key, name)], ProcAction::SetPriority, Some(10));
        }
    }

    /// Draws the Dashboard page rows from the cached view-model. Reads only; no expansion and
    /// no page clone per frame. In Editing it adds the edit chrome (row, column and section
    /// controls, drag handles) and applies the collected actions after the loop.
    fn draw_dashboard_page(&mut self, ui: &mut egui::Ui, positional: bool, accent: Color32) {
        use crate::pages::view::ResolvedRow;
        let view = Arc::clone(&self.page_view);
        let editing = self.page_editor.is_editing();
        if let Some(w) = &self.page_save_warning {
            ui.colored_label(ui.visuals().warn_fg_color, w.as_str());
        }
        let mut ops: Vec<PageEditOp> = Vec::new();
        let gap = self.app.theme.density.card_gap();
        for (ri, row) in view.rows.iter().enumerate() {
            let Some(row_id) = view.row_ids.get(ri) else {
                continue;
            };
            if editing {
                self.draw_edit_row(ui, row_id, row, positional, accent, &mut ops);
                ui.add_space(gap);
                continue;
            }
            match row {
                ResolvedRow::Title(text) => {
                    ui.label(RichText::new(text.as_str()).strong().color(accent));
                    ui.add_space(gap);
                }
                ResolvedRow::Tiles(cols) => {
                    if cols.is_empty() {
                        continue;
                    }
                    self.draw_tiles_row(ui, cols, positional, accent, &mut ops);
                    ui.add_space(gap);
                }
            }
        }
        if editing && view.rows.is_empty() {
            ui.label(RichText::new("This page has no rows. Use Add Row or Add Title.").weak());
        }
        self.apply_page_edit_ops(ops);
    }

    /// One row in Editing: an outlined drop zone with a drag handle and the row controls.
    fn draw_edit_row(
        &mut self,
        ui: &mut egui::Ui,
        row_id: &crate::pages::model::NodeId,
        row: &crate::pages::view::ResolvedRow,
        positional: bool,
        accent: Color32,
        ops: &mut Vec<PageEditOp>,
    ) {
        use crate::pages::view::ResolvedRow;
        let selected = self.selected_row.as_ref() == Some(row_id);
        let stroke = if selected {
            egui::Stroke::new(1.5, accent)
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke
        };
        let frame = egui::Frame::new()
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(6));
        let zone = frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.dnd_drag_source(
                    egui::Id::unique(("nexus_page_row_drag", row_id.as_str())),
                    RowDrag(row_id.clone()),
                    |ui| {
                        ui.label(RichText::new("Drag row").weak());
                    },
                )
                .response
                .on_hover_text("Drag onto another row to move this row there");
                let label = match row {
                    ResolvedRow::Title(_) => "Title row",
                    ResolvedRow::Tiles(_) => "Row",
                };
                if ui
                    .selectable_label(selected, label)
                    .on_hover_text("Add Row and Add Title insert below the selected row")
                    .clicked()
                {
                    ops.push(PageEditOp::SelectRow(row_id.clone()));
                }
                if matches!(row, ResolvedRow::Tiles(_)) && ui.small_button("Add column").clicked() {
                    ops.push(PageEditOp::AddColumn(row_id.clone()));
                }
                if ui.small_button("Remove row").clicked() {
                    ops.push(PageEditOp::RemoveRow(row_id.clone()));
                }
            });
            match row {
                ResolvedRow::Title(text) => {
                    let mut t = text.clone();
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut t)
                            .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                            .desired_width(f32::INFINITY),
                    );
                    if r.changed() {
                        let rid = row_id.clone();
                        self.page_edit_mutate_coalesced(r.id, move |p| {
                            crate::pages::edit::set_title_text(p, &rid, &t);
                        });
                    }
                    self.end_page_gesture_if(&r);
                }
                ResolvedRow::Tiles(cols) => {
                    if cols.is_empty() {
                        ui.label(RichText::new("No columns. Use Add column.").weak());
                    } else {
                        self.draw_tiles_row(ui, cols, positional, accent, ops);
                    }
                }
            }
        });
        if let Some(p) = release_payload::<RowDrag>(&zone.response)
            && p.0 != *row_id
        {
            ops.push(PageEditOp::MoveRow {
                id: p.0.clone(),
                target: row_id.clone(),
            });
        }
    }

    /// The columns of a Tiles row: `ui.columns` for equal weights (parity), weighted widths
    /// otherwise.
    fn draw_tiles_row(
        &mut self,
        ui: &mut egui::Ui,
        cols: &[crate::pages::view::ResolvedColumn],
        positional: bool,
        accent: Color32,
        ops: &mut Vec<PageEditOp>,
    ) {
        use crate::pages::view::{column_widths, equal_weights};
        match cols.len() {
            0 => {}
            1 => self.draw_page_column(ui, &cols[0], positional, accent, ops),
            2 if equal_weights(cols) && !self.page_editor.is_editing() => {
                hig_columns_2_equal_idx(
                    ui,
                    ("tiles_row_eq", cols[0].id.as_str()),
                    |col_ui, idx| {
                        self.draw_page_column(col_ui, &cols[idx], positional, accent, ops);
                    },
                );
            }
            n if equal_weights(cols) => {
                ui.columns(n, |uis| {
                    for (col, col_ui) in cols.iter().zip(uis.iter_mut()) {
                        self.draw_page_column(col_ui, col, positional, accent, ops);
                    }
                });
            }
            _ => {
                let mut weights = [1u8; crate::pages::store::MAX_COLUMNS_PER_ROW];
                for (w, c) in weights.iter_mut().zip(cols.iter()) {
                    *w = c.weight;
                }
                let k = cols.len().min(weights.len());
                let spacing = ui.spacing().item_spacing.x;
                let (widths, n) = column_widths(&weights[..k], ui.available_width(), spacing);
                ui.horizontal_top(|ui| {
                    for (col, width) in cols.iter().zip(widths.iter()).take(n) {
                        ui.allocate_ui_with_layout(
                            egui::vec2(*width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(*width);
                                self.draw_page_column(ui, col, positional, accent, ops);
                            },
                        );
                    }
                });
            }
        }
    }

    fn draw_page_column(
        &mut self,
        ui: &mut egui::Ui,
        col: &crate::pages::view::ResolvedColumn,
        positional: bool,
        accent: Color32,
        ops: &mut Vec<PageEditOp>,
    ) {
        if !self.page_editor.is_editing() {
            let gap = self.app.theme.density.card_gap();
            let mut first = true;
            for tile in col.sections.iter().flatten() {
                if !first {
                    ui.add_space(gap);
                }
                first = false;
                self.draw_page_tile(ui, tile, positional, accent);
            }
            return;
        }

        // Editing: column controls, then each section as a tile drop zone.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Width").weak());
            let mut w = col.weight;
            let r = ui
                .add(egui::DragValue::new(&mut w).range(1..=12))
                .on_hover_text("Relative column width, 1 to 12");
            if w != col.weight {
                let cid = col.id.clone();
                self.page_edit_mutate_coalesced(r.id, move |p| {
                    crate::pages::edit::set_column_weight(p, &cid, w);
                });
            }
            self.end_page_gesture_if(&r);
            if ui.small_button("Add section").clicked() {
                ops.push(PageEditOp::AddSection(col.id.clone()));
            }
            if ui.small_button("Remove column").clicked() {
                ops.push(PageEditOp::RemoveColumn(col.id.clone()));
            }
        });
        if col.sections.is_empty() {
            ui.label(RichText::new("No sections. Use Add section.").weak());
        }
        for (tiles, sid) in col.sections.iter().zip(col.section_ids.iter()) {
            let frame = egui::Frame::new()
                .stroke(egui::Stroke::new(
                    1.0,
                    ui.visuals().widgets.noninteractive.bg_stroke.color,
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(4));
            let mut tile_drop = false;
            let zone = frame.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if tiles.is_empty() {
                    ui.label(RichText::new("Empty section. Drop a tile here.").weak());
                }
                for tile in tiles {
                    let selected =
                        matches!(&self.page_drawer, Some(PageDrawer::Tile(t)) if *t == tile.id);
                    ui.horizontal(|ui| {
                        ui.dnd_drag_source(
                            egui::Id::unique(("nexus_page_tile_drag", tile.id.as_str())),
                            TileDrag(tile.id.clone()),
                            |ui| {
                                ui.label(RichText::new("Drag tile").weak());
                            },
                        )
                        .response
                        .on_hover_text("Drag onto a tile or a section to move this tile");
                        if ui.selectable_label(selected, "Configure").clicked() {
                            ops.push(PageEditOp::SelectTile(tile.id.clone()));
                        }
                    });
                    let inner = ui.scope(|ui| self.draw_page_tile(ui, tile, positional, accent));
                    let rect = inner.response.rect;
                    let resp = ui.interact(
                        rect,
                        egui::Id::unique(("nexus_page_tile_select", tile.id.as_str())),
                        egui::Sense::click(),
                    );
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(8),
                            egui::Stroke::new(2.0, accent),
                            egui::StrokeKind::Outside,
                        );
                    }
                    if resp.clicked() {
                        ops.push(PageEditOp::SelectTile(tile.id.clone()));
                    }
                    if let Some(p) = release_payload::<TileDrag>(&resp) {
                        tile_drop = true;
                        if p.0 != tile.id {
                            ops.push(PageEditOp::MoveTile {
                                id: p.0.clone(),
                                section: sid.clone(),
                                before: Some(tile.id.clone()),
                            });
                        }
                    }
                    ui.add_space(SPACE_SM);
                }
                ui.horizontal(|ui| {
                    if ui.small_button("Add tile").clicked() {
                        ops.push(PageEditOp::AddTile(sid.clone()));
                    }
                    if ui.small_button("Remove section").clicked() {
                        ops.push(PageEditOp::RemoveSection(sid.clone()));
                    }
                });
            });
            if !tile_drop && let Some(p) = release_payload::<TileDrag>(&zone.response) {
                ops.push(PageEditOp::MoveTile {
                    id: p.0.clone(),
                    section: sid.clone(),
                    before: None,
                });
            }
            ui.add_space(SPACE_SM);
        }
    }

    /// Applies the edit actions collected while drawing. Each is one staged mutation and one
    /// undo entry. Drag moves run here, on release only.
    fn apply_page_edit_ops(&mut self, ops: Vec<PageEditOp>) {
        use crate::pages::edit as ed;
        for op in ops {
            match op {
                PageEditOp::SelectRow(id) => {
                    self.selected_row = if self.selected_row.as_ref() == Some(&id) {
                        None
                    } else {
                        Some(id)
                    };
                }
                PageEditOp::SelectTile(id) => {
                    self.app.process_table.inspector_open = false;
                    self.page_drawer = Some(PageDrawer::Tile(id));
                }
                PageEditOp::RemoveRow(id) => {
                    self.page_edit_mutate(|p| ed::remove_row(p, &id));
                }
                PageEditOp::MoveRow { id, target } => {
                    self.page_edit_mutate(|p| {
                        ed::row_index(p, &target).is_some_and(|to| ed::move_row(p, &id, to))
                    });
                }
                PageEditOp::AddColumn(row) => {
                    self.page_edit_mutate(|p| ed::add_column(p, &row));
                }
                PageEditOp::RemoveColumn(id) => {
                    self.page_edit_mutate(|p| ed::remove_column(p, &id));
                }
                PageEditOp::AddSection(col) => {
                    self.page_edit_mutate(|p| ed::add_section(p, &col));
                }
                PageEditOp::RemoveSection(id) => {
                    self.page_edit_mutate(|p| ed::remove_section(p, &id));
                }
                PageEditOp::AddTile(sec) => {
                    if let Some(Some(id)) =
                        self.page_edit_mutate(|p| ed::add_tile(p, &sec, ed::new_tile()))
                    {
                        self.page_drawer = Some(PageDrawer::Tile(id));
                    }
                }
                PageEditOp::MoveTile {
                    id,
                    section,
                    before,
                } => {
                    self.page_edit_mutate(|p| ed::move_tile(p, &id, &section, before.as_ref()));
                }
            }
        }
        self.drop_stale_page_selection();
    }

    /// Closes the tile drawer and clears the row selection when their node no longer exists
    /// (after a remove, an undo or a redo).
    fn drop_stale_page_selection(&mut self) {
        let Some(page) = self.page_editor.session().map(|s| s.current()) else {
            return;
        };
        if let Some(PageDrawer::Tile(id)) = &self.page_drawer
            && crate::pages::edit::tile(page, id).is_none()
        {
            self.page_drawer = None;
        }
        if let Some(id) = &self.selected_row
            && crate::pages::edit::row_index(page, id).is_none()
        {
            self.selected_row = None;
        }
    }

    /// The edit toolbar (spec: exactly 5 controls plus a sixth "More" menu with Undo, Redo
    /// and Reset to template).
    fn draw_page_edit_toolbar(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let dirty = self.page_editor.is_dirty();
        let (can_undo, can_redo) = self
            .page_editor
            .session()
            .map_or((false, false), |s| (s.can_undo(), s.can_redo()));
        let tiles = self
            .page_editor
            .session()
            .map_or(0, |s| crate::pages::edit::tile_count(s.current()));
        let (mut save, mut discard, mut add_row, mut add_title, mut configure) =
            (false, false, false, false, false);
        let (mut undo, mut redo, mut reset) = (false, false, false);
        let can_reset = self
            .page_editor
            .session()
            .and_then(|s| s.current().template.as_ref())
            .is_some_and(crate::pages::templates::is_known_template);
        let page_drawer_open = self.page_drawer == Some(PageDrawer::Page);
        egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(egui::Stroke::new(1.0, accent))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(SPACE_SM as i8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(if dirty {
                            "Editing: unsaved changes"
                        } else {
                            "Editing"
                        })
                        .strong(),
                    );
                    save = ui
                        .add_enabled(
                            self.page_library.save_blocked(&self.active_page).is_none(),
                            egui::Button::new("Save"),
                        )
                        .on_hover_text("Save the page and leave Edit")
                        .clicked();
                    discard = ui
                        .button("Discard")
                        .on_hover_text("Drop every change since Edit")
                        .clicked();
                    add_row = ui
                        .button("Add Row")
                        .on_hover_text("Insert a row below the selected row, or at the end")
                        .clicked();
                    add_title = ui.button("Add Title").clicked();
                    configure = ui
                        .selectable_label(page_drawer_open, "Configure Page")
                        .clicked();
                    ui.menu_button("More", |ui| {
                        let cmd = if cfg!(target_os = "macos") {
                            "Cmd"
                        } else {
                            "Ctrl"
                        };
                        if ui
                            .add_enabled(
                                can_undo,
                                egui::Button::new("Undo").shortcut_text(format!("{cmd}+Z")),
                            )
                            .clicked()
                        {
                            undo = true;
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                can_redo,
                                egui::Button::new("Redo").shortcut_text(format!("Shift+{cmd}+Z")),
                            )
                            .clicked()
                        {
                            redo = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(can_reset, egui::Button::new("Reset to template"))
                            .on_disabled_hover_text(
                                "This page was not made from a template this version knows",
                            )
                            .clicked()
                        {
                            reset = true;
                            ui.close();
                        }
                    });
                });
                if let Some(msg) = self.page_library.save_blocked(&self.active_page) {
                    ui.colored_label(ui.visuals().error_fg_color, msg);
                }
                if let Some(err) = &self.page_editor.error {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("Could not save the page: {err}"),
                    );
                }
                if tiles > crate::pages::edit::TILE_HINT_THRESHOLD {
                    ui.label(
                        RichText::new(format!(
                            "This page has {tiles} tiles. Pages read best with 8 or fewer."
                        ))
                        .weak(),
                    );
                }
            });
        ui.add_space(SPACE_SM);

        if save {
            self.save_page_edit();
            return;
        }
        if discard {
            self.discard_page_edit();
            return;
        }
        let after = self.selected_row.clone();
        if add_row
            && let Some(Some(id)) =
                self.page_edit_mutate(|p| crate::pages::edit::add_row(p, after.as_ref()))
        {
            self.selected_row = Some(id);
        }
        if add_title
            && let Some(Some(id)) = self.page_edit_mutate(|p| {
                crate::pages::edit::add_title_row(p, after.as_ref(), "New title")
            })
        {
            self.selected_row = Some(id);
        }
        if configure {
            self.page_drawer = if page_drawer_open {
                None
            } else {
                Some(PageDrawer::Page)
            };
        }
        if undo {
            self.page_edit_undo();
        }
        if redo {
            self.page_edit_redo();
        }
        if reset {
            // Staged like every edit: the template's rows (builtin.dashboard: the template
            // rows, then the default Pro rows) replace the rows, and Save or Discard decides.
            // Undo brings the old rows back.
            let template = self
                .page_editor
                .session()
                .and_then(|s| s.current().template.clone())
                .and_then(|t| crate::pages::templates::template_page(&t));
            if let Some(t) = template {
                self.page_edit_mutate(|p| {
                    p.rows = t.rows;
                    p.template_revision = t.template_revision;
                });
            }
        }
        self.drop_stale_page_selection();
    }

    /// The page actions for `id`, shared by the top-bar menu and the sidebar context menu.
    /// Returns the picked action; the caller applies it after the menu closes. Rename, Hide,
    /// Reset and Delete are disabled for the page in Editing (spec, "Edit mode state machine").
    fn page_actions_menu(
        &self,
        ui: &mut egui::Ui,
        id: &crate::pages::model::PageId,
        with_hidden_list: bool,
    ) -> Option<PageMenuAction> {
        let entries = self.page_library.entries();
        let entry = entries.iter().find(|e| e.id == *id)?;
        let editing_this = self.page_is_being_edited(id);
        let blocked = self.page_library.save_blocked(id).is_some();
        let mut action = None;
        let mut pick = |ui: &mut egui::Ui, a: PageMenuAction| {
            action = Some(a);
            ui.close();
        };
        if ui.button("Add Page\u{2026}").clicked() {
            pick(ui, PageMenuAction::Dialog(PageDialog::AddPage));
        }
        ui.separator();
        if ui
            .add_enabled(
                !editing_this && !blocked,
                egui::Button::new("Rename\u{2026}"),
            )
            .clicked()
        {
            pick(
                ui,
                PageMenuAction::Dialog(PageDialog::Rename {
                    id: id.clone(),
                    text: entry.title.clone(),
                }),
            );
        }
        if ui
            .add_enabled(
                self.page_library.can_move(id, -1),
                egui::Button::new("Move Up"),
            )
            .clicked()
        {
            pick(ui, PageMenuAction::Move(id.clone(), -1));
        }
        if ui
            .add_enabled(
                self.page_library.can_move(id, 1),
                egui::Button::new("Move Down"),
            )
            .clicked()
        {
            pick(ui, PageMenuAction::Move(id.clone(), 1));
        }
        let can_hide = !editing_this && self.page_library.visible_count() > 1;
        if ui
            .add_enabled(can_hide, egui::Button::new("Hide"))
            .on_disabled_hover_text("The last visible page and the page in Edit cannot be hidden")
            .clicked()
        {
            pick(ui, PageMenuAction::SetHidden(id.clone(), true));
        }
        if let Some(t) = &entry.template
            && ui
                .add_enabled(
                    !editing_this && !blocked && crate::pages::templates::is_known_template(t),
                    egui::Button::new("Reset to template\u{2026}"),
                )
                .on_disabled_hover_text(if editing_this || blocked {
                    "Not available while this page is in Edit or cannot be saved"
                } else {
                    "This page was made from a template this version does not know"
                })
                .clicked()
        {
            pick(
                ui,
                PageMenuAction::Dialog(PageDialog::ConfirmReset(id.clone())),
            );
        }
        if !entry.is_dashboard()
            && ui
                .add_enabled(
                    !editing_this && !blocked,
                    egui::Button::new("Delete\u{2026}"),
                )
                .clicked()
        {
            pick(
                ui,
                PageMenuAction::Dialog(PageDialog::ConfirmDelete(id.clone())),
            );
        }
        ui.separator();
        let no_dialog = self.page_file_dialog.is_none();
        if ui
            .add_enabled(
                no_dialog && !blocked,
                egui::Button::new("Export Page\u{2026}"),
            )
            .on_hover_text(if editing_this {
                "Saves the last saved version of this page; unsaved edits are not included"
            } else {
                "Save this page as a .nexuspage file"
            })
            .clicked()
        {
            pick(ui, PageMenuAction::Export(id.clone()));
        }
        if ui
            .add_enabled(no_dialog, egui::Button::new("Import Page\u{2026}"))
            .on_hover_text("Add a page from a .nexuspage file")
            .clicked()
        {
            pick(ui, PageMenuAction::Import);
        }
        if id.as_str() == crate::pages::store::DASHBOARD_PAGE_ID
            && ui
                .add_enabled(
                    self.dashboard_uses_custom_tiles,
                    egui::Button::new("Use Studio Dashboard"),
                )
                .on_hover_text("Show the built-in Studio Dashboard instead of the custom tiles")
                .clicked()
        {
            pick(ui, PageMenuAction::UseStudioDashboard);
        }
        let hidden: Vec<_> = entries.iter().filter(|e| e.hidden).collect();
        if with_hidden_list && !hidden.is_empty() {
            ui.separator();
            ui.menu_button("Show hidden pages", |ui| {
                for e in hidden {
                    if ui.button(format!("Show {}", e.title)).clicked() {
                        pick(ui, PageMenuAction::SetHidden(e.id.clone(), false));
                    }
                }
            });
        }
        action
    }

    /// Add Page, Rename, Reset and Delete dialogs. Each action persists through the page
    /// library at once (atomic file writes and the index) and never touches the page in Edit.
    fn draw_page_dialog(&mut self, ctx: &egui::Context) {
        use crate::pages::model::TemplateId;
        let Some(dialog) = self.page_dialog.clone() else {
            return;
        };
        let title_of = |lib: &crate::pages::library::PageLibrary,
                        id: &crate::pages::model::PageId| {
            lib.entries()
                .into_iter()
                .find(|e| e.id == *id)
                .map_or_else(String::new, |e| e.title)
        };
        let mut close = false;
        let mut next = dialog.clone();
        let mut run: Option<PageDialogRun> = None;
        let modal = egui::Modal::new(egui::Id::unique("nexus_page_dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            match &mut next {
                PageDialog::AddPage => {
                    ui.heading("Add Page");
                    ui.add_space(SPACE_SM);
                    ui.label("Start from a template or a blank page. The new page opens in Edit.");
                    ui.add_space(SPACE_SM);
                    for (tid, label) in crate::pages::templates::ADD_PAGE_TEMPLATES {
                        if ui
                            .add_sized([ui.available_width(), 24.0], egui::Button::new(*label))
                            .clicked()
                        {
                            let t = TemplateId((*tid).to_string());
                            run = Some(Box::new(move |app: &mut Self| app.request_add_page(t)));
                            close = true;
                        }
                    }
                    ui.add_space(SPACE_SM);
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                }
                PageDialog::Rename { id, text } => {
                    ui.heading("Rename page");
                    ui.add_space(SPACE_SM);
                    let resp = ui.add(
                        egui::TextEdit::singleline(text)
                            .char_limit(crate::pages::store::MAX_TEXT_CHARS)
                            .desired_width(f32::INFINITY),
                    );
                    resp.request_focus();
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        let ok = !text.trim().is_empty();
                        if ui.add_enabled(ok, egui::Button::new("Rename")).clicked()
                            || (enter && ok)
                        {
                            let (id, t) = (id.clone(), text.clone());
                            run = Some(Box::new(move |app: &mut Self| {
                                if app.page_is_being_edited(&id) {
                                    return;
                                }
                                match app.page_library.rename(&id, &t, &app.face_registry) {
                                    Ok(()) => app.page_action_error = None,
                                    Err(e) => app.report_page_action_error(e),
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                PageDialog::ConfirmReset(id) => {
                    let name = title_of(&self.page_library, id);
                    ui.heading(format!("Reset \"{name}\" to its template?"));
                    ui.add_space(SPACE_SM);
                    ui.label("Its rows and tiles are replaced with the template rows. This cannot be undone.");
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Reset").clicked() {
                            let id = id.clone();
                            run = Some(Box::new(move |app: &mut Self| {
                                if app.page_is_being_edited(&id) {
                                    return;
                                }
                                match app.page_library.reset_to_template(&id, &app.face_registry) {
                                    Ok(()) => {
                                        app.page_action_error = None;
                                        if id == app.active_page {
                                            app.refresh_page_view(true);
                                        }
                                        app.prune_page_histories_at(Instant::now());
                                    }
                                    Err(e) => app.report_page_action_error(e),
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                PageDialog::Notice { title, text } => {
                    ui.heading(title.as_str());
                    ui.add_space(SPACE_SM);
                    ui.label(text.as_str());
                    ui.add_space(SPACE_SM);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                }
                PageDialog::ConfirmDelete(id) => {
                    let name = title_of(&self.page_library, id);
                    ui.heading(format!("Delete \"{name}\"?"));
                    ui.add_space(SPACE_SM);
                    ui.label("The page and its file are removed. This cannot be undone.");
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Delete").clicked() {
                            let id = id.clone();
                            run = Some(Box::new(move |app: &mut Self| {
                                if app.page_is_being_edited(&id) {
                                    return;
                                }
                                match app.page_library.delete(&id) {
                                    Ok(notes) => {
                                        for n in notes {
                                            eprintln!("nexus: pages: {n}");
                                        }
                                        app.page_action_error = None;
                                        app.ensure_active_page_visible();
                                        app.prune_page_histories_at(Instant::now());
                                    }
                                    Err(e) => app.report_page_action_error(e),
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                }
            }
        });
        if close || modal.should_close() {
            self.page_dialog = None;
        } else {
            self.page_dialog = Some(next);
        }
        if let Some(f) = run {
            f(self);
        }
    }

    /// The ConfirmLeave prompt: Save, Discard or Keep editing. Save and Discard then run the
    /// intent; Keep editing drops it.
    fn draw_page_confirm_leave(&mut self, ctx: &egui::Context) {
        if !self.page_editor.is_confirming() {
            return;
        }
        let (mut save, mut discard, mut keep) = (false, false, false);
        let modal =
            egui::Modal::new(egui::Id::unique("nexus_page_confirm_leave")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.heading("Save changes to this page?");
                ui.add_space(SPACE_SM);
                ui.label("Your edits are staged and not saved yet.");
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    discard = ui.button("Discard").clicked();
                    keep = ui.button("Keep editing").clicked();
                });
            });
        if save {
            self.save_page_edit();
        } else if discard {
            self.discard_page_edit();
        } else if keep || modal.should_close() {
            self.page_editor.keep_editing();
        }
    }

    fn draw_page_tile(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        positional: bool,
        accent: Color32,
    ) {
        use crate::pages::view::PageFaceView;
        // Buttons inside a tile (View Details, Inspect, Throttle) navigate or act. While the
        // page is in Editing they are disabled, so nothing bypasses ConfirmLeave.
        let enabled = !self.page_editor.is_editing();
        match &tile.view {
            Some(PageFaceView::VfdStrip(meters)) => {
                self.draw_vfd_strip_tile(ui, tile, meters, positional, accent);
                return;
            }
            Some(PageFaceView::Overview(topic)) => {
                let topic = *topic;
                ui.add_enabled_ui(enabled, |ui| {
                    self.draw_overview_card(ui, topic, accent);
                });
                return;
            }
            Some(PageFaceView::TopProcesses) => {
                ui.add_enabled_ui(enabled, |ui| self.draw_top_processes_card(ui, accent));
                return;
            }
            Some(PageFaceView::Gauge(_) | PageFaceView::GaugeGrid { .. }) | None => {}
        }
        let mut inner_min: Option<egui::Pos2> = None;
        let card = hig_card(ui, |ui| {
            inner_min = Some(ui.max_rect().min);
            ui.set_min_width(ui.available_width());
            if tile.show_title {
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        hig_card_header(ui, tile.title.as_str(), &tile.subtitle, accent);
                    });
                });
            }
            if let Some(PageFaceView::Gauge(g)) = &tile.view {
                if tile.all_sensors_missing() {
                    ui.label(RichText::new("Missing sensor").weak());
                    return;
                }
                self.draw_gauge_face(ui, tile, g, accent);
                return;
            }
            if let Some(PageFaceView::GaugeGrid {
                columns,
                from,
                maxima,
            }) = &tile.view
            {
                if tile.all_sensors_missing() {
                    ui.label(RichText::new("Missing sensor").weak());
                    return;
                }
                self.draw_gauge_grid(ui, tile, usize::from(*columns), *from, maxima, accent);
                return;
            }
            match &tile.legacy {
                // Every binding matched nothing: say so instead of letting the face drawer fall
                // back to CPU data.
                Some(_) if tile.all_sensors_missing() => {
                    ui.label(RichText::new("Missing sensor").weak());
                }
                Some(lt) => {
                    self.draw_tile_face_body(
                        ui,
                        lt,
                        lt.face,
                        &tile.members,
                        positional,
                        accent,
                        false,
                    );
                }
                None => {
                    ui.label(RichText::new("Display style not available").weak());
                }
            }
        });
        if self.screenshot_out.is_some()
            && !self.layout_probe.contains("card_padding")
            && let Some(m) = inner_min
        {
            let outer = card.response.rect;
            self.layout_probe.push_str(&format!(
                " first_card=`{}` card_padding_px=[left {:.0}, top {:.0}]",
                tile.title,
                m.x - outer.min.x,
                m.y - outer.min.y
            ));
        }
    }

    /// `gauge` face: one value as a ring. The maximum is the Total binding's value when it
    /// has one, else the range maximum. The color is the sensor color, or the level color
    /// (high is good) when `levelColors` is set. With caption `hostSummary` the plain-language
    /// host summary draws beside the ring (the Dashboard health card).
    fn draw_gauge_face(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        g: &crate::pages::view::GaugeView,
        accent: Color32,
    ) {
        let Some((sp, label)) = tile.members.first() else {
            ui.label(RichText::new("No sensor").weak());
            return;
        };
        let value = if g.health {
            Some(self.health_report().overall_score)
        } else {
            sp.resolve_metric(&self.snapshot)
                .and_then(|m| measured_opt(&m))
        };
        let max = g
            .total
            .as_ref()
            .and_then(|t| t.resolve_metric(&self.snapshot))
            .and_then(|m| measured_opt(&m))
            .filter(|m| *m > g.from)
            .unwrap_or(g.to);
        let frac = value.map(|v| ((v - g.from) / (max - g.from)).clamp(0.0, 1.0));
        let color = if g.level_colors {
            frac.map_or_else(
                || ui.visuals().weak_text_color(),
                |f| health_level_hig_color(ui, HealthScoring::level_for_score(f * 100.0)),
            )
        } else {
            g.color
                .map_or(accent, |[r, gr, b]| Color32::from_rgb(r, gr, b))
        };
        let text = value.map_or_else(|| "n/a".to_string(), |v| format!("{v:.0}"));
        ui.horizontal(|ui| {
            draw_gauge_ring(ui, frac, &text, label.as_str(), color);
            if g.host_summary {
                ui.add_space(SPACE_MD);
                self.draw_host_summary(ui);
            }
        });
    }

    /// `grid` with nested `gauge`: one ring per member, `columns` wide, each against its own
    /// maximum (resolved once in `maxima`).
    fn draw_gauge_grid(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        columns: usize,
        from: f64,
        maxima: &[f64],
        accent: Color32,
    ) {
        let cols = columns.clamp(1, 6);
        egui::Grid::new(("page_gauge_grid", tile.id.as_str()))
            .num_columns(cols)
            .spacing([self.app.theme.density.card_gap(); 2])
            .show(ui, |ui| {
                for (idx, ((sp, label), max)) in tile.members.iter().zip(maxima).enumerate() {
                    let value = sp
                        .resolve_metric(&self.snapshot)
                        .and_then(|m| measured_opt(&m));
                    let span = (*max - from).max(1e-9);
                    let frac = value.map(|v| ((v - from) / span).clamp(0.0, 1.0));
                    let text = value.map_or_else(|| "n/a".to_string(), |v| format!("{v:.0}"));
                    draw_gauge_ring(ui, frac, &text, label.as_str(), accent);
                    if (idx + 1).is_multiple_of(cols) {
                        ui.end_row();
                    }
                }
            });
    }

    /// `vfdRow` face with layout `strip`: the members side by side with no card (the meter
    /// strip that used to sit above every Dashboard). Uses the app's smoothed meter level
    /// for the sensors it keeps one for.
    fn draw_vfd_strip_tile(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        meters: &[crate::pages::view::StripMeter],
        positional: bool,
        accent: Color32,
    ) {
        use crate::pages::view::MeterKind;
        if tile.members.is_empty() {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Missing sensor").weak());
            });
            return;
        }
        let n = tile
            .members
            .len()
            .min(crate::pages::store::MAX_COLUMNS_PER_ROW);
        // Wrap to more lines when the meters cannot each keep a readable width.
        let per_row = crate::desktop_views::vfd_strip_per_row(
            ui.available_width(),
            n,
            ui.spacing().item_spacing.x,
            170.0,
        );
        let items: Vec<_> = tile.members.iter().zip(meters).take(n).collect();
        for chunk in items.chunks(per_row) {
            ui.columns(per_row, |cols| {
                for (((sp, label), meter), col_ui) in chunk.iter().copied().zip(cols.iter_mut()) {
                    let metric = sp.resolve_metric(&self.snapshot);
                    let text = metric.map_or_else(
                        || "Unavailable".to_string(),
                        |m| format_metric_with_unit(&m, meter.unit),
                    );
                    let level = match meter.kind {
                        MeterKind::Cpu => self.app.cpu_meter.displayed_level,
                        MeterKind::Memory => self.app.mem_meter.displayed_level,
                        MeterKind::Gpu => self.app.gpu_meter.displayed_level,
                        MeterKind::Other => metric
                            .and_then(|m| measured_opt(&m))
                            .map_or(0.0, |v| (v / 100.0).clamp(0.0, 1.0)),
                    };
                    let color = meter
                        .color
                        .map_or(accent, |[r, g, b]| Color32::from_rgb(r, g, b));
                    draw_single_vfd_bar(
                        col_ui,
                        label.as_str(),
                        &text,
                        level,
                        positional,
                        color,
                        &self.app.theme,
                    );
                }
            });
        }
    }

    fn sensor_accent(
        &self,
        tile: &DashboardTile,
        sp: &SensorPath,
        idx: usize,
        default_accent: Color32,
    ) -> Color32 {
        let key = sp.as_path_string();
        if let Some(&[r, g, b]) = tile.config.sensor_colors.get(key.as_str()) {
            return Color32::from_rgb(r, g, b);
        }
        const PALETTE: [[u8; 3]; 6] = [
            [10, 132, 255],
            [48, 209, 88],
            [255, 214, 10],
            [191, 90, 242],
            [255, 159, 10],
            [255, 69, 58],
        ];
        if idx == 0 {
            default_accent
        } else {
            let [r, g, b] = PALETTE[idx % PALETTE.len()];
            Color32::from_rgb(r, g, b)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tile_face_body(
        &mut self,
        ui: &mut egui::Ui,
        tile: &DashboardTile,
        face: FaceKind,
        expanded: &[(SensorPath, CompactString)],
        positional: bool,
        accent: Color32,
        compact: bool,
    ) {
        let hw = self.platform_cache.hardware.as_deref();
        match face {
            FaceKind::VfdSegmentedMeter => {
                let items = if expanded.is_empty() {
                    vec![(
                        SensorPath::new("cpu", "total", "utilization"),
                        tile.title.clone(),
                    )]
                } else {
                    expanded.iter().take(4).cloned().collect()
                };
                for (i, (sp, lbl)) in items.iter().enumerate() {
                    let col = self.sensor_accent(tile, sp, i, accent);
                    let val = sp.resolve_value_with_hw(&self.snapshot, hw);
                    let lvl = val
                        .as_ref()
                        .and_then(|v| v.normalized_fraction(100.0))
                        .unwrap_or(0.0);
                    let unit = crate::pages::view::sensor_unit(sp);
                    let text = val
                        .map(|v| format_sensor_value(&v, unit))
                        .unwrap_or_else(|| "Unavailable".to_string());
                    let title = if items.len() == 1 {
                        tile.title.as_str()
                    } else {
                        lbl.as_str()
                    };
                    draw_single_vfd_bar(ui, title, &text, lvl, positional, col, &self.app.theme);
                }
            }
            FaceKind::CompressedHistoryGraph => {
                let mut series_owned: Vec<(String, Color32, &CompressedHistoryGraph)> = Vec::new();
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    let key = sp.as_path_string();
                    if let Some(entry) = self.sensor_histories.get(key.as_str()) {
                        let col = self.sensor_accent(tile, sp, i, accent);
                        let name = if expanded.len() == 1 {
                            tile.title.to_string()
                        } else {
                            lbl.to_string()
                        };
                        series_owned.push((name, col, &entry.graph));
                    }
                }
                if series_owned.is_empty() {
                    let fallback = self
                        .tile_histories
                        .get(&tile.id)
                        .map_or(&self.app.cpu_history, |e| &e.graph);
                    series_owned.push((tile.title.to_string(), accent, fallback));
                }
                let series_refs: Vec<(&str, Color32, &CompressedHistoryGraph)> = series_owned
                    .iter()
                    .map(|(n, c, g)| (n.as_str(), *c, *g))
                    .collect();
                let unit = expanded
                    .first()
                    .map_or("%", |(sp, _)| crate::pages::view::chart_unit(sp));
                let fill_alpha = (tile.config.fill_opacity.clamp(0.0, 1.0) * 255.0) as u8;
                draw_multi_series_history_canvas(
                    ui,
                    if compact { "" } else { tile.title.as_str() },
                    &series_refs,
                    accent,
                    if compact { 64.0 } else { 115.0 },
                    tile.config.show_legend && !compact,
                    fill_alpha,
                    tile.config.grid_lines,
                    self.app.theme.smooth_graph_curves && tile.config.smooth,
                    self.app.theme.visual_bloom,
                    self.app.theme.visual_bloom_level,
                    tile.config.range_auto_y,
                    tile.config.range_from,
                    tile.config.range_to,
                    unit,
                );
            }
            FaceKind::BarChart => {
                let h = if compact { 68.0 } else { 115.0 };
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(120.0), h),
                    egui::Sense::hover(),
                );
                let painter = ui.painter_at(rect);
                painter.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    crate::desktop_views::chart_bar_canvas_bg(ui),
                );
                if tile.config.grid_lines {
                    for g in 1..4 {
                        let y = rect.min.y + rect.height() * (g as f32 * 0.25);
                        painter.line_segment(
                            [
                                egui::Pos2::new(rect.min.x, y),
                                egui::Pos2::new(rect.max.x, y),
                            ],
                            Stroke::new(1.0, crate::desktop_views::chart_bar_grid(ui)),
                        );
                    }
                }
                let n = expanded.len().max(1);
                let slot_w = rect.width() / (n as f32);
                let bar_w = (slot_w * 0.68).max(4.0);
                let mut legend = Vec::new();
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    let col = self.sensor_accent(tile, sp, i, accent);
                    let val_opt = sp.resolve_value_with_hw(&self.snapshot, hw);
                    let frac = val_opt
                        .as_ref()
                        .and_then(|v| {
                            v.normalized_fraction(if tile.config.range_auto_y {
                                100.0
                            } else {
                                tile.config.range_to.max(1.0)
                            })
                        })
                        .unwrap_or(0.0) as f32;
                    let bh = (rect.height() - 16.0) * frac.clamp(0.0, 1.0);
                    let x0 = rect.min.x + (i as f32) * slot_w + (slot_w - bar_w) * 0.5;
                    let bar_r = Rect::from_min_size(
                        egui::Pos2::new(x0, rect.max.y - 4.0 - bh),
                        Vec2::new(bar_w, bh.max(2.0)),
                    );
                    painter.rect_filled(bar_r, CornerRadius::same(2), col);
                    legend.push((
                        lbl.clone(),
                        col,
                        val_opt
                            .map(|v| format_sensor_value(&v, crate::pages::view::sensor_unit(sp)))
                            .unwrap_or_else(|| "n/a".into()),
                    ));
                }
                if tile.config.show_legend && !compact {
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, col, val) in legend.iter().take(8) {
                            draw_legend_item(
                                ui,
                                *col,
                                &format!("{lbl}: {val}"),
                                FontId::proportional(TEXT_BODY),
                            );
                        }
                    });
                }
            }
            FaceKind::PieChart => {
                let sz = Vec2::new(
                    ui.available_width().max(120.0),
                    if compact { 82.0 } else { 128.0 },
                );
                let (rect, _) = ui.allocate_exact_size(sz, egui::Sense::hover());
                let painter = ui.painter_at(rect);
                let center = rect.center();
                let radius = (rect.width().min(rect.height()) * 0.42).max(20.0);
                let start_rad = tile.config.pie_start_angle.to_radians();
                let end_rad = tile.config.pie_end_angle.to_radians();
                let total_sweep = (end_rad - start_rad).abs().max(0.2);

                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(10.0, Color32::from_rgba_unmultiplied(120, 140, 160, 38)),
                );

                let denom = tile
                    .config
                    .total_sensors
                    .first()
                    .and_then(|ts| ts.resolve_metric(&self.snapshot))
                    .and_then(|m| match m.reading {
                        MetricReading::Measured { value, .. } if value > 0.0 => Some(value),
                        _ => None,
                    })
                    .unwrap_or(100.0);

                let mut cur_angle = start_rad;
                let mut total_val = 0.0_f64;
                let mut legend = Vec::new();
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    let col = self.sensor_accent(tile, sp, i, accent);
                    let v = match sp.resolve_metric(&self.snapshot).map(|m| m.reading) {
                        Some(MetricReading::Measured { value, .. }) if value.is_finite() => {
                            value.max(0.0)
                        }
                        _ => 0.0,
                    };
                    total_val += v;
                    let slice_frac = (v / denom).clamp(0.0, 1.0) as f32;
                    let sweep =
                        (slice_frac * total_sweep).min((start_rad + total_sweep) - cur_angle);
                    if sweep > 0.02 {
                        let steps = ((sweep * 24.0).ceil() as usize).max(2);
                        let mut pts = Vec::with_capacity(steps + 1);
                        for k in 0..=steps {
                            let a = cur_angle + sweep * (k as f32 / steps as f32);
                            pts.push(egui::Pos2::new(
                                center.x + a.cos() * radius,
                                center.y + a.sin() * radius,
                            ));
                        }
                        painter.add(egui::Shape::line(pts, Stroke::new(10.0, col)));
                        cur_angle += sweep;
                    }
                    legend.push((lbl.clone(), col, v));
                }
                let center_font = if self.app.theme.effective_instrument_style()
                    == nexus_core::InstrumentStyle::RetroVfd
                {
                    FontId::new(TEXT_SECTION, FontFamily::Name("led".into()))
                } else {
                    FontId::monospace(TEXT_SECTION)
                };
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    format!("{total_val:.0}%"),
                    center_font,
                    accent,
                );
                if tile.config.show_legend && !compact {
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, col, v) in legend.iter().take(6) {
                            ui.colored_label(*col, format!("* {lbl}: {v:.1}"));
                        }
                    });
                }
            }
            FaceKind::ColorGrid => {
                let cols = usize::from(tile.config.grid_columns.clamp(2, 8));
                egui::Grid::new(format!("color_grid_{}", tile.id))
                    .num_columns(cols)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        for (idx, (sp, lbl)) in expanded.iter().enumerate() {
                            let val = sp.resolve_value_with_hw(&self.snapshot, hw);
                            let frac = val
                                .as_ref()
                                .and_then(|v| v.normalized_fraction(100.0))
                                .unwrap_or(0.0) as f32;
                            let base_col = self.sensor_accent(tile, sp, idx, accent);
                            let fill = Color32::from_rgba_unmultiplied(
                                base_col.r(),
                                base_col.g(),
                                base_col.b(),
                                (35.0 + frac * 185.0).clamp(35.0, 220.0) as u8,
                            );
                            egui::Frame::new()
                                .fill(fill)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(4.0)
                                .show(ui, |ui| {
                                    ui.label(RichText::new(lbl.as_str()).small().strong());
                                    ui.label(
                                        RichText::new(
                                            val.map(|v| v.format_display("%"))
                                                .unwrap_or_else(|| "n/a".into()),
                                        )
                                        .small(),
                                    );
                                });
                            if (idx + 1).is_multiple_of(cols) {
                                ui.end_row();
                            }
                        }
                    });
            }
            FaceKind::FaceGrid => {
                let nested = if tile.config.nested_face.properties().allows_in_face_grid {
                    tile.config.nested_face
                } else {
                    FaceKind::VfdSegmentedMeter
                };
                let cols = usize::from(tile.config.grid_columns.clamp(1, 6));
                egui::Grid::new(format!("face_grid_{}", tile.id))
                    .num_columns(cols)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for (idx, item) in expanded.iter().enumerate() {
                            ui.group(|ui| {
                                ui.label(
                                    RichText::new(item.1.as_str())
                                        .small()
                                        .strong()
                                        .color(accent),
                                );
                                let sub = std::slice::from_ref(item);
                                self.draw_tile_face_body(
                                    ui, tile, nested, sub, positional, accent, true,
                                );
                            });
                            if (idx + 1).is_multiple_of(cols) {
                                ui.end_row();
                            }
                        }
                    });
            }
            FaceKind::ProcessorClusterGrid => {
                let sp = &self.snapshot.hardware_telemetry.soc_power;
                ui.label(format!(
                    "P-Cores ({}): {} ({}) | E-Cores ({}): {} ({}) | Package: {}",
                    self.snapshot.system.performance_core_count,
                    sp.p_cluster_active_residency_percent
                        .format_with_unit(1, "%"),
                    sp.p_cluster_mhz.format_with_unit(0, "MHz"),
                    self.snapshot.system.efficiency_core_count,
                    sp.e_cluster_active_residency_percent
                        .format_with_unit(1, "%"),
                    sp.e_cluster_mhz.format_with_unit(0, "MHz"),
                    sp.package_watts.format_with_unit(1, "W"),
                ));
            }
            FaceKind::DiskOceanMetaballs => {
                let _ =
                    self.embed_disk_shader_with_mode(ui, Vec2::new(ui.available_width(), 145.0), 1);
            }
            FaceKind::DiskDefragBlocks => {
                let _ =
                    self.embed_disk_shader_with_mode(ui, Vec2::new(ui.available_width(), 145.0), 2);
            }
            FaceKind::VectorTunnelTempest => {
                let sz = Vec2::new(ui.available_width(), 145.0);
                embed_wgsl_pass(
                    ui,
                    self.target_format,
                    sz,
                    ShaderPassKind::VectorTunnel {
                        time_sec: self.start_instant.elapsed().as_secs_f32(),
                        viewport: [sz.x.max(1.0), sz.y.max(1.0)],
                        edr_headroom: self.edr_headroom,
                    },
                );
            }
            FaceKind::KpiTextReadout => {
                let sp = expanded
                    .first()
                    .map(|(s, _)| s.clone())
                    .unwrap_or_else(|| SensorPath::new("soc", "package", "watts"));
                let unit = crate::pages::view::sensor_unit(&sp);
                let display = sp
                    .resolve_value_with_hw(&self.snapshot, hw)
                    .map(|v| format_sensor_value(&v, unit))
                    .unwrap_or_else(|| "Unavailable".to_string());
                let kpi_size = if compact { TEXT_SECTION } else { TEXT_TITLE };
                let kpi_font = if self.app.theme.effective_instrument_style()
                    == nexus_core::InstrumentStyle::RetroVfd
                {
                    FontId::new(kpi_size, FontFamily::Name("led".into()))
                } else {
                    crate::theme::spacing::font_semibold(kpi_size)
                };
                ui.label(RichText::new(display).font(kpi_font).color(accent));
            }
            FaceKind::HorizontalCompositionBar => {
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    if let Some(val) = sp.resolve_value_with_hw(&self.snapshot, hw) {
                        let col = self.sensor_accent(tile, sp, i, accent);
                        let frac = val.normalized_fraction(100.0).unwrap_or(0.0) as f32;
                        let txt = val.format_display("%");
                        ui.horizontal(|ui| {
                            ui.label(format!("{lbl}: {txt}"));
                        });
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width().max(80.0), 8.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(2),
                            Color32::from_rgb(12, 16, 22),
                        );
                        ui.painter().rect_filled(
                            Rect::from_min_size(r.min, Vec2::new(r.width() * frac, 8.0)),
                            CornerRadius::same(2),
                            col,
                        );
                    }
                }
            }
            FaceKind::ProcessTable => {
                let rows = self.app.process_table.build_rows(&self.snapshot);
                egui::Grid::new(format!("tile_proc_{}", tile.id))
                    .num_columns(4)
                    .striped(true)
                    .spacing([10.0, 0.0])
                    .min_row_height(self.app.theme.density.row_height())
                    .show(ui, |ui| {
                        ui.label(RichText::new("PID").small().strong().color(accent));
                        ui.label(RichText::new("Name").small().strong().color(accent));
                        ui.label(RichText::new("CPU %").small().strong().color(accent));
                        ui.label(RichText::new("Mem").small().strong().color(accent));
                        ui.end_row();
                        for r in rows.iter().take(6) {
                            ui.label(r.snapshot.key.pid.to_string());
                            ui.label(r.snapshot.name.as_str());
                            ui.label(r.snapshot.cpu_percent.format_with_unit(1, "%"));
                            ui.label(format!(
                                "{:.1} MiB",
                                metric_mib(&r.snapshot.phys_footprint_bytes)
                            ));
                            ui.end_row();
                        }
                    });
            }
            FaceKind::ApplicationsTable => {
                self.platform_cache.poll_async_workers();
                if self.platform_cache.installed_apps.is_empty()
                    && !self.platform_cache.apps_loading
                {
                    self.platform_cache.trigger_apps_refresh();
                }
                if self.platform_cache.installed_apps.is_empty() {
                    ui.label("Scanning installed applications...");
                } else {
                    egui::Grid::new(format!("tile_apps_{}", tile.id))
                        .num_columns(5)
                        .striped(true)
                        .spacing([10.0, 0.0])
                        .min_row_height(self.app.theme.density.row_height())
                        .show(ui, |ui| {
                            ui.label(RichText::new("App").small().strong().color(accent));
                            ui.label(RichText::new("Version").small().strong().color(accent));
                            ui.label(RichText::new("CPU %").small().strong().color(accent));
                            ui.label(RichText::new("Mem").small().strong().color(accent));
                            ui.label(RichText::new("Size").small().strong().color(accent));
                            ui.end_row();
                            for app in self.platform_cache.installed_apps.iter().take(6) {
                                let usage = self.platform_cache.app_live_usage.get(&app.path);
                                let cpu_pct = usage.map_or(0.0, |u| u.cpu_percent);
                                let mem_b = usage.map_or(0, |u| u.memory_bytes);
                                ui.label(app.name.as_str());
                                ui.label(app.version.as_str());
                                ui.label(format!("{cpu_pct:.1}%"));
                                ui.label(format_bytes(mem_b));
                                ui.label(
                                    app.size_bytes
                                        .map(format_bytes)
                                        .unwrap_or_else(|| "...".into()),
                                );
                                ui.end_row();
                            }
                        });
                }
            }
        }
    }

    fn draw_performance_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        hig_view_header(
            ui,
            "Performance Telemetry Studio",
            "Live subsystem telemetry across processor tiers, memory, storage, network, GPU, ANE, energy, and thermals.",
            accent,
        );

        let plat = HostPlatform::current();
        if self.platform_cache.volumes.is_empty() {
            self.platform_cache.volumes = collect_mounted_volumes();
        }
        if self.perf_subtab == PerfSubTab::Disks
            && self.storage_inspector.is_empty()
            && !self.storage_inspector_loading
        {
            self.storage_inspector_loading = true;
            let slot = Arc::clone(&self.storage_inspector_slot);
            std::thread::spawn(move || {
                let data = collect_storage_inspector();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
            });
        }

        let disk_read_mbs =
            sum_measured_metrics(self.snapshot.disks.iter().map(|d| &d.read_bytes_per_sec))
                .map(|b| b / (1024.0 * 1024.0));
        let disk_write_mbs =
            sum_measured_metrics(self.snapshot.disks.iter().map(|d| &d.write_bytes_per_sec))
                .map(|b| b / (1024.0 * 1024.0));
        let disk_total_str = match (disk_read_mbs, disk_write_mbs) {
            (Some(r), Some(w)) => format!("{:.1} MB/s", r + w),
            (Some(r), None) => format!("{r:.1} MB/s"),
            (None, Some(w)) => format!("{w:.1} MB/s"),
            (None, None) => "N/A".to_string(),
        };
        let net_down_mbps =
            sum_measured_metrics(self.snapshot.networks.iter().map(|n| &n.rx_bytes_per_sec))
                .map(|b| b * 8.0 / 1_000_000.0);
        let net_up_mbps =
            sum_measured_metrics(self.snapshot.networks.iter().map(|n| &n.tx_bytes_per_sec))
                .map(|b| b * 8.0 / 1_000_000.0);
        let net_total_str = match (net_down_mbps, net_up_mbps) {
            (Some(d), Some(u)) => {
                let total = d + u;
                if total < 1.0 {
                    format!("{:.0} KB/s", total * 125.0)
                } else {
                    format!("{total:.1} Mbps")
                }
            }
            _ => "N/A".to_string(),
        };

        let scroll_once = std::mem::take(&mut self.scroll_to_perf_subtab);
        let content_h = (ui.available_height() - 4.0).max(240.0);
        let avail_w = ui.available_width().max(420.0);
        let rail_w = 215.0_f32.min((avail_w * 0.34).max(175.0));

        ui.allocate_ui_with_layout(
            Vec2::new(avail_w, content_h),
            egui::Layout::left_to_right(egui::Align::TOP),
            |ui| {
                // Left master rail
                ui.allocate_ui_with_layout(
                    Vec2::new(rail_w, content_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let sp = &self.snapshot.hardware_telemetry.soc_power;
                        let th = &self.snapshot.hardware_telemetry.thermals;
                        egui::ScrollArea::vertical()
                            .id_salt("perf_master_rail_scroll")
                            .max_height(content_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_min_width(rail_w);
                                for tab in PerfSubTab::ALL {
                                    let selected = self.perf_subtab == tab;
                                    let (headline, tab_col, spark, scale_100) = match tab {
                                        PerfSubTab::Cpu => (
                                            self.snapshot
                                                .system
                                                .cpu_percent
                                                .format_with_unit(1, "%"),
                                            accent,
                                            &self.perf_cpu_sparkline,
                                            true,
                                        ),
                                        PerfSubTab::Memory => (
                                            format!(
                                                "{} ({})",
                                                format_metric_bytes(
                                                    &self.snapshot.system.mem_used_bytes
                                                ),
                                                self.snapshot
                                                    .system
                                                    .mem_used_percent
                                                    .format_with_unit(0, "%")
                                            ),
                                            hig_blue(ui),
                                            &self.perf_mem_sparkline,
                                            true,
                                        ),
                                        PerfSubTab::Disks => (
                                            disk_total_str.clone(),
                                            hig_amber(ui),
                                            &self.perf_disk_sparkline,
                                            false,
                                        ),
                                        PerfSubTab::Network => (
                                            net_total_str.clone(),
                                            hig_green(ui),
                                            &self.perf_net_sparkline,
                                            false,
                                        ),
                                        PerfSubTab::Gpu => (
                                            self.snapshot
                                                .system
                                                .gpu_utilization_percent
                                                .format_with_unit(1, "%"),
                                            hig_purple(ui),
                                            &self.perf_gpu_sparkline,
                                            true,
                                        ),
                                        PerfSubTab::Npu => {
                                            let (npu_txt, npu_scale) =
                                                match sp.ane_active_residency_percent.reading {
                                                    MetricReading::Measured { .. } => (
                                                        sp.ane_active_residency_percent
                                                            .format_with_unit(1, "%"),
                                                        true,
                                                    ),
                                                    _ => match sp.ane_watts.reading {
                                                        MetricReading::Measured { .. } => (
                                                            sp.ane_watts.format_with_unit(2, "W"),
                                                            false,
                                                        ),
                                                        _ => ("Unavailable".to_string(), true),
                                                    },
                                                };
                                            (
                                                npu_txt,
                                                hig_blue(ui),
                                                &self.perf_npu_sparkline,
                                                npu_scale,
                                            )
                                        }
                                        PerfSubTab::Energy => (
                                            sp.package_watts.format_with_unit(1, "W"),
                                            hig_amber(ui),
                                            &self.perf_energy_sparkline,
                                            false,
                                        ),
                                        PerfSubTab::Thermals => {
                                            let t_col = match measured_opt(&th.max_die_celsius) {
                                                Some(t) if t > 85.0 => hig_red(ui),
                                                Some(t) if t >= 65.0 => hig_amber(ui),
                                                _ => hig_green(ui),
                                            };
                                            (
                                                th.max_die_celsius.format_with_unit(1, "°C"),
                                                t_col,
                                                &self.perf_thermal_sparkline,
                                                false,
                                            )
                                        }
                                    };

                                    let fill = if selected {
                                        Color32::from_rgba_unmultiplied(
                                            tab_col.r(),
                                            tab_col.g(),
                                            tab_col.b(),
                                            if ui.visuals().dark_mode { 38 } else { 26 },
                                        )
                                    } else {
                                        ui.visuals().extreme_bg_color
                                    };
                                    let stroke = if selected {
                                        Stroke::new(
                                            1.25,
                                            Color32::from_rgba_unmultiplied(
                                                tab_col.r(),
                                                tab_col.g(),
                                                tab_col.b(),
                                                160,
                                            ),
                                        )
                                    } else {
                                        ui.visuals().widgets.noninteractive.bg_stroke
                                    };
                                    let frame_resp = egui::Frame::new()
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 7))
                                        .show(ui, |ui| {
                                            ui.set_min_width((rail_w - 22.0).max(140.0));
                                            ui.horizontal(|ui| {
                                                let (dot_rect, _) = ui.allocate_exact_size(
                                                    Vec2::new(6.0, 14.0),
                                                    egui::Sense::hover(),
                                                );
                                                if selected {
                                                    ui.painter().rect_filled(
                                                        dot_rect,
                                                        CornerRadius::same(3),
                                                        tab_col,
                                                    );
                                                } else {
                                                    ui.painter().circle_filled(
                                                        dot_rect.center(),
                                                        3.0,
                                                        tab_col,
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(tab.label_for(plat))
                                                        .font(FontId::proportional(TEXT_BODY))
                                                        .strong()
                                                        .color(if selected {
                                                            ui.visuals().strong_text_color()
                                                        } else {
                                                            ui.visuals().text_color()
                                                        }),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&headline)
                                                                .font(FontId::proportional(
                                                                    TEXT_CAPTION,
                                                                ))
                                                                .strong()
                                                                .color(tab_col),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(4.0);
                                            draw_mini_sparkline_f32(
                                                ui,
                                                spark,
                                                Vec2::new(ui.available_width().max(110.0), 18.0),
                                                scale_100,
                                                tab_col,
                                            );
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if frame_resp.clicked() {
                                        self.perf_subtab = tab;
                                        self.scroll_to_perf_subtab = true;
                                    }
                                    ui.add_space(SPACE_XS);
                                }
                            });
                    },
                );

                ui.add_space(SPACE_SM);

                // Right detail canvas
                let detail_w = ui.available_width().max(260.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(detail_w, content_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let mut detail_scroll = egui::ScrollArea::vertical()
                            .id_salt("perf_detail_canvas_scroll")
                            .max_height(content_h)
                            .auto_shrink([false, false]);
                        if scroll_once {
                            detail_scroll = detail_scroll.vertical_scroll_offset(0.0);
                        }
                        detail_scroll.show(ui, |ui| {
                            ui.set_min_width(detail_w - 6.0);
                            self.draw_performance_detail_pane(
                                ui,
                                self.perf_subtab,
                                scroll_once,
                                accent,
                                disk_read_mbs,
                                disk_write_mbs,
                                net_down_mbps,
                                net_up_mbps,
                            );
                        });
                    },
                );
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_performance_detail_pane(
        &mut self,
        ui: &mut egui::Ui,
        subtab: PerfSubTab,
        scroll_once: bool,
        accent: Color32,
        disk_read_mbs: Option<f64>,
        disk_write_mbs: Option<f64>,
        net_down_mbps: Option<f64>,
        net_up_mbps: Option<f64>,
    ) {
        let plat = HostPlatform::current();
        let sp = &self.snapshot.hardware_telemetry.soc_power;
        let th = &self.snapshot.hardware_telemetry.thermals;
        let hw = self.platform_cache.ensure_hardware().clone();

        match subtab {
            PerfSubTab::Cpu => {
                let latest_user = self
                    .perf_cpu_user_history
                    .samples
                    .back()
                    .and_then(|s| s.value);
                let latest_sys = self
                    .perf_cpu_sys_history
                    .samples
                    .back()
                    .and_then(|s| s.value);
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    self.snapshot.system.cpu_percent.provenance.source,
                    "Mach + IOReport",
                );

                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Processor Telemetry (CPU)",
                        "Real-time CPU utilization across all logical cores with 4-band non-linear history.",
                        prov_badge,
                        accent,
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Total: {}",
                                self.snapshot.system.cpu_percent.format_with_unit(1, "%")
                            ),
                            accent,
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "User: {}",
                                latest_user.map_or_else(
                                    || self
                                        .snapshot
                                        .system
                                        .cpu_user_percent
                                        .format_with_unit(1, "%"),
                                    |v| format!("{v:.1}%")
                                )
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "System: {}",
                                latest_sys.map_or_else(
                                    || self
                                        .snapshot
                                        .system
                                        .cpu_kernel_percent
                                        .format_with_unit(1, "%"),
                                    |v| format!("{v:.1}%")
                                )
                            ),
                            hig_red(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "Load Avg: {} / {} / {}",
                                self.snapshot.system.load_avg_1m.format_with_unit(2, ""),
                                self.snapshot.system.load_avg_5m.format_with_unit(2, ""),
                                self.snapshot.system.load_avg_15m.format_with_unit(2, "")
                            ),
                            hig_gray(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Processes: {}", self.snapshot.processes.len()),
                            hig_green(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let cpu_series = [
                        ("Total CPU", accent, &self.app.cpu_history),
                        (
                            "User",
                            Color32::from_rgb(10, 132, 255),
                            &self.perf_cpu_user_history,
                        ),
                        (
                            "System",
                            Color32::from_rgb(255, 69, 58),
                            &self.perf_cpu_sys_history,
                        ),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &cpu_series,
                        accent,
                        160.0,
                        true,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        false,
                        0.0,
                        100.0,
                        "%",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                // Apple M6 3-tier / cluster core topology summary
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let levels = if !self.snapshot.system.perf_levels.is_empty() {
                        self.snapshot.system.perf_levels.as_slice()
                    } else {
                        hw.perf_levels.as_slice()
                    };
                    let topo_summary = if !levels.is_empty() {
                        format_perf_levels(levels)
                    } else {
                        format!(
                            "{}P + {}E",
                            self.snapshot.system.performance_core_count,
                            self.snapshot.system.efficiency_core_count
                        )
                    };
                    hig_card_header_with_pill(
                        ui,
                        "Core Topology & Cluster Activity",
                        &format!("{} ({topo_summary})", hw.chip_model),
                        if levels.len() >= 3 {
                            "3-Tier Topology"
                        } else {
                            "Cluster Topology"
                        },
                        hig_blue(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if !levels.is_empty() {
                            for (i, lvl) in levels.iter().enumerate() {
                                let col = match i {
                                    0 => hig_purple(ui),
                                    1 => hig_blue(ui),
                                    _ => hig_green(ui),
                                };
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "{} {} ({} logical)",
                                        lvl.physical_cores, lvl.name, lvl.logical_cores
                                    ),
                                    col,
                                );
                            }
                        } else {
                            hig_status_pill(
                                ui,
                                &format!(
                                    "{} Performance",
                                    self.snapshot.system.performance_core_count
                                ),
                                hig_blue(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "{} Efficiency",
                                    self.snapshot.system.efficiency_core_count
                                ),
                                hig_green(ui),
                            );
                        }
                        if plat.is_macos() {
                            hig_status_pill(
                                ui,
                                &format!(
                                    "P-Cluster: {} ({})",
                                    sp.p_cluster_mhz.format_with_unit(0, "MHz"),
                                    sp.p_cluster_active_residency_percent
                                        .format_with_unit(1, "%")
                                ),
                                hig_blue(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "E-Cluster: {} ({})",
                                    sp.e_cluster_mhz.format_with_unit(0, "MHz"),
                                    sp.e_cluster_active_residency_percent
                                        .format_with_unit(1, "%")
                                ),
                                hig_green(ui),
                            );
                        }
                    });
                    ui.add_space(SPACE_SM);

                    if self.snapshot.system.cores.is_empty() {
                        ui.label("Per-core processor telemetry is pending warm-up.");
                    } else {
                        let avail_w = ui.available_width();
                        let core_cols = ((avail_w + 10.0) / 172.0).floor().clamp(2.0, 5.0) as usize;
                        egui::Grid::new("per_core_grid")
                            .num_columns(core_cols)
                            .spacing([10.0, 10.0])
                            .show(ui, |ui| {
                                for (idx, core) in self.snapshot.system.cores.iter().enumerate() {
                                    let (cluster_tag, cluster_col) = match core.class {
                                        LogicalProcessorClass::Efficiency => {
                                            ("Efficiency", hig_green(ui))
                                        }
                                        LogicalProcessorClass::Performance => {
                                            ("Performance", hig_blue(ui))
                                        }
                                        LogicalProcessorClass::Unknown => ("Core", hig_gray(ui)),
                                    };
                                    let pct_opt = measured_opt(&core.total_percent);
                                    let pct_frac =
                                        (pct_opt.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
                                    let pct_text = core.total_percent.format_with_unit(1, "%");
                                    let val_col = if pct_opt.is_some_and(|v| v >= 85.0) {
                                        hig_red(ui)
                                    } else if pct_opt.is_some_and(|v| v >= 55.0) {
                                        hig_amber(ui)
                                    } else {
                                        cluster_col
                                    };

                                    crate::desktop_views::hig_inner_tile(ui, SPACE_MD, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_min_width(134.0);
                                            ui.set_max_width(160.0);
                                            ui.label(
                                                RichText::new(format!(
                                                    "Core {} · {cluster_tag}",
                                                    core.core_index + 1
                                                ))
                                                .font(FontId::proportional(TEXT_BODY))
                                                .strong(),
                                            );
                                            ui.add_space(SPACE_XS);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&pct_text)
                                                        .font(FontId::proportional(TEXT_SECTION))
                                                        .strong()
                                                        .color(val_col),
                                                );
                                                let badge = match core.class {
                                                    LogicalProcessorClass::Efficiency => "E",
                                                    LogicalProcessorClass::Performance => "P",
                                                    LogicalProcessorClass::Unknown => "C",
                                                };
                                                hig_status_pill(ui, badge, cluster_col);
                                            });
                                            ui.add_space(SPACE_XS);
                                            draw_hig_progress_bar(
                                                ui, 126.0, 6.0, pct_frac, val_col,
                                            );
                                            if let Some(spark) = self
                                                .perf_core_sparklines
                                                .get(core.core_index as usize)
                                            {
                                                ui.add_space(SPACE_XS);
                                                draw_inline_sparkline(
                                                    ui,
                                                    spark,
                                                    true,
                                                    "",
                                                    cluster_col,
                                                );
                                            }
                                        });
                                    });
                                    if (idx + 1).is_multiple_of(core_cols) {
                                        ui.end_row();
                                    }
                                }
                            });
                    }
                });
            }

            PerfSubTab::Memory => {
                let mem_pct = measured_opt(&self.snapshot.system.mem_used_percent);
                let (pres_lbl, pres_col) = match mem_pct {
                    Some(m) if m > 88.0 => ("High", hig_red(ui)),
                    Some(m) if m >= 75.0 => ("Moderate", hig_amber(ui)),
                    _ => ("Normal", hig_green(ui)),
                };
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    self.snapshot.system.mem_used_percent.provenance.source,
                    "Mach vm_statistics64",
                );
                let total_b = measured_zero(&self.snapshot.system.mem_total_bytes).max(1.0);
                let active_b = measured_zero(&self.snapshot.system.mem_active_bytes);
                let wired_b = measured_zero(&self.snapshot.system.mem_wired_bytes);
                let comp_b = measured_zero(&self.snapshot.system.mem_compressed_bytes);
                let cached_b = measured_zero(&self.snapshot.system.mem_cached_files_bytes);
                let free_b = measured_zero(&self.snapshot.system.mem_free_bytes);
                let cached_free_b = cached_b + free_b;

                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        if plat.is_macos() {
                            "Unified Memory & Swap Pressure"
                        } else {
                            "Physical Memory & Swap Pressure"
                        },
                        "Physical RAM allocation across apps, kernel wired memory, compression, and disk swap.",
                        prov_badge,
                        hig_blue(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, &format!("Pressure: {pres_lbl}"), pres_col);
                        hig_status_pill(
                            ui,
                            &format!(
                                "Used: {} ({})",
                                format_metric_bytes(&self.snapshot.system.mem_used_bytes),
                                self.snapshot
                                    .system
                                    .mem_used_percent
                                    .format_with_unit(1, "%")
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Total RAM: {}", format_bytes(total_b as u64)),
                            hig_gray(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "Swap: {} / {}",
                                format_metric_bytes(&self.snapshot.system.swap_used_bytes),
                                format_metric_bytes(&self.snapshot.system.swap_total_bytes)
                            ),
                            hig_amber(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let mem_segs = [
                        ("App Memory", active_b, hig_blue(ui)),
                        ("Wired", wired_b, hig_amber(ui)),
                        ("Compressed", comp_b, hig_purple(ui)),
                        ("Cached / Free", cached_free_b, hig_green(ui)),
                    ];
                    draw_stacked_bar(ui, ui.available_width(), 18.0, 5, &mem_segs, total_b);
                    ui.add_space(SPACE_SM);
                    let mem_series = [("Memory Used %", hig_blue(ui), &self.perf_mem_history)];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &mem_series,
                        accent,
                        155.0,
                        true,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        false,
                        0.0,
                        100.0,
                        "%",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Memory Allocation Breakdown",
                        "Live page-pool accounting and swap usage.",
                        accent,
                    );
                    let rows = [
                        (
                            "Active / App Memory",
                            format_bytes(active_b as u64),
                            active_b / total_b,
                            hig_blue(ui),
                        ),
                        (
                            "Wired (Kernel / Unpageable)",
                            format_bytes(wired_b as u64),
                            wired_b / total_b,
                            hig_amber(ui),
                        ),
                        (
                            "Compressed",
                            format_bytes(comp_b as u64),
                            comp_b / total_b,
                            hig_purple(ui),
                        ),
                        (
                            "Cached Files",
                            format_bytes(cached_b as u64),
                            cached_b / total_b,
                            hig_green(ui),
                        ),
                        (
                            "Free Pages",
                            format_bytes(free_b as u64),
                            free_b / total_b,
                            hig_gray(ui),
                        ),
                    ];
                    egui::Grid::new("perf_mem_breakdown_grid")
                        .num_columns(4)
                        .striped(true)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Pool").strong());
                            ui.label(RichText::new("Size").strong());
                            ui.label(RichText::new("Share").strong());
                            ui.label(RichText::new("Bar").strong());
                            ui.end_row();
                            for (name, val, frac, col) in rows {
                                ui.label(name);
                                ui.label(RichText::new(val).strong());
                                ui.label(format!("{:.1}%", (frac * 100.0).clamp(0.0, 100.0)));
                                draw_hig_progress_bar(
                                    ui,
                                    130.0,
                                    7.0,
                                    frac.clamp(0.0, 1.0) as f32,
                                    col,
                                );
                                ui.end_row();
                            }
                            ui.label("Swap Used / Total");
                            ui.label(format!(
                                "{} / {}",
                                format_metric_bytes(&self.snapshot.system.swap_used_bytes),
                                format_metric_bytes(&self.snapshot.system.swap_total_bytes)
                            ));
                            ui.label(
                                self.snapshot
                                    .system
                                    .swap_used_percent
                                    .format_with_unit(1, "%"),
                            );
                            ui.label(format!(
                                "Pressure: {}",
                                self.snapshot
                                    .system
                                    .system_pressure_percent
                                    .format_with_unit(1, "%")
                            ));
                            ui.end_row();
                        });
                });
            }

            PerfSubTab::Disks => {
                let prov_badge = self
                    .snapshot
                    .disks
                    .first()
                    .map_or("IOKit BlockStorage", |d| {
                        provenance_badge_label(
                            &self.snapshot,
                            d.read_bytes_per_sec.provenance.source,
                            "IOKit BlockStorage",
                        )
                    });
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Storage & Disk I/O",
                        "Aggregate block storage read/write throughput, per-device IOPS, and volume capacity.",
                        prov_badge,
                        hig_amber(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Read: {:.1} MB/s", disk_read_mbs.unwrap_or(0.0)),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Write: {:.1} MB/s", disk_write_mbs.unwrap_or(0.0)),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Devices: {}", self.snapshot.disks.len()),
                            hig_gray(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let disk_series = [
                        ("Disk Read", hig_blue(ui), &self.perf_disk_read_history),
                        ("Disk Write", hig_amber(ui), &self.perf_disk_write_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "Disk Throughput (MB/s)",
                        &disk_series,
                        accent,
                        155.0,
                        true,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        " MB/s",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Block Devices & Volumes",
                        "Live per-device throughput counters and SMART/mount metadata.",
                        accent,
                    );
                    if self.snapshot.disks.is_empty() && self.storage_inspector.is_empty() {
                        ui.label("No active storage device telemetry in snapshot.");
                    } else if !self.snapshot.disks.is_empty() {
                        egui::ScrollArea::horizontal()
                            .id_salt("perf_disks_table_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("perf_disks_table")
                                    .num_columns(6)
                                    .striped(true)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Device").strong());
                                        ui.label(RichText::new("Read / s").strong());
                                        ui.label(RichText::new("Write / s").strong());
                                        ui.label(RichText::new("Total Read / Write").strong());
                                        ui.label(RichText::new("Total Ops (R/W)").strong());
                                        ui.label(RichText::new("Root Used").strong());
                                        ui.end_row();
                                        for d in &self.snapshot.disks {
                                            ui.label(RichText::new(d.bsd_name.as_str()).strong());
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&d.read_bytes_per_sec)
                                            ));
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&d.write_bytes_per_sec)
                                            ));
                                            ui.label(format!(
                                                "{} / {}",
                                                format_metric_bytes(&d.read_bytes_total),
                                                format_metric_bytes(&d.write_bytes_total)
                                            ));
                                            ui.label(format!(
                                                "{} / {}",
                                                d.read_ops_total.format_with_unit(0, ""),
                                                d.write_ops_total.format_with_unit(0, "")
                                            ));
                                            ui.label(d.root_used_percent.format_with_unit(1, "%"));
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                    if !self.storage_inspector.is_empty() {
                        ui.add_space(SPACE_SM);
                        egui::ScrollArea::horizontal()
                            .id_salt("perf_storage_insp_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("perf_storage_insp_grid")
                                    .num_columns(5)
                                    .striped(true)
                                    .spacing([14.0, 5.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Model").strong());
                                        ui.label(RichText::new("Protocol").strong());
                                        ui.label(RichText::new("SMART").strong());
                                        ui.label(RichText::new("Mount").strong());
                                        ui.label(RichText::new("Free / Total").strong());
                                        ui.end_row();
                                        for dev in &self.storage_inspector {
                                            ui.label(format!(
                                                "{} [{}]",
                                                dev.model_name, dev.bsd_name
                                            ));
                                            ui.label(dev.protocol.as_str());
                                            let smart_col = if dev
                                                .smart_status
                                                .eq_ignore_ascii_case("verified")
                                                || dev.smart_status.eq_ignore_ascii_case("ok")
                                            {
                                                hig_green(ui)
                                            } else {
                                                hig_gray(ui)
                                            };
                                            hig_status_pill(
                                                ui,
                                                dev.smart_status.as_str(),
                                                smart_col,
                                            );
                                            ui.label(dev.mount_point.as_deref().unwrap_or("-"));
                                            ui.label(format!(
                                                "{} / {}",
                                                format_bytes(dev.available_bytes),
                                                format_bytes(dev.total_bytes)
                                            ));
                                            ui.end_row();
                                        }
                                    });
                            });
                    } else if !self.platform_cache.volumes.is_empty() {
                        ui.add_space(SPACE_SM);
                        for v in self.platform_cache.volumes.iter().take(6) {
                            ui.label(format!(
                                "Mount {} ({}): {} free / {}",
                                v.mount_point,
                                v.filesystem,
                                format_metric_bytes(&v.available_bytes),
                                format_metric_bytes(&v.total_bytes)
                            ));
                        }
                    }
                });
            }

            PerfSubTab::Network => {
                let prov_badge = self
                    .snapshot
                    .networks
                    .first()
                    .map_or("sysctl / if_data", |n| {
                        provenance_badge_label(
                            &self.snapshot,
                            n.rx_bytes_per_sec.provenance.source,
                            "sysctl / if_data",
                        )
                    });
                let primary_ip = self
                    .platform_cache
                    .primary_ip
                    .as_deref()
                    .unwrap_or("Unavailable");
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Network Interfaces & Bandwidth",
                        "Live receive/transmit throughput and cumulative packet counters per interface.",
                        prov_badge,
                        hig_green(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Download: {:.2} Mbps", net_down_mbps.unwrap_or(0.0)),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Upload: {:.2} Mbps", net_up_mbps.unwrap_or(0.0)),
                            hig_purple(ui),
                        );
                        hig_status_pill(ui, &format!("Primary IP: {primary_ip}"), hig_blue(ui));
                        hig_status_pill(
                            ui,
                            &format!("Interfaces: {}", self.snapshot.networks.len()),
                            hig_gray(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let net_series = [
                        ("Net Down", hig_green(ui), &self.perf_net_down_history),
                        ("Net Up", hig_purple(ui), &self.perf_net_up_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "Network Throughput (Mbps)",
                        &net_series,
                        accent,
                        155.0,
                        true,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        " Mbps",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Per-Interface Breakdown",
                        "Live transfer rates and cumulative byte totals.",
                        accent,
                    );
                    if self.snapshot.networks.is_empty() {
                        ui.label("No active network interface telemetry in snapshot.");
                    } else {
                        let first_active_iface = self
                            .snapshot
                            .networks
                            .iter()
                            .find(|n| {
                                !n.interface.starts_with("lo")
                                    && (measured_zero(&n.rx_bytes_total) > 0.0
                                        || measured_zero(&n.tx_bytes_total) > 0.0)
                            })
                            .map(|n| n.interface.as_str());
                        egui::ScrollArea::horizontal()
                            .id_salt("perf_net_table_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("perf_net_table")
                                    .num_columns(6)
                                    .striped(true)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Interface").strong());
                                        ui.label(RichText::new("Address").strong());
                                        ui.label(RichText::new("RX / sec").strong());
                                        ui.label(RichText::new("TX / sec").strong());
                                        ui.label(RichText::new("Total RX").strong());
                                        ui.label(RichText::new("Total TX").strong());
                                        ui.end_row();
                                        for net in &self.snapshot.networks {
                                            let ip_display = if net.interface.starts_with("lo") {
                                                "127.0.0.1"
                                            } else if first_active_iface
                                                == Some(net.interface.as_str())
                                            {
                                                self.platform_cache
                                                    .primary_ip
                                                    .as_deref()
                                                    .unwrap_or("-")
                                            } else {
                                                "-"
                                            };
                                            ui.label(
                                                RichText::new(net.interface.as_str()).strong(),
                                            );
                                            ui.label(ip_display);
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&net.rx_bytes_per_sec)
                                            ));
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&net.tx_bytes_per_sec)
                                            ));
                                            ui.label(format_metric_bytes(&net.rx_bytes_total));
                                            ui.label(format_metric_bytes(&net.tx_bytes_total));
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                });
            }

            PerfSubTab::Gpu => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    self.snapshot
                        .system
                        .gpu_utilization_percent
                        .provenance
                        .source,
                    "IOReport GPU",
                );
                let gpu_cores_str = hw.gpu_cores.map_or_else(
                    || {
                        self.snapshot
                            .system
                            .gpu_core_count
                            .format_with_unit(0, " cores")
                    },
                    |c| format!("{c} cores"),
                );
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Graphics Processor (GPU)",
                        &format!("{} ({gpu_cores_str})", self.snapshot.system.gpu_model),
                        prov_badge,
                        hig_purple(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Utilization: {}",
                                self.snapshot
                                    .system
                                    .gpu_utilization_percent
                                    .format_with_unit(1, "%")
                            ),
                            hig_purple(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Clock: {}", sp.gpu_clock_mhz.format_with_unit(0, "MHz")),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("GPU Power: {}", sp.gpu_watts.format_with_unit(2, "W")),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "In-Use VRAM: {}",
                                format_metric_bytes(&self.snapshot.system.gpu_in_use_memory_bytes)
                            ),
                            hig_blue(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let gpu_series = [
                        ("GPU Active %", hig_purple(ui), "%", &self.perf_gpu_history),
                        (
                            "GPU Power",
                            hig_amber(ui),
                            " W",
                            &self.perf_gpu_watts_history,
                        ),
                    ];
                    draw_multi_series_history_canvas_with_units(
                        ui,
                        "",
                        &gpu_series,
                        accent,
                        160.0,
                        true,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "GPU Hardware & Telemetry Provenance",
                        "Accelerator memory residency, clock, and media engine block activity.",
                        accent,
                    );
                    egui::Grid::new("perf_gpu_details_grid")
                        .num_columns(2)
                        .striped(true)
                        .spacing([18.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Adapter Model");
                            ui.label(
                                RichText::new(self.snapshot.system.gpu_model.as_str()).strong(),
                            );
                            ui.end_row();
                            ui.label("Shader / Execution Cores");
                            ui.label(&gpu_cores_str);
                            ui.end_row();
                            ui.label("Memory In-Use / Allocated");
                            ui.label(format!(
                                "{} / {}",
                                format_metric_bytes(&self.snapshot.system.gpu_in_use_memory_bytes),
                                format_metric_bytes(&self.snapshot.system.gpu_alloc_memory_bytes)
                            ));
                            ui.end_row();
                            ui.label("Telemetry Source");
                            ui.label(
                                self.snapshot.source_name(
                                    self.snapshot
                                        .system
                                        .gpu_utilization_percent
                                        .provenance
                                        .source,
                                ),
                            );
                            ui.end_row();
                        });
                    if !sp.media_blocks.is_empty() {
                        ui.add_space(SPACE_SM);
                        ui.label(RichText::new("Media Engine Blocks").strong());
                        ui.horizontal_wrapped(|ui| {
                            for block in &sp.media_blocks {
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "{}: {}",
                                        block.label,
                                        block.active_residency_percent.format_with_unit(1, "%")
                                    ),
                                    hig_blue(ui),
                                );
                            }
                        });
                    }
                });
            }

            PerfSubTab::Npu => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    sp.ane_active_residency_percent.provenance.source,
                    "IOReport ANE",
                );
                let residency_opt = measured_opt(&sp.ane_active_residency_percent);
                let watts_opt = measured_opt(&sp.ane_watts);
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        if plat.is_macos() {
                            "Apple Neural Engine (ANE)"
                        } else {
                            "Neural Processing Unit (NPU)"
                        },
                        "Dedicated matrix accelerator residency and power draw for on-device ML workloads.",
                        prov_badge,
                        hig_blue(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Residency: {}",
                                sp.ane_active_residency_percent.format_with_unit(1, "%")
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("ANE Power: {}", sp.ane_watts.format_with_unit(2, "W")),
                            hig_amber(ui),
                        );
                        let state_lbl = match (residency_opt, watts_opt) {
                            (Some(r), _) if r > 0.5 => ("Active", hig_green(ui)),
                            (_, Some(w)) if w > 0.05 => ("Active", hig_green(ui)),
                            (Some(_), _) | (_, Some(_)) => ("Idle", hig_gray(ui)),
                            (None, None) => ("Unavailable", hig_amber(ui)),
                        };
                        hig_status_pill(ui, state_lbl.0, state_lbl.1);
                    });
                    ui.add_space(SPACE_SM);
                    let npu_series = [
                        ("ANE Residency %", hig_blue(ui), "%", &self.perf_npu_history),
                        (
                            "ANE Power",
                            hig_amber(ui),
                            " W",
                            &self.perf_ane_watts_history,
                        ),
                    ];
                    draw_multi_series_history_canvas_with_units(
                        ui,
                        "",
                        &npu_series,
                        accent,
                        160.0,
                        true,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Neural Engine Telemetry Status",
                        "Honest hardware reporting when idle or unsupported.",
                        accent,
                    );
                    match (residency_opt, watts_opt) {
                        (None, None) => {
                            ui.label(
                                RichText::new("ANE / NPU telemetry is unavailable on this host or requires IOReport entitlements.")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        (r, w) if r.unwrap_or(0.0) <= 0.1 && w.unwrap_or(0.0) <= 0.05 => {
                            ui.label(
                                RichText::new("The Neural Engine is currently idle (0% active workload). Residency and power rise when CoreML or Metal ML inference runs.")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        _ => {
                            ui.label(format!(
                                "ANE active at {} drawing {}.",
                                sp.ane_active_residency_percent.format_with_unit(1, "%"),
                                sp.ane_watts.format_with_unit(2, "W")
                            ));
                        }
                    }
                });
            }

            PerfSubTab::Energy => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    sp.package_watts.provenance.source,
                    "IOReport Energy",
                );
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Energy & Power Rails",
                        "Package, CPU, GPU, ANE, and DRAM power draw from IOReport energy model channels.",
                        prov_badge,
                        hig_amber(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Package: {}", sp.package_watts.format_with_unit(1, "W")),
                            hig_red(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("CPU: {}", sp.cpu_watts.format_with_unit(1, "W")),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("GPU: {}", sp.gpu_watts.format_with_unit(1, "W")),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("ANE: {}", sp.ane_watts.format_with_unit(2, "W")),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("DRAM: {}", sp.dram_watts.format_with_unit(1, "W")),
                            hig_purple(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let energy_series = [
                        ("Package W", hig_red(ui), &self.perf_pkg_watts_history),
                        ("CPU W", hig_blue(ui), &self.perf_cpu_watts_history),
                        ("GPU W", hig_green(ui), &self.perf_gpu_watts_history),
                        ("ANE W", hig_amber(ui), &self.perf_ane_watts_history),
                        ("DRAM W", hig_purple(ui), &self.perf_dram_watts_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "SoC Power Rails (Watts)",
                        &energy_series,
                        accent,
                        160.0,
                        true,
                        42,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        " W",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Power Rail & DVFS Clock Breakdown",
                        "Instantaneous rail power draw and active DVFS clock frequencies.",
                        accent,
                    );
                    let max_rail_w = measured_zero(&sp.package_watts)
                        .max(
                            measured_zero(&sp.cpu_watts)
                                + measured_zero(&sp.gpu_watts)
                                + measured_zero(&sp.ane_watts)
                                + measured_zero(&sp.dram_watts),
                        )
                        .max(measured_zero(&sp.system_power_in_watts))
                        .max(20.0);
                    draw_power_rail_row(ui, "CPU Rail", &sp.cpu_watts, max_rail_w, hig_blue(ui));
                    draw_power_rail_row(ui, "GPU Rail", &sp.gpu_watts, max_rail_w, hig_green(ui));
                    if plat.is_macos() {
                        draw_power_rail_row(
                            ui,
                            "ANE Rail",
                            &sp.ane_watts,
                            max_rail_w,
                            hig_amber(ui),
                        );
                    }
                    draw_power_rail_row(
                        ui,
                        "DRAM Rail",
                        &sp.dram_watts,
                        max_rail_w,
                        hig_purple(ui),
                    );
                    draw_power_rail_row(
                        ui,
                        "Package Total",
                        &sp.package_watts,
                        max_rail_w,
                        hig_red(ui),
                    );
                    draw_power_rail_row(
                        ui,
                        "System Power In",
                        &sp.system_power_in_watts,
                        max_rail_w,
                        accent,
                    );
                    if plat.is_macos() {
                        ui.add_space(SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            hig_status_pill(
                                ui,
                                &format!(
                                    "P-Cluster: {}",
                                    sp.p_cluster_mhz.format_with_unit(0, "MHz")
                                ),
                                hig_blue(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "E-Cluster: {}",
                                    sp.e_cluster_mhz.format_with_unit(0, "MHz")
                                ),
                                hig_green(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "SoC Floor Residency: {}",
                                    sp.soc_floor_residency_percent.format_with_unit(1, "%")
                                ),
                                hig_gray(ui),
                            );
                        });
                    }
                });
            }

            PerfSubTab::Thermals => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    th.max_die_celsius.provenance.source,
                    "AppleSMC",
                );
                let die_c = measured_opt(&th.max_die_celsius);
                let die_col = match die_c {
                    Some(t) if t > 85.0 => hig_red(ui),
                    Some(t) if t >= 65.0 => hig_amber(ui),
                    Some(_) => hig_green(ui),
                    None => hig_gray(ui),
                };
                let pressure_lbl = match measured_opt(&th.warning_level) {
                    Some(v) if v >= 3.0 => ("Critical", hig_red(ui)),
                    Some(v) if v >= 2.0 => ("Heavy", hig_red(ui)),
                    Some(v) if v >= 1.0 => ("Moderate", hig_amber(ui)),
                    Some(_) => ("Nominal", hig_green(ui)),
                    None => ("Unavailable", hig_gray(ui)),
                };
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Thermals & Cooling",
                        "Die thermal sensors, OS thermal pressure state, and cooling telemetry.",
                        prov_badge,
                        die_col,
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Max Die: {}", th.max_die_celsius.format_with_unit(1, "°C")),
                            die_col,
                        );
                        hig_status_pill(
                            ui,
                            &format!("Thermal Pressure: {}", pressure_lbl.0),
                            pressure_lbl.1,
                        );
                        hig_status_pill(
                            ui,
                            &format!("Sensors: {}", th.sensors.len()),
                            hig_gray(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let therm_series = [("Max Die Temp", die_col, &self.perf_thermal_history)];
                    draw_multi_series_history_canvas(
                        ui,
                        "Peak Die Temperature (°C)",
                        &therm_series,
                        accent,
                        155.0,
                        true,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        110.0,
                        " °C",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Thermal Sensor Table",
                        "Individual CPU, GPU, SoC, battery, and fan telemetry sensors.",
                        accent,
                    );
                    if th.sensors.is_empty() {
                        ui.label(
                            RichText::new(
                                "No individual SMC/thermal sensors reported in this snapshot.",
                            )
                            .color(ui.visuals().weak_text_color()),
                        );
                    } else {
                        egui::Grid::new("perf_thermal_sensors_grid")
                            .num_columns(3)
                            .striped(true)
                            .spacing([16.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Sensor").strong());
                                ui.label(RichText::new("Reading").strong());
                                ui.label(RichText::new("State").strong());
                                ui.end_row();
                                for sensor in &th.sensors {
                                    let is_fan = sensor.name.to_ascii_lowercase().contains("fan")
                                        || sensor.name.to_ascii_lowercase().contains("rpm");
                                    ui.label(sensor.name.as_str());
                                    if is_fan {
                                        ui.label(
                                            RichText::new(
                                                sensor.celsius.format_with_unit(0, " RPM"),
                                            )
                                            .strong(),
                                        );
                                        hig_status_pill(ui, "Fan", hig_blue(ui));
                                    } else {
                                        let v = measured_opt(&sensor.celsius);
                                        let (lbl, col) = match v {
                                            Some(t) if t > 85.0 => ("Hot", hig_red(ui)),
                                            Some(t) if t >= 65.0 => ("Warm", hig_amber(ui)),
                                            Some(_) => ("Nominal", hig_green(ui)),
                                            None => ("N/A", hig_gray(ui)),
                                        };
                                        ui.label(
                                            RichText::new(sensor.celsius.format_with_unit(1, "°C"))
                                                .strong(),
                                        );
                                        hig_status_pill(ui, lbl, col);
                                    }
                                    ui.end_row();
                                }
                            });
                    }
                });
            }
        }
    }

    fn draw_processes_view(&mut self, ui: &mut egui::Ui, accent: Color32) -> bool {
        let mut cols_dirty = false;
        let total_procs = self.snapshot.processes.len();
        let user_procs = self
            .snapshot
            .processes
            .iter()
            .filter(|p| p.key.uid.is_some_and(|u| u >= 500))
            .count();
        let daemon_procs = total_procs.saturating_sub(user_procs);
        let cpu_leader = self
            .snapshot
            .processes
            .iter()
            .max_by(|a, b| {
                measured_zero(&a.cpu_percent)
                    .partial_cmp(&measured_zero(&b.cpu_percent))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|p| format!("{} ({})", p.name, p.cpu_percent.format_with_unit(1, "%")))
            .unwrap_or_else(|| "None".to_string());
        let mem_leader = self
            .snapshot
            .processes
            .iter()
            .max_by(|a, b| {
                measured_zero(&a.phys_footprint_bytes)
                    .partial_cmp(&measured_zero(&b.phys_footprint_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|p| {
                format!(
                    "{} ({:.0} MiB)",
                    p.name,
                    metric_mib(&p.phys_footprint_bytes)
                )
            })
            .unwrap_or_else(|| "None".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                hig_view_header(
                    ui,
                    "Processes & Applications",
                    "Inspect running applications and system daemons, resource impact, and PID-reuse-safe process controls.",
                    accent,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                hig_status_pill(
                    ui,
                    &format!("Mem: {}", shorten_leader(&mem_leader)),
                    hig_purple(ui),
                );
                hig_status_pill(
                    ui,
                    &format!("CPU: {}", shorten_leader(&cpu_leader)),
                    hig_amber(ui),
                );
                hig_status_pill(ui, &format!("Daemons: {daemon_procs}"), hig_gray(ui));
                hig_status_pill(ui, &format!("User: {user_procs}"), hig_blue(ui));
                hig_status_pill(ui, &format!("Total: {total_procs}"), accent);
            });
        });

        if daemon_procs == 0 && total_procs > 0 && !self.elevation_notice_dismissed {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    hig_status_pill(ui, "User-Session Scope", hig_blue(ui));
                    let msg = if cfg!(target_os = "macos") {
                        "Showing user apps; run elevated to inspect UID 0 system daemons:"
                    } else if cfg!(target_os = "linux") {
                        "Showing user processes; run elevated for root /proc details:"
                    } else {
                        "Showing user session apps; run as administrator for SYSTEM services."
                    };
                    ui.label(
                        RichText::new(msg)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().text_color()),
                    );
                    if cfg!(any(target_os = "macos", target_os = "linux")) {
                        let cmd = "sudo nexus-monitor";
                        let copy_id = ui.make_persistent_id("proc_elev_copy_ts");
                        let now = ui.input(|i| i.time);
                        let copied = ui
                            .ctx()
                            .data(|d| d.get_temp::<f64>(copy_id))
                            .is_some_and(|t| now - t < 1.5);
                        if ui
                            .small_button(
                                RichText::new(if copied { "Copied" } else { cmd })
                                    .monospace()
                                    .color(accent),
                            )
                            .on_hover_text("Copy sudo nexus-monitor to clipboard")
                            .clicked()
                        {
                            ui.ctx().copy_text(cmd.to_string());
                            ui.ctx().data_mut(|d| d.insert_temp(copy_id, now));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            self.elevation_notice_dismissed = true;
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let toolbar_w = ui.available_width();
            let search_w = (toolbar_w - 580.0).clamp(130.0, 210.0);
            let mut draw_left_controls =
                |ui: &mut egui::Ui, table: &mut crate::views::ProcessTableState| {
                    ui.label(RichText::new("Search:").strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut table.search_query)
                            .hint_text("Name or PID...")
                            .desired_width(search_w),
                    );
                    ui.separator();

                    let cur_mode = table.grouping_mode.unwrap_or(ProcessGroupingMode::Flat);
                    if ui
                        .selectable_label(cur_mode == ProcessGroupingMode::Flat, "List")
                        .on_hover_text("One row per process.")
                        .clicked()
                    {
                        table.set_tree(false);
                        cols_dirty = true;
                    }
                    if ui
                        .selectable_label(
                            cur_mode == ProcessGroupingMode::ParentChildHierarchy,
                            "Tree",
                        )
                        .on_hover_text(
                            "Processes under their parent. A closed node adds up its children.",
                        )
                        .clicked()
                    {
                        table.set_tree(true);
                        cols_dirty = true;
                    }
                    if ui
                        .selectable_label(
                            cur_mode == ProcessGroupingMode::CoalitionAppGroup,
                            "App Group",
                        )
                        .on_hover_text("Group processes by macOS application bundle or coalition.")
                        .clicked()
                    {
                        table.grouping_mode = Some(ProcessGroupingMode::CoalitionAppGroup);
                        cols_dirty = true;
                    }
                    ui.separator();

                    for f in crate::table_header::ShowFilter::ALL {
                        let chip_label = match f {
                            crate::table_header::ShowFilter::All => "All",
                            crate::table_header::ShowFilter::Active => "Active",
                            crate::table_header::ShowFilter::HighImpact => "High Impact",
                        };
                        if ui
                            .selectable_label(table.show_filter == f, chip_label)
                            .on_hover_text(f.label())
                            .clicked()
                        {
                            table.show_filter = f;
                            cols_dirty = true;
                        }
                    }
                };

            if toolbar_w >= 760.0 {
                ui.horizontal(|ui| {
                    draw_left_controls(ui, &mut self.app.process_table);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .selectable_label(
                                self.platform_cache.process_columns_open,
                                "Columns...",
                            )
                            .clicked()
                        {
                            self.platform_cache.process_columns_open =
                                !self.platform_cache.process_columns_open;
                        }
                        if ui
                            .selectable_label(self.app.process_table.inspector_open, "Details")
                            .on_hover_text(
                                "Show inspector details for the selected process. Enter or double-click also opens it.",
                            )
                            .clicked()
                        {
                            self.app.process_table.inspector_open =
                                !self.app.process_table.inspector_open;
                        }
                        if ui
                            .selectable_label(self.file_lock_finder.open, "File Locks...")
                            .on_hover_text(
                                "Open File Lock Finder to inspect processes holding locks on a file or folder.",
                            )
                            .clicked()
                        {
                            self.file_lock_finder.open_dialog();
                        }
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    draw_left_controls(ui, &mut self.app.process_table);
                    ui.separator();
                    if ui
                        .selectable_label(self.app.process_table.inspector_open, "Details")
                        .on_hover_text(
                            "Show inspector details for the selected process. Enter or double-click also opens it.",
                        )
                        .clicked()
                    {
                        self.app.process_table.inspector_open =
                            !self.app.process_table.inspector_open;
                    }
                    if ui
                        .selectable_label(self.platform_cache.process_columns_open, "Columns...")
                        .clicked()
                    {
                        self.platform_cache.process_columns_open =
                            !self.platform_cache.process_columns_open;
                    }
                    if ui
                        .selectable_label(self.file_lock_finder.open, "File Locks...")
                        .on_hover_text(
                            "Open File Lock Finder to inspect processes holding locks on a file or folder.",
                        )
                        .clicked()
                    {
                        self.file_lock_finder.open_dialog();
                    }
                });
            }

            if self.platform_cache.process_columns_open {
                ui.add_space(6.0);
                if draw_configure_columns_panel(
                    ui,
                    "proc_cols",
                    &mut self.platform_cache.process_columns,
                    default_process_columns,
                    accent,
                ) {
                    cols_dirty = true;
                }
            }
            if self.platform_cache.column_catalog_open
                && crate::desktop_views::draw_column_catalog_window(
                    ui.ctx(),
                    &mut self.platform_cache.column_catalog_open,
                    &mut self.platform_cache.process_columns,
                )
            {
                cols_dirty = true;
            }
            ui.add_space(SPACE_SM);

            if self.scroll_to_selected_pid
                && let Some(pid) = self.selected_pid
            {
                self.app
                    .process_table
                    .ensure_pid_visible_in_tree(&self.snapshot, pid);
            }
            let rows = self.app.process_table.build_rows(&self.snapshot);
            let visible_cols: Vec<TableColumnConfig> = self
                .platform_cache
                .process_columns
                .iter()
                // "actions" was the old per-row button column; saved prefs may still list it.
                .filter(|c| c.style != ColumnDisplayStyle::Hidden && c.id.as_str() != "actions")
                .cloned()
                .collect();
            let target_pid = self
                .selected_pid
                .or_else(|| self.app.process_table.selected_key.map(|k| k.pid));
            let visible_limit = process_visible_limit(&rows, target_pid, 60);
            let row_order: Vec<ProcessKey> = rows
                .iter()
                .take(visible_limit)
                .map(|r| r.snapshot.key)
                .collect();
            self.app.process_table.selection.prune(&row_order);
            if self.app.process_table.selection.is_empty()
                && let Some(pid) = target_pid
                && let Some(&k) = row_order.iter().find(|k| k.pid == pid)
            {
                self.app.process_table.selection.click(
                    &k,
                    crate::selection::ClickMods::default(),
                    &row_order,
                );
                self.app.process_table.selected_key = Some(k);
            }
            let mut chosen_action: Option<ProcessRowAction> = None;
            let mut toggle_node: Option<ProcessKey> = None;
            let n_sel = self.app.process_table.selection.len();
            if n_sel > 0 {
                let style_spec = self.style_spec;
                let style_tokens = self.style_tokens;
                let reduced_motion = crate::theme::os_prefers_reduced_motion();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{n_sel} selected"))
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(ui.visuals().weak_text_color()),
                    );
                    if let Some(a) =
                        process_action_bar(ui, true, style_spec, &style_tokens, reduced_motion)
                    {
                        chosen_action = Some(a);
                    }
                });
                ui.add_space(SPACE_SM);
            }
            let total_mem_mib = match self.snapshot.system.mem_total_bytes.reading {
                MetricReading::Measured { value, .. } if value > 0.0 => value / (1024.0 * 1024.0),
                _ => 16_384.0,
            };
            let click_mods = ui.input(|i| crate::selection::ClickMods {
                range: i.modifiers.shift,
                toggle: i.modifiers.command,
            });

            let avail_w = ui.available_width();
            let col_gap = 9.0_f32;
            let other_cols_est: f32 = visible_cols
                .iter()
                .filter(|c| c.id.as_str() != "name")
                .map(|c| match c.id.as_str() {
                    "impact" => 96.0,
                    "cpu" => match c.style {
                        ColumnDisplayStyle::LineChart
                        | ColumnDisplayStyle::LineChartScaled100
                        | ColumnDisplayStyle::HorizontalBar => 152.0,
                        _ => 124.0,
                    },
                    "mem" => match c.style {
                        ColumnDisplayStyle::LineChart
                        | ColumnDisplayStyle::LineChartScaled100
                        | ColumnDisplayStyle::HorizontalBar => 162.0,
                        _ => 132.0,
                    },
                    "group" => 148.0,
                    "pid" | "ppid" => 64.0,
                    "resident" | "disk_read" | "disk_write" => 88.0,
                    "cpu_history" => 86.0,
                    _ => 96.0,
                })
                .sum::<f32>()
                + col_gap * (visible_cols.len().saturating_sub(1) as f32);
            let name_col_min_w = (avail_w - other_cols_est - 36.0).max(180.0);

            egui::ScrollArea::both()
                .id_salt("processes_table_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 12.0).max(220.0))
                .show(ui, |ui| {
                    egui::Grid::new("processes_table_grid")
                        .num_columns(visible_cols.len().max(1))
                        .striped(true)
                        .spacing([9.0, 5.0])
                        .show(ui, |ui| {
                            let cur_sort_col = self.app.process_table.sort_column;
                            let cur_sort_desc = self.app.process_table.sort_descending;
                            let mut header_sort: Option<(crate::views::ProcessSortColumn, bool)> =
                                None;
                            let mut header_hide: Option<CompactString> = None;
                            let mut open_catalog = false;
                            let can_hide_cols = crate::table_header::visible_count(
                                &self.platform_cache.process_columns,
                            ) > 1;
                            for col in &visible_cols {
                                let sc = crate::views::ProcessSortColumn::from_column_id(
                                    col.id.as_str(),
                                );
                                let is_active = sc == Some(cur_sort_col);
                                let hdr_txt = crate::table_header::header_text(
                                    col.label.as_str(),
                                    sc,
                                    Some((cur_sort_col, cur_sort_desc)),
                                );
                                let hdr_color = if is_active {
                                    accent
                                } else {
                                    ui.visuals().strong_text_color()
                                };
                                let inner = ui.horizontal(|ui| {
                                    if col.id.as_str() == "name" {
                                        ui.set_min_width(name_col_min_w);
                                    }
                                    ui.spacing_mut().item_spacing.x = SPACE_XS;
                                    if is_active {
                                        let (r, _) = ui.allocate_exact_size(
                                            Vec2::new(SPACE_SM, SPACE_XS + 2.0),
                                            egui::Sense::hover(),
                                        );
                                        let pts = if cur_sort_desc {
                                            vec![r.left_top(), r.right_top(), r.center_bottom()]
                                        } else {
                                            vec![r.left_bottom(), r.right_bottom(), r.center_top()]
                                        };
                                        ui.painter().add(egui::Shape::convex_polygon(
                                            pts,
                                            hdr_color,
                                            Stroke::NONE,
                                        ));
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(hdr_txt).strong().color(hdr_color),
                                        )
                                        .selectable(false),
                                    );
                                });
                                let resp = ui
                                    .interact(
                                        inner.response.rect,
                                        ui.scope_id().with(("proc_hdr", col.id.as_str())),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_text(
                                        "Click to sort. Right-click for column options.",
                                    );
                                if resp.clicked()
                                    && let Some(sc) = sc
                                {
                                    self.app.process_table.toggle_sort(sc);
                                }
                                resp.context_menu(|ui| {
                                    if let Some(sc) = sc {
                                        let (asc_label, desc_label) = if matches!(
                                            sc,
                                            crate::views::ProcessSortColumn::Name
                                                | crate::views::ProcessSortColumn::Group
                                        ) {
                                            ("Sort A to Z", "Sort Z to A")
                                        } else {
                                            ("Sort low to high", "Sort high to low")
                                        };
                                        if ui
                                            .selectable_label(
                                                is_active && !cur_sort_desc,
                                                asc_label,
                                            )
                                            .clicked()
                                        {
                                            header_sort = Some((sc, false));
                                            ui.close();
                                        }
                                        if ui
                                            .selectable_label(
                                                is_active && cur_sort_desc,
                                                desc_label,
                                            )
                                            .clicked()
                                        {
                                            header_sort = Some((sc, true));
                                            ui.close();
                                        }
                                        ui.separator();
                                    }
                                    if ui
                                        .add_enabled(
                                            can_hide_cols,
                                            egui::Button::new("Hide column"),
                                        )
                                        .clicked()
                                    {
                                        header_hide = Some(col.id.clone());
                                        ui.close();
                                    }
                                    if ui.button("Columns...").clicked() {
                                        open_catalog = true;
                                        ui.close();
                                    }
                                });
                            }
                            if let Some((sc, desc)) = header_sort {
                                self.app.process_table.set_sort(sc, desc);
                            }
                            if let Some(id) = header_hide
                                && crate::table_header::set_column_visible(
                                    &mut self.platform_cache.process_columns,
                                    id.as_str(),
                                    false,
                                )
                            {
                                cols_dirty = true;
                            }
                            if open_catalog {
                                self.platform_cache.column_catalog_open = true;
                            }
                            ui.end_row();

                            for row in rows.iter().take(visible_limit) {
                                let is_sel =
                                    self.app.process_table.selection.contains(&row.snapshot.key)
                                        || self.selected_pid == Some(row.snapshot.key.pid);
                                let name_color = if row.exited_wash.is_some() {
                                    hig_red(ui)
                                } else if row.rank_glow_rgba.is_some() {
                                    hig_green(ui)
                                } else {
                                    ui.visuals().text_color()
                                };
                                let spark = self
                                    .platform_cache
                                    .process_sparklines
                                    .get(&row.snapshot.key);
                                let cpu_pct =
                                    measured_opt(&row.snapshot.cpu_percent).unwrap_or(0.0);
                                let mem_mib = metric_mib(&row.snapshot.phys_footprint_bytes);
                                // A closed tree node shows its own numbers plus its children.
                                let is_agg = row.agg_cpu_percent.is_some();
                                let cpu_disp = row.agg_cpu_percent.unwrap_or(cpu_pct);
                                let mem_disp =
                                    row.agg_mem_bytes.map_or(mem_mib, |b| b / (1024.0 * 1024.0));

                                for col in &visible_cols {
                                    match col.id.as_str() {
                                        "pid" => {
                                            ui.label(row.snapshot.key.pid.to_string());
                                        }
                                        "token" => {
                                            ui.label(
                                                row.snapshot.key.creation_token_us.to_string(),
                                            );
                                        }
                                        "name" => {
                                            let key = row.snapshot.key;
                                            let tree_mode = self.app.process_table.is_tree();
                                            let resp = ui
                                                .horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = SPACE_XS;
                                                    if tree_mode {
                                                        ui.add_space(row.depth as f32 * SPACE_MD);
                                                        if row.tree_child_count > 0 {
                                                            let (r, d) = ui.allocate_exact_size(
                                                                Vec2::splat(SPACE_MD),
                                                                egui::Sense::click(),
                                                            );
                                                            let col = if d.hovered() {
                                                                ui.visuals().strong_text_color()
                                                            } else {
                                                                ui.visuals().weak_text_color()
                                                            };
                                                            let c = r.center();
                                                            let h = SPACE_XS;
                                                            let pts = if row.tree_collapsed {
                                                                vec![
                                                                    Pos2::new(
                                                                        c.x - h * 0.5,
                                                                        c.y - h,
                                                                    ),
                                                                    Pos2::new(
                                                                        c.x - h * 0.5,
                                                                        c.y + h,
                                                                    ),
                                                                    Pos2::new(c.x + h * 0.75, c.y),
                                                                ]
                                                            } else {
                                                                vec![
                                                                    Pos2::new(
                                                                        c.x - h,
                                                                        c.y - h * 0.5,
                                                                    ),
                                                                    Pos2::new(
                                                                        c.x + h,
                                                                        c.y - h * 0.5,
                                                                    ),
                                                                    Pos2::new(c.x, c.y + h * 0.75),
                                                                ]
                                                            };
                                                            ui.painter().add(
                                                                egui::Shape::convex_polygon(
                                                                    pts,
                                                                    col,
                                                                    Stroke::NONE,
                                                                ),
                                                            );
                                                            if d.on_hover_text(
                                                                if row.tree_collapsed {
                                                                    "Expand"
                                                                } else {
                                                                    "Collapse"
                                                                },
                                                            )
                                                            .clicked()
                                                            {
                                                                toggle_node = Some(key);
                                                            }
                                                        } else {
                                                            ui.add_space(SPACE_MD);
                                                        }
                                                    }
                                                    let label = if row.tree_collapsed {
                                                        format!(
                                                            "{}  ({} children)",
                                                            row.snapshot.name, row.tree_child_count
                                                        )
                                                    } else {
                                                        row.snapshot.name.to_string()
                                                    };
                                                    ui.selectable_label(
                                                        is_sel,
                                                        RichText::new(label).color(name_color),
                                                    )
                                                })
                                                .inner;
                                            if self.scroll_to_selected_pid
                                                && self.selected_pid == Some(key.pid)
                                            {
                                                resp.scroll_to_me(Some(egui::Align::Center));
                                                ui.ctx().request_repaint();
                                                self.scroll_to_selected_pid = false;
                                            }
                                            if resp.clicked() {
                                                self.app
                                                    .process_table
                                                    .selection
                                                    .click(&key, click_mods, &row_order);
                                                self.app.process_table.selected_key = self
                                                    .app
                                                    .process_table
                                                    .selection
                                                    .primary()
                                                    .copied();
                                                self.selected_pid = self
                                                    .app
                                                    .process_table
                                                    .selected_key
                                                    .map(|k| k.pid);
                                                self.page_drawer = None;
                                                // Inspect is the primary action: a plain
                                                // click (no range/toggle modifier) opens it.
                                                if !click_mods.range && !click_mods.toggle {
                                                    self.app.process_table.inspector_open = true;
                                                }
                                            }
                                            if resp.double_clicked() {
                                                self.app.process_table.inspector_open = true;
                                            }
                                            if resp.secondary_clicked() {
                                                self.app
                                                    .process_table
                                                    .selection
                                                    .context_target(&key, &row_order);
                                                self.app.process_table.selected_key = self
                                                    .app
                                                    .process_table
                                                    .selection
                                                    .primary()
                                                    .copied();
                                                self.selected_pid = self
                                                    .app
                                                    .process_table
                                                    .selected_key
                                                    .map(|k| k.pid);
                                            }
                                            resp.context_menu(|ui| {
                                                if let Some(a) = process_action_buttons(ui, true) {
                                                    chosen_action = Some(a);
                                                    ui.close();
                                                }
                                            });
                                        }
                                        "impact" => {
                                            if row.exited_wash.is_some() {
                                                hig_status_pill(ui, "Exited", hig_red(ui));
                                            } else if cpu_pct >= 35.0 {
                                                hig_status_pill(ui, "High CPU", hig_red(ui));
                                            } else if mem_mib >= 1536.0 {
                                                hig_status_pill(ui, "High Memory", hig_purple(ui));
                                            } else if cpu_pct >= 10.0 || mem_mib >= 512.0 {
                                                hig_status_pill(ui, "Moderate", hig_blue(ui));
                                            } else {
                                                hig_status_pill(ui, "Light", hig_green(ui));
                                            }
                                        }
                                        "group" => {
                                            ui.allocate_ui(Vec2::new(144.0, ROW_HEIGHT), |ui| {
                                                ui.add(
                                                    egui::Label::new(row.group_name.as_str())
                                                        .truncate(),
                                                )
                                                .on_hover_text(row.group_name.as_str());
                                            });
                                        }
                                        "ppid" => {
                                            ui.label(
                                                RichText::new(row.snapshot.ppid.to_string())
                                                    .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "resident" => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1} MiB",
                                                    metric_mib(&row.snapshot.resident_bytes)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "cpu_history" => {
                                            if let Some(sp) = spark {
                                                crate::desktop_views::draw_history_line(
                                                    ui,
                                                    &sp.cpu,
                                                    Vec2::new(ROW_HEIGHT * 2.5, SPACE_LG),
                                                    false,
                                                );
                                            } else {
                                                ui.label("-");
                                            }
                                        }
                                        "disk_read" => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1} MiB",
                                                    metric_mib(&row.snapshot.disk_read_bytes)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "disk_write" => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1} MiB",
                                                    metric_mib(&row.snapshot.disk_write_bytes)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "mem" => {
                                            let label = format!("{mem_disp:.1} MiB");
                                            let mem_bg = srgb_rgba_to_color32(row.mem_heat_rgba);
                                            egui::Frame::new()
                                                .fill(mem_bg)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(4, 2))
                                                .show(ui, |ui| match col.style {
                                                    ColumnDisplayStyle::LineChart
                                                    | ColumnDisplayStyle::LineChartScaled100
                                                        if !is_agg =>
                                                    {
                                                        if let Some(sp) = spark {
                                                            draw_inline_sparkline(
                                                                ui,
                                                                &sp.mem_mib,
                                                                false,
                                                                &label,
                                                                accent,
                                                            );
                                                        } else {
                                                            ui.label(label);
                                                        }
                                                    }
                                                    ColumnDisplayStyle::HorizontalBar => {
                                                        let frac = (mem_disp / total_mem_mib)
                                                            .clamp(0.0, 1.0)
                                                            as f32;
                                                        draw_inline_hbar(ui, frac, &label, accent);
                                                    }
                                                    _ => {
                                                        ui.label(label);
                                                    }
                                                });
                                        }
                                        "cpu" => {
                                            let label = if is_agg {
                                                format!("{cpu_disp:.1}%")
                                            } else {
                                                row.snapshot.cpu_percent.format_with_unit(1, "%")
                                            };
                                            let cpu_bg = srgb_rgba_to_color32(row.cpu_heat_rgba);
                                            egui::Frame::new()
                                                .fill(cpu_bg)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(4, 2))
                                                .show(ui, |ui| match col.style {
                                                    ColumnDisplayStyle::LineChart if !is_agg => {
                                                        if let Some(sp) = spark {
                                                            draw_inline_sparkline(
                                                                ui, &sp.cpu, false, &label, accent,
                                                            );
                                                        } else {
                                                            ui.label(label);
                                                        }
                                                    }
                                                    ColumnDisplayStyle::LineChartScaled100
                                                        if !is_agg =>
                                                    {
                                                        if let Some(sp) = spark {
                                                            draw_inline_sparkline(
                                                                ui, &sp.cpu, true, &label, accent,
                                                            );
                                                        } else {
                                                            ui.label(label);
                                                        }
                                                    }
                                                    ColumnDisplayStyle::HorizontalBar => {
                                                        draw_inline_hbar(
                                                            ui,
                                                            (cpu_disp / 100.0) as f32,
                                                            &label,
                                                            accent,
                                                        );
                                                    }
                                                    _ => {
                                                        ui.label(label);
                                                    }
                                                });
                                        }
                                        _ => {
                                            ui.label("-");
                                        }
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    if rows.is_empty() {
                        ui.add_space(SPACE_SM);
                        ui.label(
                            RichText::new("No processes match the current filter.")
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    self.scroll_to_selected_pid = false;
                });

            if let Some(k) = toggle_node {
                self.app.process_table.toggle_tree_node(&k);
            }
            let mut from_keys = false;
            if chosen_action.is_none() {
                chosen_action = self.handle_process_keys(ui.ctx(), &row_order);
                from_keys = chosen_action.is_some();
            }
            if let Some(action) = chosen_action {
                let keys = self.app.process_table.selection.in_order(&row_order);
                let origin = if from_keys {
                    crate::confirm::ActionOrigin::Keyboard
                } else {
                    crate::confirm::ActionOrigin::Pointer
                };
                self.apply_process_row_action(action, &keys, &rows, ui.ctx(), origin);
            }
        });
        cols_dirty
    }

    /// Keyboard for the Processes table. Quit and Force Quit only return an action, so the
    /// refusal rules and the confirm dialog always run. Ignored while any dialog or text
    /// field has the keyboard.
    fn handle_process_keys(
        &mut self,
        ctx: &egui::Context,
        row_order: &[ProcessKey],
    ) -> Option<ProcessRowAction> {
        use crate::process_keys::{KeyId, KeyMods, ProcKeyCmd, map_key, step_index};
        if self.pending_confirm.is_some()
            || self.priority_dialog.is_some()
            || self.affinity_dialog.is_some()
            || self.command_palette_open
            || self.welcome_tour.open
            || ctx.egui_wants_keyboard_input()
        {
            return None;
        }
        let mut cmds = Vec::new();
        ctx.input(|i| {
            let mods = KeyMods {
                shift: i.modifiers.shift,
                command: i.modifiers.command,
            };
            for (k, id) in [
                (Key::Delete, KeyId::Delete),
                (Key::Backspace, KeyId::Backspace),
                (Key::Enter, KeyId::Enter),
                (Key::ArrowUp, KeyId::Up),
                (Key::ArrowDown, KeyId::Down),
                (Key::A, KeyId::A),
                (Key::Escape, KeyId::Escape),
            ] {
                if i.key_pressed(k)
                    && let Some(c) = map_key(id, mods, cfg!(target_os = "macos"))
                {
                    cmds.push(c);
                }
            }
        });
        let mut out = None;
        for cmd in cmds {
            let sel = &mut self.app.process_table.selection;
            match cmd {
                ProcKeyCmd::Quit if !sel.is_empty() => out = Some(ProcessRowAction::Quit),
                ProcKeyCmd::ForceQuit if !sel.is_empty() => {
                    out = Some(ProcessRowAction::ForceQuit);
                }
                ProcKeyCmd::Inspect if !sel.is_empty() => out = Some(ProcessRowAction::Inspect),
                ProcKeyCmd::MoveUp | ProcKeyCmd::MoveDown => {
                    let cur = sel
                        .primary()
                        .and_then(|p| row_order.iter().position(|k| k == p));
                    let delta = if cmd == ProcKeyCmd::MoveUp { -1 } else { 1 };
                    if let Some(idx) = step_index(row_order.len(), cur, delta) {
                        let key = row_order[idx];
                        sel.click(&key, crate::selection::ClickMods::default(), row_order);
                    }
                }
                ProcKeyCmd::SelectAll => sel.select_all(row_order),
                ProcKeyCmd::ClearSelection => sel.clear(),
                _ => {}
            }
            self.app.process_table.selected_key =
                self.app.process_table.selection.primary().copied();
            self.selected_pid = self.app.process_table.selected_key.map(|k| k.pid);
        }
        out
    }

    fn targets_for(
        keys: &[ProcessKey],
        rows: &[crate::views::ProcessTableRowView],
    ) -> Vec<(ProcessKey, String)> {
        keys.iter()
            .map(|k| {
                let name = rows
                    .iter()
                    .find(|r| r.snapshot.key == *k)
                    .map_or_else(|| "process".to_string(), |r| r.snapshot.name.to_string());
                (*k, name)
            })
            .collect()
    }

    /// Send Signal menu pick: always goes through the refusal rules and the confirm dialog.
    fn request_signal(&mut self, targets: Vec<(ProcessKey, String)>, index: usize) {
        let sigs = nexus_automation::common_signals();
        let Some(sig) = sigs.get(index).filter(|s| s.supported) else {
            self.action_status = "That signal is not supported on this platform.".to_string();
            return;
        };
        if cfg!(windows) {
            // Windows maps only TERM and KILL, through taskkill.
            let action = if sig.name == "KILL" {
                ProcAction::ForceQuit
            } else {
                ProcAction::Quit
            };
            self.request_process_action_origin(
                targets,
                action,
                ActionArgs::default(),
                crate::confirm::ActionOrigin::SendSignal,
            );
            return;
        }
        let args = ActionArgs {
            signal: Some((sig.number, sig.name)),
            ..ActionArgs::default()
        };
        self.request_process_action_origin(
            targets,
            ProcAction::Signal,
            args,
            crate::confirm::ActionOrigin::SendSignal,
        );
    }

    /// Draws the Set Priority and Set Affinity dialogs. OK hands over to the confirm dialog.
    fn draw_process_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut d) = self.priority_dialog.take() {
            let mut ok = false;
            let mut cancel = false;
            let modal =
                egui::Modal::new(egui::Id::unique("priority_dialog_modal")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Set Priority");
                    ui.add_space(SPACE_SM);
                    ui.label(match d.targets.as_slice() {
                        [(k, n)] => format!("{n}  (PID {})", k.pid),
                        t => format!("{} processes", t.len()),
                    });
                    ui.add_space(SPACE_SM);
                    ui.add(
                        egui::Slider::new(
                            &mut d.nice,
                            crate::confirm::NICE_MIN..=crate::confirm::NICE_MAX,
                        )
                        .text("Nice value"),
                    );
                    ui.label("Lower runs first. 0 is normal. 19 runs only when the CPU is idle.");
                    if crate::confirm::nice_needs_privileges(d.nice) {
                        ui.label("A value below 0 needs administrator rights.");
                    }
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        if ui.button("Continue").clicked() {
                            ok = true;
                        }
                    });
                });
            if modal.should_close() {
                cancel = true;
            }
            if ok {
                match crate::confirm::validate_nice(d.nice) {
                    Ok(n) => {
                        self.request_process_action(d.targets, ProcAction::SetPriority, Some(n))
                    }
                    Err(msg) => self.action_status = msg,
                }
            } else if !cancel {
                self.priority_dialog = Some(d);
            }
        }
        if let Some(mut d) = self.affinity_dialog.take() {
            if let Some(slot) = &d.loading {
                let done = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(current) = done {
                    if let Some(c) = current {
                        for (i, on) in d.cpus.iter_mut().enumerate() {
                            *on = c.contains(&i);
                        }
                    }
                    d.loading = None;
                }
            }
            let reading = d.loading.is_some();
            let mut ok = false;
            let mut cancel = false;
            let modal =
                egui::Modal::new(egui::Id::unique("affinity_dialog_modal")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Set Affinity");
                    ui.add_space(SPACE_SM);
                    ui.label(match d.targets.as_slice() {
                        [(k, n)] => format!("{n}  (PID {})", k.pid),
                        t => format!("{} processes", t.len()),
                    });
                    ui.add_space(SPACE_SM);
                    if reading {
                        ui.label("Reading\u{2026}");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("All").clicked() {
                            d.cpus.iter_mut().for_each(|c| *c = true);
                        }
                        if ui.button("None").clicked() {
                            d.cpus.iter_mut().for_each(|c| *c = false);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (i, on) in d.cpus.iter_mut().enumerate() {
                            ui.checkbox(on, format!("CPU {i}"));
                        }
                    });
                    let picked: Vec<usize> = d
                        .cpus
                        .iter()
                        .enumerate()
                        .filter_map(|(i, on)| on.then_some(i))
                        .collect();
                    if picked.is_empty() {
                        ui.label("Choose at least one CPU.");
                    }
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        if ui
                            .add_enabled(
                                !picked.is_empty() && !reading,
                                egui::Button::new("Continue"),
                            )
                            .clicked()
                        {
                            ok = true;
                        }
                    });
                });
            if modal.should_close() {
                cancel = true;
            }
            if ok {
                let cpus: Vec<usize> = d
                    .cpus
                    .iter()
                    .enumerate()
                    .filter_map(|(i, on)| on.then_some(i))
                    .collect();
                let args = ActionArgs {
                    cpus: Some(cpus),
                    ..ActionArgs::default()
                };
                self.request_process_action_with(d.targets, ProcAction::SetAffinity, args);
            } else if !cancel {
                self.affinity_dialog = Some(d);
            }
        }
    }

    /// Applies a toolbar or context-menu action to the selected processes.
    /// Process actions run for real after a confirm dialog (step 4c).
    fn apply_process_row_action(
        &mut self,
        action: ProcessRowAction,
        keys: &[ProcessKey],
        rows: &[crate::views::ProcessTableRowView],
        ctx: &egui::Context,
        origin: crate::confirm::ActionOrigin,
    ) {
        match action {
            ProcessRowAction::Inspect => {
                if let Some(k) = keys.first().copied() {
                    self.app.process_table.selected_key = Some(k);
                    self.app.process_table.inspector_open = true;
                    self.page_drawer = None;
                }
            }
            ProcessRowAction::Quit
            | ProcessRowAction::ForceQuit
            | ProcessRowAction::Suspend
            | ProcessRowAction::Resume => {
                let proc_action = match action {
                    ProcessRowAction::Quit => ProcAction::Quit,
                    ProcessRowAction::ForceQuit => ProcAction::ForceQuit,
                    ProcessRowAction::Suspend => ProcAction::Suspend,
                    _ => ProcAction::Resume,
                };
                let targets = Self::targets_for(keys, rows);
                let args = ActionArgs::default();
                self.request_process_action_origin(targets, proc_action, args, origin);
            }
            ProcessRowAction::Priority
            | ProcessRowAction::Affinity
            | ProcessRowAction::Signal(_) => {
                let targets = Self::targets_for(keys, rows);
                match action {
                    ProcessRowAction::Priority => {
                        self.priority_dialog = Some(PriorityDialog { targets, nice: 0 });
                    }
                    ProcessRowAction::Affinity => {
                        let total = std::thread::available_parallelism().map_or(1, usize::from);
                        let slot: AffinitySlot = Arc::new(Mutex::new(None));
                        if let Some((k, _)) = targets.first() {
                            let pid = k.pid;
                            let slot = Arc::clone(&slot);
                            let ctx = ctx.clone();
                            std::thread::spawn(move || {
                                let cur = nexus_automation::read_affinity(pid);
                                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(cur);
                                ctx.request_repaint();
                            });
                        }
                        self.affinity_dialog = Some(AffinityDialog {
                            targets,
                            cpus: vec![true; total],
                            loading: Some(slot),
                        });
                    }
                    ProcessRowAction::Signal(i) => self.request_signal(targets, i),
                    _ => {}
                }
            }
            ProcessRowAction::EfficiencyMode(enabled) => {
                let targets = Self::targets_for(keys, rows);
                if targets.is_empty() {
                    return;
                }
                let (tx, rx) = std::sync::mpsc::channel();
                self.eco_qos_rx = Some(rx);
                let ctx = ctx.clone();
                let proxy = self.event_proxy.clone();
                self.action_status = format!(
                    "{} Efficiency Mode (EcoQoS) for {} process(es)...",
                    if enabled { "Enabling" } else { "Disabling" },
                    targets.len()
                );
                std::thread::Builder::new()
                    .name("nexus-ecoqos-action".to_string())
                    .spawn(move || {
                        let coord = ActionCoordinator::new();
                        let mut parts = Vec::new();
                        for (key, name) in targets {
                            match coord.execute_action(
                                &key,
                                ProcessAction::SetEfficiencyMode(enabled),
                                false,
                            ) {
                                Ok(receipt) => parts.push(format!(
                                    "{} (PID {}): {} ({})",
                                    receipt.process_name,
                                    receipt.pid,
                                    receipt.action,
                                    receipt.detail
                                )),
                                Err(ActionError::Refused { pid, reason }) => {
                                    parts.push(format!("Refused {name} (PID {pid}): {reason}"));
                                }
                                Err(err) => parts.push(format!(
                                    "EcoQoS failed for {name} (PID {}): {}",
                                    key.pid,
                                    crate::confirm::describe_error(&err)
                                )),
                            }
                        }
                        let _ = tx.send(parts.join(" · "));
                        ctx.request_repaint();
                        let _ = proxy.send_event(UserEvent::Wake);
                    })
                    .ok();
            }
            ProcessRowAction::Pin => {
                for r in rows.iter().filter(|r| keys.contains(&r.snapshot.key)) {
                    let _ = self.snapshot_db.pin_exited_process(&r.snapshot);
                    self.action_status = format!(
                        "Pinned PID {} (token={}) to SQLite SnapshotDatabase",
                        r.snapshot.key.pid, r.snapshot.key.creation_token_us
                    );
                }
            }
            ProcessRowAction::CopyPid => {
                let text = keys
                    .iter()
                    .map(|k| k.pid.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                ctx.copy_text(text);
                self.action_status = format!("Copied {} PID(s)", keys.len());
            }
            ProcessRowAction::CopyName => {
                let text = rows
                    .iter()
                    .filter(|r| keys.contains(&r.snapshot.key))
                    .map(|r| r.snapshot.name.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                ctx.copy_text(text);
                self.action_status = format!("Copied {} process name(s)", keys.len());
            }
        }
    }

    fn draw_apple_silicon_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let hw = self.platform_cache.ensure_hardware();
        render_hardware_architecture_view_for_platform(
            ui,
            &self.snapshot,
            Some(hw),
            HostPlatform::current(),
            accent,
        );
    }

    fn draw_disk_space_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        if !self.disk_scan_started && !self.disk_scanning {
            let target = PathBuf::from(self.disk_scan_path_input.trim());
            if target.exists() {
                self.start_disk_scan(target);
            }
        }
        if self.platform_cache.volumes.is_empty() {
            self.platform_cache.volumes = collect_mounted_volumes();
        }
        if self.storage_inspector.is_empty() && !self.storage_inspector_loading {
            self.storage_inspector_loading = true;
            let slot = Arc::clone(&self.storage_inspector_slot);
            std::thread::spawn(move || {
                let data = collect_storage_inspector();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
            });
        }

        hig_view_header(
            ui,
            "Storage & Disk Space Analyzer",
            "Inspect volume capacity, file category breakdown, interactive 3D/2D maps, duplicate files, and snapshots.",
            accent,
        );

        let (vol_total_b, vol_avail_b, vol_used_b) =
            statvfs_volume_bytes(Path::new(&self.disk_scan_path_input)).unwrap_or_else(|_| {
                if let Some(v) = self
                    .platform_cache
                    .volumes
                    .iter()
                    .find(|v| v.mount_point == "/")
                    .or_else(|| self.platform_cache.volumes.first())
                {
                    let tot = measured_zero(&v.total_bytes) as u64;
                    let avail = measured_zero(&v.available_bytes) as u64;
                    (tot.max(1), avail, tot.saturating_sub(avail))
                } else {
                    (1, 0, 0)
                }
            });

        egui::ScrollArea::vertical()
            .id_salt("disk_space_main_scroll")
            .max_height((ui.available_height() - 4.0).max(220.0))
            .show(ui, |ui| {
                // Top Apple Storage-style Horizontal Multi-Color Capacity Bar
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("Volume Total: {}", format_bytes(vol_total_b)))
                                .font(FontId::proportional(TEXT_BODY))
                                .strong(),
                        );
                        ui.separator();
                        ui.label(format!(
                            "Used: {} ({:.1}%)",
                            format_bytes(vol_used_b),
                            self.disk_water_level * 100.0
                        ));
                        ui.separator();
                        ui.label(
                            RichText::new(format!("Free: {}", format_bytes(vol_avail_b)))
                                .strong()
                                .color(hig_green(ui)),
                        );
                    });
                    ui.add_space(SPACE_SM);

                    let cap_segs: Vec<(&str, f64, Color32)> = self
                        .disk_report
                        .categories
                        .iter()
                        .map(|c| {
                            (
                                c.category.label(),
                                f64::from(c.share_fraction.max(0.0))
                                    * f64::from(self.disk_water_level.clamp(0.0, 1.0)),
                                srgb_to_color32(c.category.default_color_srgb()),
                            )
                        })
                        .collect();
                    draw_stacked_bar(ui, ui.available_width(), 20.0, 6, &cap_segs, 1.0);
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        for c in &self.disk_report.categories {
                            let col = srgb_to_color32(c.category.default_color_srgb());
                            ui.colored_label(
                                col,
                                RichText::new(format!(
                                    "* {} ({:.1}% · {})",
                                    c.category.label(),
                                    c.share_fraction * 100.0,
                                    format_bytes(c.bytes)
                                ))
                                .font(FontId::proportional(TEXT_CAPTION)),
                            );
                        }
                    });
                });

                ui.add_space(SPACE_SM);

                // Slim Full Disk Access banner shown ONLY when access is missing
                if !self.disk_omissions.full_disk_access_granted {
                    let action_lbl = if cfg!(target_os = "macos") {
                        Some("Open Full Disk Access")
                    } else {
                        None
                    };
                    let copy_cmd = if cfg!(target_os = "linux") {
                        Some("sudo nexus-monitor")
                    } else {
                        None
                    };
                    let msg = if cfg!(target_os = "macos") {
                        "Full Disk Access is off: Mail, Messages, Safari, and container sizes are hidden."
                    } else if cfg!(target_os = "linux") {
                        "Running without root: /root and protected /var directories were skipped."
                    } else {
                        "Standard user scope: run as Administrator to inspect protected system folders."
                    };
                    if draw_slim_permission_banner(
                        ui,
                        SlimBannerSpec {
                            id_salt: "disk_fda",
                            badge: if cfg!(target_os = "macos") {
                                "Full Disk Access"
                            } else {
                                "Limited Scope"
                            },
                            badge_color: hig_amber(ui),
                            message: msg,
                            action_label: action_lbl,
                            copy_cmd,
                            accent,
                        },
                        &mut self.platform_cache.banner_dismissed_disk_fda,
                    ) {
                        open_macos_privacy_pane(
                            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                        );
                    }
                    if !self.platform_cache.banner_dismissed_disk_fda {
                        ui.add_space(SPACE_SM);
                    }
                }

                // Segmented Subtab Bar + Scan Root Controls
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        for (tab, lbl) in [
                            (DiskSubTab::Visualizer, "3D Visualizer"),
                            (DiskSubTab::Treemap, "Treemap"),
                            (DiskSubTab::Duplicates, "Duplicate Finder"),
                            (DiskSubTab::Snapshots, "Snapshots"),
                            (DiskSubTab::Volumes, "Physical Volumes"),
                        ] {
                            if ui.selectable_label(self.disk_subtab == tab, lbl).clicked() {
                                self.disk_subtab = tab;
                            }
                        }
                    });
                    ui.add_space(SPACE_XS);
                    ui.separator();
                    ui.add_space(SPACE_XS);
                    let row_w = ui.available_width();
                    let root_w = (row_w - 340.0).clamp(160.0, 320.0);
                    let (pill_txt, pill_col) = if self.disk_scanning {
                        (
                            format!(
                                "Scanning {:.1}% · {} files",
                                self.disk_scan_progress * 100.0,
                                self.disk_report.total_files
                            ),
                            hig_blue(ui),
                        )
                    } else {
                        (
                            format!(
                                "{} files · {} scanned",
                                self.disk_report.total_files,
                                format_bytes(self.disk_report.total_bytes)
                            ),
                            hig_green(ui),
                        )
                    };
                    let mut draw_root_controls = |ui: &mut egui::Ui| {
                        ui.label(RichText::new("Scan Root:").strong());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.disk_scan_path_input)
                                .hint_text("/path/to/scan")
                                .desired_width(root_w),
                        );
                        if ui.button("Rescan").clicked() {
                            let target = PathBuf::from(self.disk_scan_path_input.trim());
                            if target.exists() {
                                self.start_disk_scan(target);
                            }
                        }
                        if ui
                            .button("File Locks...")
                            .on_hover_text(
                                "Inspect which processes hold open file handles on a file or folder.",
                            )
                            .clicked()
                        {
                            self.file_lock_finder.open_dialog();
                        }
                    };
                    if row_w >= 540.0 {
                        ui.horizontal(|ui| {
                            draw_root_controls(ui);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| hig_status_pill(ui, &pill_txt, pill_col),
                            );
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            draw_root_controls(ui);
                            hig_status_pill(ui, &pill_txt, pill_col);
                        });
                    }
                });

                ui.add_space(SPACE_SM);

                if self.disk_subtab == DiskSubTab::Visualizer {
                    let avail_w = ui.available_width().max(480.0);
                    let left_w = (avail_w * 0.56).clamp(280.0, 680.0);
                    ui.horizontal_top(|ui| {
                        // Left Pane: 3D/2D Visualizer
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(
                                        &mut self.disk_shader_mode,
                                        1,
                                        "Mode 1: Ocean Metaballs",
                                    );
                                    ui.selectable_value(
                                        &mut self.disk_shader_mode,
                                        2,
                                        "Mode 2: 48x26 Defrag",
                                    );
                                    ui.selectable_value(
                                        &mut self.disk_shader_mode,
                                        3,
                                        "Mode 3: Vector Tunnel",
                                    );
                                    ui.checkbox(&mut self.disk_patterned, "Hatch Patterns");
                                    if let Some(sel) = self.disk_selected_category {
                                        hig_status_pill(ui, &format!("Filter: {}", sel.label()), accent);
                                        if ui.small_button("Clear").clicked() {
                                            self.disk_selected_category = None;
                                        }
                                    }
                                });
                                ui.add_space(SPACE_SM);
                                let shader_sz = Vec2::new(ui.available_width(), 280.0);
                                let resp = self.embed_disk_shader_with_mode(
                                    ui,
                                    shader_sz,
                                    self.disk_shader_mode,
                                );

                                if self.disk_shader_mode == 3 {
                                    self.disk_hovered_category = None;
                                } else {
                                    let mut fracs = [0.0_f32; 7];
                                    for c in &self.disk_report.categories {
                                        fracs[c.category as usize] = c.share_fraction;
                                    }
                                    let elapsed = if self
                                        .gaming_mode
                                        .visual_throttle()
                                        .background_shaders_paused
                                    {
                                        0.0
                                    } else {
                                        self.start_instant.elapsed().as_secs_f32()
                                    };
                                    let aspect =
                                        resp.rect.width().max(1.0) / resp.rect.height().max(1.0);
                                    let prog = if self.disk_scanning {
                                        self.disk_scan_progress.max(0.05)
                                    } else {
                                        1.0
                                    };
                                    self.disk_hovered_category = resp.hover_pos().and_then(|pos| {
                                        let nx = ((pos.x - resp.rect.min.x)
                                            / resp.rect.width().max(1.0))
                                        .clamp(0.0, 1.0);
                                        let ny = ((pos.y - resp.rect.min.y)
                                            / resp.rect.height().max(1.0))
                                        .clamp(0.0, 1.0);
                                        entry_at_normalized(
                                            (nx, 1.0 - ny),
                                            aspect,
                                            self.disk_shader_mode as u32,
                                            elapsed,
                                            &fracs,
                                            prog,
                                        )
                                    });
                                    if let Some(hov) = self.disk_hovered_category {
                                        if let Some(ct) = self
                                            .disk_report
                                            .categories
                                            .iter()
                                            .find(|c| c.category == hov)
                                        {
                                            resp.clone().on_hover_text(format!(
                                                "{}: {:.1}% ({}, {} files) - click to filter",
                                                hov.label(),
                                                ct.share_fraction * 100.0,
                                                format_bytes(ct.bytes),
                                                ct.file_count
                                            ));
                                        }
                                        if resp.clicked() {
                                            self.disk_selected_category = Some(hov);
                                        }
                                    }
                                }

                                if let Some(sel) = self.disk_selected_category {
                                    ui.add_space(SPACE_SM);
                                    ui.label(
                                        RichText::new(format!(
                                            "Filtered Subdirectories ({})",
                                            sel.label()
                                        ))
                                        .strong(),
                                    );
                                    let sub_matches: Vec<_> = self
                                        .disk_report
                                        .root_node
                                        .children
                                        .iter()
                                        .filter(|n| n.category == sel)
                                        .take(8)
                                        .collect();
                                    if sub_matches.is_empty() {
                                        ui.label(
                                            RichText::new(
                                                "No top-level subdirectories match this category.",
                                            )
                                            .color(ui.visuals().weak_text_color()),
                                        );
                                    } else {
                                        egui::ScrollArea::vertical()
                                            .id_salt("disk_filtered_subdirs_scroll")
                                            .auto_shrink([false, true])
                                            .max_height(120.0)
                                            .show(ui, |ui| {
                                                for node in sub_matches {
                                                    ui.label(format!(
                                                        "• {}: {} ({} files)",
                                                        node.full_path,
                                                        format_bytes(node.size),
                                                        node.file_count
                                                    ));
                                                }
                                            });
                                    }
                                }
                            });

                            ui.add_space(SPACE_SM);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        hig_card_header(
                                            ui,
                                            "History",
                                            "Saved disk scan snapshots.",
                                            accent,
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::TOP),
                                        |ui| {
                                            if ui.small_button("Save Snapshot").clicked() {
                                                let _ = self.disk_store.save_disk_snapshot(
                                                    &self.disk_report,
                                                    Some("GUI Disk Scan"),
                                                );
                                                self.disk_snapshots = self
                                                    .disk_store
                                                    .list_disk_snapshots(None)
                                                    .unwrap_or_default();
                                            }
                                        },
                                    );
                                });
                                if let Some(latest) = self.disk_snapshots.first() {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} saved · Latest #{}: {} ({} files)",
                                            self.disk_snapshots.len(),
                                            latest.id,
                                            format_bytes(latest.total_bytes),
                                            latest.total_files
                                        ))
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(ui.visuals().weak_text_color()),
                                    );
                                    if let Some(ref diff) = self.disk_diff {
                                        ui.label(
                                            RichText::new(format!(
                                                "Diff #{} -> #{}: {:+} bytes",
                                                diff.baseline_id,
                                                diff.target_id,
                                                diff.total_delta_bytes
                                            ))
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(accent),
                                        );
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("No snapshots saved yet.")
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                }
                            });
                        });

                        ui.add_space(SPACE_SM);

                        // Right Pane: File Type + Largest Folders
                        let right_w = ui.available_width().max(220.0);
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                hig_card_header(
                                    ui,
                                    "File Type",
                                    "Click a category to highlight and filter subdirectories.",
                                    accent,
                                );
                                egui::Grid::new("disk_filetype_summary_grid")
                                    .num_columns(3)
                                    .striped(true)
                                    .spacing([10.0, 4.0])
                                    .show(ui, |ui| {
                                        for cat in &self.disk_report.categories {
                                            let is_sel =
                                                self.disk_selected_category == Some(cat.category);
                                            let is_hov =
                                                self.disk_hovered_category == Some(cat.category);
                                            let col = srgb_to_color32(
                                                cat.category.default_color_srgb(),
                                            );
                                            let lbl_txt =
                                                RichText::new(cat.category.label()).color(col);
                                            let lbl_txt = if is_sel || is_hov {
                                                lbl_txt.strong()
                                            } else {
                                                lbl_txt
                                            };
                                            if ui.selectable_label(is_sel, lbl_txt).clicked() {
                                                self.disk_selected_category = if is_sel {
                                                    None
                                                } else {
                                                    Some(cat.category)
                                                };
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1}%",
                                                    cat.share_fraction * 100.0
                                                ))
                                                .monospace(),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} ({})",
                                                    format_bytes(cat.bytes),
                                                    cat.file_count
                                                ))
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });

                            ui.add_space(SPACE_SM);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                hig_card_header(
                                    ui,
                                    "Largest Folders",
                                    "Top directories consuming scanned storage.",
                                    accent,
                                );
                                draw_disk_top_entries_list(
                                    ui,
                                    "Scan a directory to list top folders.",
                                    "disk_top_dirs_scroll",
                                    120.0,
                                    &self.disk_report.top_directories,
                                    8,
                                    accent,
                                );
                            });
                        });
                    });
                } else if self.disk_subtab == DiskSubTab::Volumes {
                    hig_card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                let (insp_title, insp_sub) = match HostPlatform::current() {
                                    HostPlatform::MacOs => (
                                        "Physical Storage Inspector (diskutil)",
                                        "Hardware disk models, bus protocol, SMART status, and quick Finder actions.",
                                    ),
                                    HostPlatform::Windows => (
                                        "Physical Storage Inspector",
                                        "Mounted drives, filesystem type, capacity, and quick File Explorer actions.",
                                    ),
                                    HostPlatform::Linux => (
                                        "Physical Storage Inspector",
                                        "Block devices, filesystem type, SMART health, and quick file manager actions.",
                                    ),
                                };
                                hig_card_header(ui, insp_title, insp_sub, accent);
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::TOP),
                                |ui| {
                                    if ui.button("Refresh Hardware").clicked()
                                        && !self.storage_inspector_loading
                                    {
                                        self.storage_inspector_loading = true;
                                        let slot = Arc::clone(&self.storage_inspector_slot);
                                        std::thread::spawn(move || {
                                            let data = collect_storage_inspector();
                                            *slot.lock().unwrap_or_else(|e| e.into_inner()) =
                                                Some(data);
                                        });
                                    }
                                },
                            );
                        });
                        if self.storage_inspector_loading {
                            ui.label(
                                RichText::new("Inspecting physical storage devices...")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        } else if self.storage_inspector.is_empty() {
                            ui.label(
                                RichText::new("No physical storage devices reported.")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("storage_inspector_scroll")
                                .auto_shrink([false, true])
                                .max_height(200.0)
                                .show(ui, |ui| {
                                    for dev in &self.storage_inspector {
                                        ui.horizontal_wrapped(|ui| {
                                            let mount_str = dev.mount_point.as_deref().unwrap_or("-");
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} [{}]",
                                                    dev.model_name, dev.bsd_name
                                                ))
                                                .strong(),
                                            );
                                            hig_status_pill(ui, &dev.protocol, hig_blue(ui));
                                            let smart_col =
                                                if dev.smart_status.eq_ignore_ascii_case("Verified")
                                                {
                                                    hig_green(ui)
                                                } else {
                                                    hig_amber(ui)
                                                };
                                            hig_status_pill(
                                                ui,
                                                &format!("SMART: {}", dev.smart_status),
                                                smart_col,
                                            );
                                            ui.label(format!(
                                                "FS: {} · Free: {} / {} · Mount: {}",
                                                dev.file_system.as_deref().unwrap_or("Unknown"),
                                                format_bytes(dev.available_bytes),
                                                format_bytes(dev.total_bytes),
                                                mount_str
                                            ));
                                            if let Some(m) = &dev.mount_point {
                                                if ui
                                                    .small_button(
                                                        HostPlatform::current()
                                                            .reveal_in_file_manager_label(),
                                                    )
                                                    .clicked()
                                                {
                                                    if cfg!(target_os = "macos") {
                                                        let _ = std::process::Command::new(
                                                            "/usr/bin/open",
                                                        )
                                                        .args(["-R", m.as_str()])
                                                        .spawn();
                                                    } else if cfg!(target_os = "windows") {
                                                        let _ =
                                                            std::process::Command::new("explorer")
                                                                .arg(m.as_str())
                                                                .spawn();
                                                    } else {
                                                        let _ =
                                                            std::process::Command::new("xdg-open")
                                                                .arg(m.as_str())
                                                                .spawn();
                                                    }
                                                }
                                                if dev.is_ejectable && ui.small_button("Eject").clicked()
                                                {
                                                    let _ = std::process::Command::new(
                                                        "/usr/sbin/diskutil",
                                                    )
                                                    .args(["eject", m.as_str()])
                                                    .spawn();
                                                }
                                            }
                                        });
                                        ui.add_space(SPACE_XS);
                                    }
                                });
                        }
                    });
                    ui.add_space(SPACE_SM);
                }

                draw_disk_space_extra_tabs(
                    ui,
                    self.disk_subtab,
                    &self.disk_report,
                    &mut self.treemap_rects,
                    &mut self.treemap_last_size,
                    &self.dup_groups_slot,
                    &mut self.dup_scanning,
                    &mut self.disk_store,
                    &mut self.disk_snapshots,
                    &mut self.disk_diff,
                    &self.platform_cache.volumes,
                    accent,
                );
            });
    }

    fn draw_flight_recorder_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        hig_view_header(
            ui,
            "Flight Recorder & Timeline Replay",
            "Record, scrub, and compare historical system telemetry snapshots or replay portable .nexustrace captures.",
            accent,
        );

        egui::ScrollArea::vertical()
            .id_salt("flight_recorder_scroll")
            .max_height((ui.available_height() - 4.0).max(200.0))
            .show(ui, |ui| {
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Capture or Load .nexustrace",
                        "Record portable compressed telemetry traces or open saved captures for offline inspection.",
                        accent,
                    );
                    ui.horizontal_wrapped(|ui| {
                        if !self.trace_recorder.is_recording() {
                            if ui.button("Start .nexustrace Recording").clicked() {
                                let summary =
                                    nexus_collectors_macos::system_ops::collect_system_hardware();
                                let is_apple_silicon = summary.architecture.contains("arm64")
                                    || self.snapshot.system.gpu_model.contains("Apple");
                                if let Err(err) = self.trace_recorder.start(
                                    &self.snapshot,
                                    summary.chip_model.as_str(),
                                    format!("{} {}", summary.os_name, summary.os_version),
                                    is_apple_silicon,
                                ) {
                                    self.trace_recorder.last_status = err.to_string();
                                }
                            }
                            hig_status_pill(ui, "Recorder Idle", hig_gray(ui));
                        } else {
                            if ui.button("Stop & Save .nexustrace").clicked() {
                                match self.trace_recorder.stop_and_save(&default_traces_dir()) {
                                    Ok(Some(path)) => {
                                        self.trace_path_input = path.display().to_string();
                                        self.trace_saved_files =
                                            list_trace_files(&default_traces_dir());
                                    }
                                    Ok(None) => {}
                                    Err(err) => {
                                        self.trace_recorder.last_status = err.to_string();
                                    }
                                }
                            }
                            if ui.button("Discard").clicked() {
                                self.trace_recorder.discard();
                            }
                            hig_status_pill(ui, "Recording Live", hig_red(ui));
                        }
                        let used_mib =
                            (self.trace_recorder.encoded_bytes() as f64) / (1024.0 * 1024.0);
                        let max_mib = (MAX_TRACE_BYTES as f64) / (1024.0 * 1024.0);
                        ui.label(format!(
                            "Samples: {} · Size: {:.2} / {:.0} MiB",
                            self.trace_recorder.sample_count(),
                            used_mib,
                            max_mib,
                        ));
                    });
                    if !self.trace_recorder.last_status.is_empty() {
                        ui.add_space(SPACE_XS);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&self.trace_recorder.last_status)
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(SPACE_XS);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Trace Path:").strong());
                        let path_w = (ui.available_width() - 280.0).clamp(180.0, 340.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.trace_path_input)
                                .hint_text("Select or enter a .nexustrace file path...")
                                .desired_width(path_w),
                        );
                        if ui.button("Load Trace").clicked()
                            && !self.trace_path_input.trim().is_empty()
                        {
                            let path = PathBuf::from(self.trace_path_input.trim());
                            match NexusTracePlayer::load(&path) {
                                Ok(player) => {
                                    self.trace_player = Some(player);
                                }
                                Err(err) => {
                                    self.trace_recorder.last_status = format!("Load failed: {err}");
                                }
                            }
                        }
                        if ui.button("Refresh Saved").clicked() {
                            self.trace_saved_files = list_trace_files(&default_traces_dir());
                        }
                    });
                    if !self.trace_saved_files.is_empty() {
                        ui.add_space(SPACE_XS);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Saved Traces:").strong());
                            for path in self.trace_saved_files.clone().into_iter().take(6) {
                                let name = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("trace.nexustrace");
                                if ui.small_button(name).clicked() {
                                    self.trace_path_input = path.display().to_string();
                                    match NexusTracePlayer::load(&path) {
                                        Ok(player) => self.trace_player = Some(player),
                                        Err(err) => {
                                            self.trace_recorder.last_status =
                                                format!("Load failed: {err}");
                                        }
                                    }
                                }
                            }
                        });
                    }
                });

                ui.add_space(SPACE_SM);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Scrub & Compare Timeline",
                        "Pause live updates to scrub recent frames or diff against your saved baseline snapshot.",
                        accent,
                    );
                    if self.flight_recorder.is_empty() {
                        ui.label(
                            RichText::new(
                                "No retained frames yet. Telemetry frames appear as live sampling runs.",
                            )
                            .color(ui.visuals().weak_text_color()),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            let max_idx = self.flight_recorder.len().saturating_sub(1);
                            let mut cur_idx = self.scrub_index.unwrap_or(max_idx);
                            if self.scrub_index.is_some() {
                                hig_status_pill(ui, "Scrubbing History", hig_amber(ui));
                            } else {
                                hig_status_pill(ui, "Live Stream", hig_green(ui));
                            }
                            ui.label(format!(
                                "Retained Frames: {} · Frame:",
                                self.flight_recorder.len()
                            ));
                            if ui
                                .add(egui::Slider::new(&mut cur_idx, 0..=max_idx))
                                .changed()
                            {
                                self.scrub_index = Some(cur_idx);
                                if let Some(f) = self.flight_recorder.get(cur_idx) {
                                    self.snapshot = Arc::clone(f);
                                    self.refresh_page_view(false);
                                }
                            }
                            if ui.button("Resume Live").clicked() {
                                self.scrub_index = None;
                                if let Some(last) = self.flight_recorder.back() {
                                    self.snapshot = Arc::clone(last);
                                    self.refresh_page_view(false);
                                }
                            }
                            if ui.button("Capture & Diff Now").clicked() {
                                if let Some(base) = &self.baseline_snapshot {
                                    let diff = SnapshotDiffer::diff(base, &self.snapshot);
                                    self.last_diff_summary = format!(
                                        "Diff Gen #{} to #{}: dCPU={:+.1}%, Spawned={}, Terminated={}, Modified={}",
                                        diff.baseline_generation,
                                        diff.target_generation,
                                        diff.cpu_percent_delta.unwrap_or(0.0),
                                        diff.spawned_processes.len(),
                                        diff.terminated_processes.len(),
                                        diff.modified_processes.len()
                                    );
                                }
                                let _ = self
                                    .snapshot_db
                                    .save_snapshot("User Capture", &self.snapshot);
                                self.baseline_snapshot = Some(Arc::clone(&self.snapshot));
                            }
                        });
                    }
                    if !self.last_diff_summary.is_empty() {
                        ui.add_space(SPACE_XS);
                        ui.add(
                            egui::Label::new(RichText::new(&self.last_diff_summary).color(accent))
                                .wrap(),
                        );
                    }

                    if let Some(player) = &mut self.trace_player {
                        player.tick();
                        let dur = player.duration_seconds().max(0.001);
                        let mut t = player.playback_elapsed();
                        ui.add_space(SPACE_SM);
                        ui.separator();
                        ui.add_space(SPACE_XS);
                        ui.horizontal_wrapped(|ui| {
                            hig_status_pill(ui, "Replay Active", hig_purple(ui));
                            ui.label(
                                RichText::new("Loaded .nexustrace Replay (Decoupled from Live DB/Alerts)")
                                    .strong(),
                            );
                            if player.playing {
                                if ui.button("Pause").clicked() {
                                    player.pause();
                                }
                            } else if ui.button("Play").clicked() {
                                player.play();
                            }
                            if ui.button("Restart").clicked() {
                                player.restart();
                            }
                            if ui
                                .add(egui::Slider::new(&mut t, 0.0..=dur).text("t (s)"))
                                .changed()
                            {
                                player.seek(t);
                            }
                            ui.label(format!(
                                "Frame {}/{} ({:.2}s / {:.2}s)",
                                player.current_index + 1,
                                player.trace.samples.len(),
                                player.playback_elapsed(),
                                player.duration_seconds()
                            ));
                        });
                        if let Some(sample) = player.current_sample() {
                            let e_avg = mean_opt(&sample.e_core_loads);
                            let p_avg = mean_opt(&sample.p_core_loads);
                            ui.add(
                                egui::Label::new(format!(
                                    "Machine: {} ({}) · E-Avg: {} · P-Avg: {} · GPU: {} · Pkg: {} · MaxTemp: {}",
                                    player.trace.machine_name,
                                    player.trace.os_version,
                                    fmt_opt(e_avg, "%"),
                                    fmt_opt(p_avg, "%"),
                                    fmt_opt(sample.gpu_load_percent, "%"),
                                    fmt_opt(sample.package_watts, "W"),
                                    fmt_opt(sample.max_thermal_celsius, "C"),
                                ))
                                .wrap(),
                            );
                        }
                    }
                });
            });
    }

    fn draw_benchmarks_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        hig_view_header(
            ui,
            "Hardware Benchmark Studio",
            "Measure processor, graphics, uncached disk, and internet throughput against the 100-point Nexus reference baseline.",
            accent,
        );

        let snapshot_state = {
            let st = self.bench_state.lock().unwrap_or_else(|e| e.into_inner());
            (
                st.running,
                st.active_suite.clone(),
                st.progress,
                st.status.clone(),
                st.cpu_single_mops,
                st.cpu_multi_mops,
                st.gpu_compute_gflops,
                st.gpu_graphics_gflops,
                st.disk_read_mbps,
                st.disk_write_mbps,
                st.net_down_mbps,
                st.net_up_mbps,
            )
        };
        let (
            running,
            active_suite,
            progress,
            status,
            cpu_s,
            cpu_m,
            gpu_c,
            gpu_g,
            disk_r,
            disk_w,
            net_d,
            net_u,
        ) = snapshot_state;

        let raw_6 = [cpu_s, cpu_m, gpu_c, gpu_g, disk_r, disk_w];
        let ratios = benchmark_ratios(&raw_6, &DEFAULT_NEXUS_BASELINE);
        let score = nexus_score(&ratios);
        let mut requested_suites: Option<Vec<BenchmarkCategory>> = None;

        let content_h = (ui.available_height() - 4.0).max(240.0);
        let avail_w = ui.available_width().max(440.0);
        let rail_w = 210.0_f32.min((avail_w * 0.34).max(175.0));

        ui.allocate_ui_with_layout(
            Vec2::new(avail_w, content_h),
            egui::Layout::left_to_right(egui::Align::TOP),
            |ui| {
                // Left ~210px Sub-Tab Rail
                ui.allocate_ui_with_layout(
                    Vec2::new(rail_w, content_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("bench_master_rail_scroll")
                            .max_height(content_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_min_width(rail_w);
                                for tab in BenchmarkSubTab::ALL {
                                    let selected = self.benchmark_subtab == tab;
                                    let (tab_col, readout) = match tab {
                                        BenchmarkSubTab::OverallScore => {
                                            (accent, format!("{score}"))
                                        }
                                        BenchmarkSubTab::Cpu => (
                                            hig_blue(ui),
                                            if cpu_m > 0.0 {
                                                format!("{} Mops", six_character_ratio(cpu_m))
                                            } else {
                                                "—".to_string()
                                            },
                                        ),
                                        BenchmarkSubTab::Gpu => (
                                            hig_purple(ui),
                                            if gpu_c > 0.0 {
                                                format!("{} GF", six_character_ratio(gpu_c))
                                            } else {
                                                "—".to_string()
                                            },
                                        ),
                                        BenchmarkSubTab::Disk => (
                                            hig_amber(ui),
                                            if disk_r > 0.0 {
                                                format!("{} MB/s", six_character_ratio(disk_r))
                                            } else {
                                                "—".to_string()
                                            },
                                        ),
                                        BenchmarkSubTab::Internet => (
                                            hig_green(ui),
                                            if net_d > 0.0 {
                                                format!("{} Mbps", six_character_ratio(net_d))
                                            } else {
                                                "—".to_string()
                                            },
                                        ),
                                    };
                                    let fill = if selected {
                                        Color32::from_rgba_unmultiplied(
                                            tab_col.r(),
                                            tab_col.g(),
                                            tab_col.b(),
                                            if ui.visuals().dark_mode { 38 } else { 26 },
                                        )
                                    } else {
                                        ui.visuals().extreme_bg_color
                                    };
                                    let stroke = if selected {
                                        Stroke::new(
                                            1.25,
                                            Color32::from_rgba_unmultiplied(
                                                tab_col.r(),
                                                tab_col.g(),
                                                tab_col.b(),
                                                160,
                                            ),
                                        )
                                    } else {
                                        ui.visuals().widgets.noninteractive.bg_stroke
                                    };
                                    let resp = egui::Frame::new()
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_min_width((rail_w - 22.0).max(140.0));
                                            ui.horizontal(|ui| {
                                                let (dot_rect, _) = ui.allocate_exact_size(
                                                    Vec2::new(6.0, 14.0),
                                                    egui::Sense::hover(),
                                                );
                                                if selected {
                                                    ui.painter().rect_filled(
                                                        dot_rect,
                                                        CornerRadius::same(3),
                                                        tab_col,
                                                    );
                                                } else {
                                                    ui.painter().circle_filled(
                                                        dot_rect.center(),
                                                        3.0,
                                                        tab_col,
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(tab.label())
                                                        .font(FontId::proportional(TEXT_BODY))
                                                        .strong()
                                                        .color(if selected {
                                                            ui.visuals().strong_text_color()
                                                        } else {
                                                            ui.visuals().text_color()
                                                        }),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(readout)
                                                                .font(FontId::proportional(
                                                                    TEXT_CAPTION,
                                                                ))
                                                                .strong()
                                                                .color(tab_col),
                                                        );
                                                    },
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        self.benchmark_subtab = tab;
                                        self.bench_history_filter = tab.category();
                                    }
                                    ui.add_space(SPACE_XS);
                                }
                            });
                    },
                );

                ui.add_space(SPACE_SM);

                // Right Centered Detail Canvas
                let detail_w = ui.available_width().max(260.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(detail_w, content_h),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("bench_detail_scroll")
                            .max_height(content_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let canvas_w = (detail_w - 8.0).clamp(260.0, 820.0);
                                ui.set_max_width(canvas_w);
                                ui.set_min_width(canvas_w.min(detail_w - 8.0));

                                let active_tab = self.benchmark_subtab;
                                let suite_col = match active_tab {
                                    BenchmarkSubTab::OverallScore => accent,
                                    BenchmarkSubTab::Cpu => hig_blue(ui),
                                    BenchmarkSubTab::Gpu => hig_purple(ui),
                                    BenchmarkSubTab::Disk => hig_amber(ui),
                                    BenchmarkSubTab::Internet => hig_green(ui),
                                };

                                // Selected Suite Gauges / Readouts + Single Start/Cancel + Progress
                                hig_card(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            hig_card_header(
                                                ui,
                                                active_tab.label(),
                                                active_tab.subtitle(),
                                                suite_col,
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::TOP),
                                            |ui| {
                                                if !running {
                                                    if ui
                                                        .button(
                                                            RichText::new("Start")
                                                                .strong()
                                                                .color(suite_col),
                                                        )
                                                        .on_hover_text(if active_tab == BenchmarkSubTab::OverallScore {
                                                            "Run all 4 benchmark suites"
                                                        } else {
                                                            "Run this benchmark suite"
                                                        })
                                                        .clicked()
                                                    {
                                                        requested_suites = Some(active_tab.suites());
                                                    }
                                                } else if ui
                                                    .button(
                                                        RichText::new("Cancel")
                                                            .strong()
                                                            .color(hig_red(ui)),
                                                    )
                                                    .clicked()
                                                {
                                                    self.bench_cancel
                                                        .store(true, AtomicOrdering::Relaxed);
                                                }
                                                let status_col = if running {
                                                    hig_blue(ui)
                                                } else if status == "Completed" {
                                                    hig_green(ui)
                                                } else {
                                                    hig_gray(ui)
                                                };
                                                hig_status_pill(
                                                    ui,
                                                    &format!("{active_suite}: {status}"),
                                                    status_col,
                                                );
                                            },
                                        );
                                    });

                                    if running {
                                        ui.add_space(SPACE_XS);
                                        ui.add(
                                            egui::ProgressBar::new(progress)
                                                .text(format!("{active_suite}: {status}"))
                                                .show_percentage(),
                                        );
                                    }

                                    ui.add_space(SPACE_SM);

                                    let draw_metric_gauge =
                                        |ui: &mut egui::Ui,
                                         lbl: &str,
                                         val_str: String,
                                         ratio: Option<f64>,
                                         col: Color32| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!("{lbl}: {val_str}"))
                                                        .strong(),
                                                );
                                                if let Some(r) = ratio {
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            hig_status_pill(
                                                                ui,
                                                                &format!("{r:.2}x ref"),
                                                                col,
                                                            );
                                                        },
                                                    );
                                                }
                                            });
                                            if let Some(r) = ratio {
                                                ui.add_space(4.0);
                                                draw_hig_progress_bar(
                                                    ui,
                                                    ui.available_width(),
                                                    8.0,
                                                    (r / 3.0).clamp(0.0, 1.0) as f32,
                                                    col,
                                                );
                                            }
                                        };

                                    match active_tab {
                                        BenchmarkSubTab::OverallScore => {
                                            let score_font = if self.app.theme.effective_instrument_style()
                                                == nexus_core::InstrumentStyle::RetroVfd
                                            {
                                                FontId::new(34.0, FontFamily::Name("led".into()))
                                            } else {
                                                crate::theme::spacing::font_semibold(34.0)
                                            };
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!("{score}"))
                                                        .font(score_font)
                                                        .color(accent),
                                                );
                                                ui.add_space(SPACE_MD);
                                                ui.vertical(|ui| {
                                                    ui.label(
                                                        RichText::new("100 = Reference Baseline · 300 Max")
                                                            .font(FontId::proportional(TEXT_CAPTION))
                                                            .color(ui.visuals().weak_text_color()),
                                                    );
                                                    if score > 0 {
                                                        hig_status_pill(
                                                            ui,
                                                            &format!(
                                                                "{:.2}x Reference Baseline",
                                                                (score as f64) / 100.0
                                                            ),
                                                            accent,
                                                        );
                                                    }
                                                });
                                            });
                                            ui.add_space(SPACE_SM);
                                            let gauge_w = ui.available_width().max(180.0);
                                            let (g_rect, _) = ui.allocate_exact_size(
                                                Vec2::new(gauge_w, 16.0),
                                                egui::Sense::hover(),
                                            );
                                            let painter = ui.painter_at(g_rect);
                                            let track = if ui.visuals().dark_mode {
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                                            } else {
                                                Color32::from_rgba_unmultiplied(15, 23, 42, 18)
                                            };
                                            painter.rect_filled(
                                                g_rect,
                                                CornerRadius::same(6),
                                                track,
                                            );
                                            let fill_frac =
                                                (score.clamp(0, 300) as f32 / 300.0).clamp(0.0, 1.0);
                                            if fill_frac > 0.005 {
                                                painter.rect_filled(
                                                    Rect::from_min_size(
                                                        g_rect.min,
                                                        Vec2::new(
                                                            g_rect.width() * fill_frac,
                                                            g_rect.height(),
                                                        ),
                                                    ),
                                                    CornerRadius::same(6),
                                                    accent,
                                                );
                                            }
                                            let baseline_x =
                                                g_rect.min.x + g_rect.width() * (100.0 / 300.0);
                                            painter.line_segment(
                                                [
                                                    Pos2::new(baseline_x, g_rect.min.y - 2.0),
                                                    Pos2::new(baseline_x, g_rect.max.y + 2.0),
                                                ],
                                                Stroke::new(2.0, hig_amber(ui)),
                                            );
                                            ui.add_space(SPACE_MD);
                                            egui::Grid::new("bench_overall_summary_grid")
                                                .num_columns(3)
                                                .striped(true)
                                                .spacing([16.0, 6.0])
                                                .show(ui, |ui| {
                                                    ui.label(RichText::new("Suite").strong());
                                                    ui.label(RichText::new("Primary").strong());
                                                    ui.label(RichText::new("Secondary").strong());
                                                    ui.end_row();
                                                    ui.label("CPU");
                                                    ui.label(format!("{} Mops/s (1T)", six_character_ratio(cpu_s)));
                                                    ui.label(format!("{} Mops/s (MT)", six_character_ratio(cpu_m)));
                                                    ui.end_row();
                                                    ui.label("GPU");
                                                    ui.label(format!("{} GFLOPS (Compute)", six_character_ratio(gpu_c)));
                                                    ui.label(format!("{} GFLOPS (Graphics)", six_character_ratio(gpu_g)));
                                                    ui.end_row();
                                                    ui.label("Disk");
                                                    ui.label(format!("{} MB/s (Read)", six_character_ratio(disk_r)));
                                                    ui.label(format!("{} MB/s (Write)", six_character_ratio(disk_w)));
                                                    ui.end_row();
                                                    ui.label("Internet");
                                                    ui.label(format!("{} Mbps (Down)", six_character_ratio(net_d)));
                                                    ui.label(format!("{} Mbps (Up)", six_character_ratio(net_u)));
                                                    ui.end_row();
                                                });
                                        }
                                        BenchmarkSubTab::Cpu => {
                                            draw_metric_gauge(
                                                ui,
                                                "Single-Core",
                                                format!("{} Mops/s", six_character_ratio(cpu_s)),
                                                Some(ratios[0]),
                                                hig_blue(ui),
                                            );
                                            ui.add_space(SPACE_SM);
                                            draw_metric_gauge(
                                                ui,
                                                "Multi-Core",
                                                format!("{} Mops/s", six_character_ratio(cpu_m)),
                                                Some(ratios[1]),
                                                hig_green(ui),
                                            );
                                        }
                                        BenchmarkSubTab::Gpu => {
                                            draw_metric_gauge(
                                                ui,
                                                "Compute Shader",
                                                format!("{} GFLOPS", six_character_ratio(gpu_c)),
                                                Some(ratios[2]),
                                                hig_purple(ui),
                                            );
                                            ui.add_space(SPACE_SM);
                                            draw_metric_gauge(
                                                ui,
                                                "Graphics Raster",
                                                format!("{} GFLOPS", six_character_ratio(gpu_g)),
                                                Some(ratios[3]),
                                                hig_green(ui),
                                            );
                                        }
                                        BenchmarkSubTab::Disk => {
                                            draw_metric_gauge(
                                                ui,
                                                "Sequential Read",
                                                format!("{} MB/s", six_character_ratio(disk_r)),
                                                Some(ratios[4]),
                                                hig_amber(ui),
                                            );
                                            ui.add_space(SPACE_SM);
                                            draw_metric_gauge(
                                                ui,
                                                "Sequential Write",
                                                format!("{} MB/s", six_character_ratio(disk_w)),
                                                Some(ratios[5]),
                                                hig_green(ui),
                                            );
                                        }
                                        BenchmarkSubTab::Internet => {
                                            let max_net = net_d.max(net_u).max(100.0);
                                            draw_metric_gauge(
                                                ui,
                                                "Download",
                                                format!("{} Mbps", six_character_ratio(net_d)),
                                                Some((net_d / max_net) * 3.0),
                                                hig_green(ui),
                                            );
                                            ui.add_space(SPACE_SM);
                                            draw_metric_gauge(
                                                ui,
                                                "Upload",
                                                format!("{} Mbps", six_character_ratio(net_u)),
                                                Some((net_u / max_net) * 3.0),
                                                hig_blue(ui),
                                            );
                                        }
                                    }
                                });

                                ui.add_space(SPACE_MD);

                                // Structured Recent Benchmark History Table filtered to active tab
                                // (with `All` available under `OverallScore`)
                                hig_card(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.vertical(|ui| {
                                            hig_card_header(
                                                ui,
                                                "Recent Benchmark History",
                                                "Persisted runs stored locally (up to 100 entries per category).",
                                                accent,
                                            );
                                        });
                                        if active_tab == BenchmarkSubTab::OverallScore {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::TOP),
                                                |ui| {
                                                    for (filter_val, lbl) in [
                                                        (
                                                            Some(BenchmarkCategory::Internet),
                                                            "Network",
                                                        ),
                                                        (Some(BenchmarkCategory::Disk), "Disk"),
                                                        (Some(BenchmarkCategory::GPU), "GPU"),
                                                        (Some(BenchmarkCategory::CPU), "CPU"),
                                                        (None, "All"),
                                                    ] {
                                                        if ui
                                                            .selectable_label(
                                                                self.bench_history_filter
                                                                    == filter_val,
                                                                lbl,
                                                            )
                                                            .clicked()
                                                        {
                                                            self.bench_history_filter = filter_val;
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                    });

                                    let effective_filter = match active_tab.category() {
                                        Some(cat) => Some(cat),
                                        None => self.bench_history_filter,
                                    };
                                    let st = self
                                        .bench_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner());
                                    let cats_to_show: &[BenchmarkCategory] = match effective_filter {
                                        Some(c) => std::slice::from_ref(match c {
                                            BenchmarkCategory::CPU => &BenchmarkCategory::CPU,
                                            BenchmarkCategory::GPU => &BenchmarkCategory::GPU,
                                            BenchmarkCategory::Disk => &BenchmarkCategory::Disk,
                                            BenchmarkCategory::Internet => {
                                                &BenchmarkCategory::Internet
                                            }
                                        }),
                                        None => &BenchmarkCategory::ALL,
                                    };

                                    let mut rows: Vec<(
                                        BenchmarkCategory,
                                        i64,
                                        f64,
                                        f64,
                                        Option<f64>,
                                        String,
                                    )> = Vec::new();
                                    for &cat in cats_to_show {
                                        let entries = st.history.entries(cat);
                                        for (idx, e) in entries.iter().take(15).enumerate() {
                                            let delta_pct = entries.get(idx + 1).and_then(|prev| {
                                                if prev.left > 0.0
                                                    && prev.left.is_finite()
                                                    && e.left.is_finite()
                                                {
                                                    Some(((e.left - prev.left) / prev.left) * 100.0)
                                                } else {
                                                    None
                                                }
                                            });
                                            rows.push((
                                                cat,
                                                e.recorded_at,
                                                e.left,
                                                e.right,
                                                delta_pct,
                                                e.note.clone(),
                                            ));
                                        }
                                    }
                                    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
                                    rows.truncate(25);

                                    if rows.is_empty() {
                                        ui.label(
                                            RichText::new(
                                                "No saved benchmark runs yet. Click Start above to record baseline history.",
                                            )
                                            .color(ui.visuals().weak_text_color()),
                                        );
                                    } else {
                                        egui::ScrollArea::horizontal()
                                            .id_salt("bench_history_table_scroll")
                                            .show(ui, |ui| {
                                                egui::Grid::new("bench_history_table")
                                                    .num_columns(6)
                                                    .striped(true)
                                                    .spacing([14.0, 6.0])
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new("Category").strong(),
                                                        );
                                                        ui.label(
                                                            RichText::new("Timestamp").strong(),
                                                        );
                                                        ui.label(RichText::new("Primary").strong());
                                                        ui.label(
                                                            RichText::new("Secondary").strong(),
                                                        );
                                                        ui.label(RichText::new("Delta").strong());
                                                        ui.label(RichText::new("Note").strong());
                                                        ui.end_row();
                                                        for (cat, ts, left, right, delta, note) in
                                                            rows
                                                        {
                                                            let (cat_lbl, cat_col, p_unit, s_unit) =
                                                                match cat {
                                                                    BenchmarkCategory::CPU => (
                                                                        "CPU",
                                                                        hig_blue(ui),
                                                                        "Mops/s",
                                                                        "Mops/s",
                                                                    ),
                                                                    BenchmarkCategory::GPU => (
                                                                        "GPU",
                                                                        hig_purple(ui),
                                                                        "GFLOPS",
                                                                        "GFLOPS",
                                                                    ),
                                                                    BenchmarkCategory::Disk => (
                                                                        "Disk",
                                                                        hig_amber(ui),
                                                                        "MB/s",
                                                                        "MB/s",
                                                                    ),
                                                                    BenchmarkCategory::Internet => (
                                                                        "Network",
                                                                        hig_green(ui),
                                                                        "Mbps",
                                                                        "Mbps",
                                                                    ),
                                                                };
                                                            hig_status_pill(ui, cat_lbl, cat_col);
                                                            ui.label(format_unix_timestamp_utc(ts));
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "{} {p_unit}",
                                                                    six_character_ratio(left)
                                                                ))
                                                                .strong(),
                                                            );
                                                            ui.label(format!(
                                                                "{} {s_unit}",
                                                                six_character_ratio(right)
                                                            ));
                                                            match delta {
                                                                Some(d) if d >= 0.5 => {
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "+{d:.1}%"
                                                                        ))
                                                                        .strong()
                                                                        .color(hig_green(ui)),
                                                                    );
                                                                }
                                                                Some(d) if d <= -0.5 => {
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "{d:.1}%"
                                                                        ))
                                                                        .strong()
                                                                        .color(hig_red(ui)),
                                                                    );
                                                                }
                                                                Some(d) => {
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "{d:+.1}%"
                                                                        ))
                                                                        .color(
                                                                            ui.visuals()
                                                                                .weak_text_color(),
                                                                        ),
                                                                    );
                                                                }
                                                                None => {
                                                                    ui.label(
                                                                        RichText::new("--").color(
                                                                            ui.visuals()
                                                                                .weak_text_color(),
                                                                        ),
                                                                    );
                                                                }
                                                            }
                                                            ui.label(
                                                                RichText::new(note)
                                                                    .font(FontId::proportional(
                                                                        TEXT_CAPTION,
                                                                    ))
                                                                    .color(
                                                                        ui.visuals()
                                                                            .weak_text_color(),
                                                                    ),
                                                            );
                                                            ui.end_row();
                                                        }
                                                    });
                                            });
                                    }
                                });
                            });
                    },
                );
            },
        );

        if let Some(suites) = requested_suites {
            self.launch_benchmark_worker(suites);
        }
    }

    fn launch_benchmark_worker(&self, suites: Vec<BenchmarkCategory>) {
        self.bench_cancel.store(false, AtomicOrdering::Relaxed);
        let state_arc = Arc::clone(&self.bench_state);
        let cancel_arc = Arc::clone(&self.bench_cancel);
        let gpu_handles = self
            .painter
            .render_state()
            .map(|rs| (rs.device.clone(), rs.queue.clone(), rs.target_format));

        {
            let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            if st.running {
                return;
            }
            st.running = true;
            st.progress = 0.0;
            st.status = "Starting...".to_string();
        }

        std::thread::spawn(move || {
            let duration = Duration::from_secs_f64(DEFAULT_BENCHMARK_DURATION_SECS);
            let total_suites = suites.len().max(1) as f32;
            for (idx, cat) in suites.into_iter().enumerate() {
                if cancel_arc.load(AtomicOrdering::Relaxed) {
                    break;
                }
                let base_p = (idx as f32) / total_suites;
                let span_p = 1.0 / total_suites;
                {
                    let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                    st.active_suite = cat.as_str().to_string();
                    st.status = format!("Running {} benchmark...", cat.as_str());
                }

                let now_ts = (now_unix_ms() / 1000) as i64;
                match cat {
                    BenchmarkCategory::CPU => {
                        let res = run_cpu_suite(duration, &cancel_arc, |p| {
                            if let Ok(mut st) = state_arc.lock() {
                                st.progress = base_p + p * span_p;
                            }
                        });
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        st.cpu_single_mops = res.single_core_mops;
                        st.cpu_multi_mops = res.multi_core_mops;
                        st.history.record(
                            BenchmarkCategory::CPU,
                            now_ts,
                            res.single_core_mops,
                            res.multi_core_mops,
                            &format!(
                                "SplitMix64 single={:.1} multi={:.1} Mops/s",
                                res.single_core_mops, res.multi_core_mops
                            ),
                        );
                        let _ = st.history.save(&default_benchmark_history_path());
                    }
                    BenchmarkCategory::GPU => {
                        let (comp, gfx, note) = if let Some((dev, queue, fmt)) = &gpu_handles {
                            let (c, g) = run_gpu_benchmark_offscreen(
                                dev,
                                queue,
                                *fmt,
                                duration,
                                &cancel_arc,
                                |p| {
                                    if let Ok(mut st) = state_arc.lock() {
                                        st.progress = base_p + p * span_p;
                                    }
                                },
                            );
                            (c, g, format!("wgpu compute={c:.1} gfx={g:.1} GFLOPS/s"))
                        } else {
                            (0.0, 0.0, "No wgpu device available".to_string())
                        };
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        st.gpu_compute_gflops = comp;
                        st.gpu_graphics_gflops = gfx;
                        st.history
                            .record(BenchmarkCategory::GPU, now_ts, comp, gfx, &note);
                        let _ = st.history.save(&default_benchmark_history_path());
                    }
                    BenchmarkCategory::Disk => {
                        let io = MacOsUncachedDiskIo;
                        let dir = std::env::temp_dir();
                        let res = run_disk_benchmark(&io, &dir, duration, &cancel_arc, None);
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        match res {
                            Ok(r) => {
                                st.disk_read_mbps = r.read_mb_per_sec;
                                st.disk_write_mbps = r.write_mb_per_sec;
                                st.history.record(
                                    BenchmarkCategory::Disk,
                                    now_ts,
                                    r.read_mb_per_sec,
                                    r.write_mb_per_sec,
                                    &format!(
                                        "F_NOCACHE+F_FULLFSYNC read={:.1} write={:.1} MB/s",
                                        r.read_mb_per_sec, r.write_mb_per_sec
                                    ),
                                );
                                let _ = st.history.save(&default_benchmark_history_path());
                            }
                            Err(err) => {
                                st.status = format!("Disk bench failed: {err}");
                            }
                        }
                    }
                    BenchmarkCategory::Internet => {
                        let (down, up, note) = run_internet_benchmark(duration, &cancel_arc);
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        st.net_down_mbps = down;
                        st.net_up_mbps = up;
                        st.history
                            .record(BenchmarkCategory::Internet, now_ts, down, up, &note);
                        let _ = st.history.save(&default_benchmark_history_path());
                    }
                }
            }

            let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
            st.progress = 1.0;
            st.active_suite = "Idle".to_string();
            if cancel_arc.load(AtomicOrdering::Relaxed) {
                st.status = "Cancelled".to_string();
            } else {
                st.status = "Completed".to_string();
            }
        });
    }

    fn draw_honesty_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let plat = HostPlatform::current();
        let honesty_sub = match plat {
            HostPlatform::MacOs => {
                "Audit which hardware and operating system sensors are directly measured, derived via fallback, or unavailable on this Mac."
            }
            HostPlatform::Windows => {
                "Audit which hardware and operating system sensors are directly measured, derived via fallback, or unavailable on this Windows PC."
            }
            HostPlatform::Linux => {
                "Audit which hardware and operating system sensors are directly measured, derived via fallback, or unavailable on this Linux host."
            }
        };
        hig_view_header(
            ui,
            "Measurement Honesty & Sensor Provenance",
            honesty_sub,
            accent,
        );

        let sp = &self.snapshot.hardware_telemetry.soc_power;
        let th = &self.snapshot.hardware_telemetry.thermals;
        let gpu_desc = if plat.is_macos() {
            "Apple Silicon GPU utilization"
        } else {
            "Dedicated / integrated GPU utilization"
        };
        let warn_desc = match plat {
            HostPlatform::MacOs => "macOS thermal pressure level",
            HostPlatform::Windows => "Windows thermal warning state",
            HostPlatform::Linux => "Linux thermal throttling warning state",
        };
        let items: [(&str, &str, &Metric<f64>, &str); 10] = [
            (
                "system.cpu_percent",
                "Host CPU utilization",
                &self.snapshot.system.cpu_percent,
                "%",
            ),
            (
                "system.mem_used_percent",
                "Physical memory used",
                &self.snapshot.system.mem_used_percent,
                "%",
            ),
            (
                "system.gpu_utilization_percent",
                gpu_desc,
                &self.snapshot.system.gpu_utilization_percent,
                "%",
            ),
            (
                "soc.package_watts",
                "Total processor / GPU package power",
                &sp.package_watts,
                "W",
            ),
            (
                "soc.system_power_in_watts",
                "System DC / wall input power",
                &sp.system_power_in_watts,
                "W",
            ),
            (
                "soc.p_cluster_residency_pct",
                "Performance cluster residency",
                &sp.p_cluster_active_residency_percent,
                "%",
            ),
            (
                "soc.e_cluster_residency_pct",
                "Efficiency cluster residency",
                &sp.e_cluster_active_residency_percent,
                "%",
            ),
            (
                "thermal.max_die_celsius",
                "Peak CPU / GPU thermal sensor",
                &th.max_die_celsius,
                "C",
            ),
            ("thermal.warning_level", warn_desc, &th.warning_level, ""),
            (
                "system.load_avg_1m",
                "1-minute processor load average",
                &self.snapshot.system.load_avg_1m,
                "",
            ),
        ];

        let mut authoritative_cnt = 0usize;
        let mut derived_cnt = 0usize;
        let mut unavailable_cnt = 0usize;
        for (_, _, m, _) in items {
            match m.state() {
                ValueState::Valid | ValueState::Zero => {
                    if m.provenance.quality == MetricQuality::Authoritative {
                        authoritative_cnt += 1;
                    } else {
                        derived_cnt += 1;
                    }
                }
                _ => unavailable_cnt += 1,
            }
        }

        egui::ScrollArea::vertical()
            .id_salt("honesty_view_scroll")
            .max_height((ui.available_height() - 4.0).max(200.0))
            .show(ui, |ui| {
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Coherence & Provenance Contract",
                        "Nexus validates cross-sensor totals and refuses to invent placeholder zeros when hardware channels require privileges or are absent.",
                        accent,
                    );
                    ui.horizontal_wrapped(|ui| {
                        match self.snapshot.first_coherence_fault() {
                            None => hig_status_pill(ui, "Coherence: Passed", hig_green(ui)),
                            Some(fault) => hig_status_pill(
                                ui,
                                &format!("Coherence Fault: {fault}"),
                                hig_red(ui),
                            ),
                        }
                        hig_status_pill(
                            ui,
                            &format!("Authoritative: {authoritative_cnt}"),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Fallback / Estimated: {derived_cnt}"),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Unavailable: {unavailable_cnt}"),
                            if unavailable_cnt > 0 {
                                hig_gray(ui)
                            } else {
                                hig_green(ui)
                            },
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "Repairs · clamped={} · unavailable={} · dedup={}",
                                self.snapshot.coherence_repairs.percentages_clamped,
                                self.snapshot.coherence_repairs.marked_unavailable,
                                self.snapshot.coherence_repairs.duplicate_rows_dropped
                            ),
                            hig_blue(ui),
                        );
                    });
                });

                ui.add_space(SPACE_SM);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Audited Sensor Provenance Matrix",
                        "Current reading, 8-state value contract, measurement quality tier, and collector origin.",
                        accent,
                    );
                    egui::ScrollArea::horizontal()
                        .id_salt("honesty_matrix_scroll")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            egui::Grid::new("honesty_provenance_grid")
                                .num_columns(5)
                                .striped(true)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Sensor").strong().color(accent));
                                    ui.label(RichText::new("Reading").strong().color(accent));
                                    ui.label(RichText::new("ValueState").strong().color(accent));
                                    ui.label(RichText::new("Quality").strong().color(accent));
                                    ui.label(
                                        RichText::new("Collector Source").strong().color(accent),
                                    );
                                    ui.end_row();

                                    for (name, desc, m, unit) in items {
                                        ui.vertical(|ui| {
                                            ui.set_min_width(220.0);
                                            ui.label(RichText::new(desc).strong());
                                            ui.label(
                                                RichText::new(name)
                                                    .font(FontId::proportional(TEXT_CAPTION))
                                                    .color(ui.visuals().weak_text_color()),
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            ui.set_min_width(72.0);
                                            ui.label(
                                                RichText::new(m.format_with_unit(1, unit))
                                                    .monospace(),
                                            );
                                        });
                                        let st = m.state();
                                        let st_col = match st {
                                            ValueState::Valid => hig_green(ui),
                                            ValueState::Zero => hig_blue(ui),
                                            ValueState::NotYetAvailable | ValueState::Stale => {
                                                hig_amber(ui)
                                            }
                                            ValueState::NotApplicable => hig_gray(ui),
                                            ValueState::Unsupported
                                            | ValueState::AccessDenied
                                            | ValueState::TransientError => hig_red(ui),
                                        };
                                        ui.horizontal(|ui| {
                                            hig_status_pill(ui, st.as_str(), st_col);
                                        });

                                        let q = m.provenance.quality;
                                        let q_col = match q {
                                            MetricQuality::Authoritative => hig_green(ui),
                                            MetricQuality::Fallback => hig_amber(ui),
                                            MetricQuality::Estimated => hig_blue(ui),
                                            MetricQuality::Unknown => hig_gray(ui),
                                        };
                                        ui.horizontal(|ui| {
                                            hig_status_pill(ui, q.as_str(), q_col);
                                        });

                                        ui.label(self.snapshot.source_name(m.provenance.source));
                                        ui.end_row();
                                    }
                                });
                        });
                });

                ui.add_space(SPACE_SM);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let (guide_title, guide_sub) = if cfg!(target_os = "macos") {
                        (
                            "Permissions & Feature Unlock Guide",
                            "Quick links and step-by-step instructions to unlock any permission-gated macOS telemetry or storage feature.",
                        )
                    } else if cfg!(target_os = "linux") {
                        (
                            "Linux Privileges & Capabilities Guide",
                            "How to unlock root-owned /proc descriptors, systemd control, and wireless netlink telemetry on Linux.",
                        )
                    } else {
                        (
                            "Windows Administrator & Privilege Guide",
                            "How to unlock protected SYSTEM processes, Service Control Manager actions, and volume scans on Windows.",
                        )
                    };

                    let draw_unlock_row = |ui: &mut egui::Ui,
                                           title: &str,
                                           bullet: &str,
                                           command: Option<(&str, &str)>,
                                           button_label: Option<&str>|
                     -> bool {
                        let mut clicked = false;
                        egui::Frame::new()
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(SPACE_MD as i8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        let text_w = if button_label.is_some() {
                                            (ui.available_width() - 190.0).max(180.0)
                                        } else {
                                            ui.available_width()
                                        };
                                        ui.set_max_width(text_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(title)
                                                    .font(FontId::proportional(TEXT_BODY))
                                                    .strong()
                                                    .color(ui.visuals().strong_text_color()),
                                            )
                                            .wrap(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(bullet)
                                                    .font(FontId::proportional(TEXT_BODY))
                                                    .color(ui.visuals().text_color()),
                                            )
                                            .wrap(),
                                        );
                                        if let Some((cmd, salt)) = command {
                                            ui.add_space(SPACE_XS);
                                            draw_hig_command_box(ui, cmd, salt);
                                        }
                                    });
                                    if let Some(btn_lbl) = button_label {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .button(
                                                        RichText::new(btn_lbl)
                                                            .font(FontId::proportional(TEXT_BODY))
                                                            .strong(),
                                                    )
                                                    .clicked()
                                                {
                                                    clicked = true;
                                                }
                                            },
                                        );
                                    }
                                });
                            });
                        ui.add_space(SPACE_XS);
                        clicked
                    };

                    egui::CollapsingHeader::new(
                        RichText::new(guide_title)
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    )
                    .id_salt("honesty_permissions_unlock_guide")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(guide_sub)
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.add_space(SPACE_XS);
                        if cfg!(target_os = "macos") {
                            if draw_unlock_row(
                                ui,
                                "Full Disk Access (Disk Space & Containers)",
                                "• Open System Settings › Privacy & Security › Full Disk Access and toggle Nexus System Monitor ON.",
                                None,
                                Some("Open Full Disk Access"),
                            ) {
                                crate::desktop_views::open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                                );
                            }
                            if draw_unlock_row(
                                ui,
                                "App Management (Safe Trash Uninstaller)",
                                "• Open System Settings › Privacy & Security › App Management and toggle Nexus System Monitor ON.",
                                None,
                                Some("Open App Management"),
                            ) {
                                crate::desktop_views::open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles",
                                );
                            }
                            if draw_unlock_row(
                                ui,
                                "Location Services (Wi-Fi SSID Names)",
                                "• Open System Settings › Privacy & Security › Location Services and toggle Nexus System Monitor ON.",
                                None,
                                Some("Open Location Services"),
                            ) {
                                crate::desktop_views::open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices",
                                );
                            }
                            if draw_unlock_row(
                                ui,
                                "Login Items & Extensions (Launchd & DriverKit)",
                                "• Open System Settings › General › Login Items & Extensions to manage background items or DriverKit extensions.",
                                None,
                                Some("Open Login Items"),
                            ) {
                                crate::desktop_views::open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                                );
                            }
                        } else if cfg!(target_os = "linux") {
                            if draw_unlock_row(
                                ui,
                                "Full Filesystem & /proc/[pid]/fd Attribution",
                                "• Elevate privileges or grant CAP_DAC_READ_SEARCH / CAP_SYS_PTRACE to inspect root-owned sockets and directories:",
                                Some(("sudo nexus-monitor", "honesty_sudo_linux_fs")),
                                Some("Reveal Binary"),
                            ) {
                                crate::desktop_views::reveal_app_in_finder();
                            }
                            let _ = draw_unlock_row(
                                ui,
                                "Wireless & Netlink RF Scanning",
                                "• Grant CAP_NET_ADMIN for active nl80211 Wi-Fi scans:",
                                Some((
                                    "sudo setcap cap_net_admin+ep ./nexus-monitor",
                                    "honesty_setcap_linux",
                                )),
                                None,
                            );
                        } else if draw_unlock_row(
                            ui,
                            "Administrator Elevation (SYSTEM Processes & SCM)",
                            "• Right-click nexus-monitor.exe and choose Run as administrator to inspect protected SYSTEM processes and control services.",
                            None,
                            Some("Reveal Executable"),
                        ) {
                            crate::desktop_views::reveal_app_in_finder();
                        }

                        if cfg!(windows) {
                            if draw_unlock_row(
                                ui,
                                "Root Daemons & Kernel Sockets (SYSTEM)",
                                "• Run an elevated Administrator terminal to inspect all system-wide handles:",
                                Some(("nexus.exe top", "honesty_sudo_windows")),
                                Some("Reveal Binary"),
                            ) {
                                crate::desktop_views::reveal_app_in_finder();
                            }
                        } else if cfg!(target_os = "macos")
                            && draw_unlock_row(
                                ui,
                                "Root Daemons & Kernel Sockets (UID 0)",
                                "• Elevate privileges in Terminal to inspect root-owned process footprints and socket PIDs:",
                                Some(("sudo nexus-monitor", "honesty_sudo_macos")),
                                Some("Reveal App in Finder"),
                            )
                        {
                            crate::desktop_views::reveal_app_in_finder();
                        }
                    });
                });
            });
    }

    fn embed_disk_shader_with_mode(
        &self,
        ui: &mut egui::Ui,
        size: Vec2,
        mode: i32,
    ) -> egui::Response {
        let elapsed = if self.gaming_mode.visual_throttle().background_shaders_paused {
            0.0
        } else {
            self.start_instant.elapsed().as_secs_f32()
        };
        let pass = if mode == 3 {
            ShaderPassKind::VectorTunnel {
                time_sec: elapsed,
                viewport: [size.x.max(1.0), size.y.max(1.0)],
                edr_headroom: self.edr_headroom,
            }
        } else {
            let progress = if self.disk_scanning {
                self.disk_scan_progress.clamp(0.02, 1.0)
            } else {
                1.0
            };
            let uniforms = GpuDiskUniforms {
                viewport: [size.x.max(1.0), size.y.max(1.0)],
                time: elapsed,
                progress,
                completion: self.disk_scan_completion,
                blob_count: (self.disk_blobs.len().min(16)) as i32,
                mode,
                water_level: self.disk_water_level,
                patterned: i32::from(self.disk_patterned),
                flat: i32::from(self.gaming_mode.active),
                _pad0: [0.0, 0.0],
                ground: [0.04, 0.06, 0.09, 1.0],
                empty: [0.08, 0.10, 0.14, 1.0],
            };
            ShaderPassKind::DiskSpace {
                blobs: self.disk_blobs.clone(),
                uniforms,
            }
        };
        embed_wgsl_pass(ui, self.target_format, size, pass)
    }

    /// Entry point for every process action: applies the refusal rules, then either asks for
    /// confirmation or runs the action at once when its "Do not ask again" flag is set.
    fn request_process_action(
        &mut self,
        targets: Vec<(ProcessKey, String)>,
        action: ProcAction,
        priority: Option<i32>,
    ) {
        let args = ActionArgs {
            priority,
            ..ActionArgs::default()
        };
        self.request_process_action_with(targets, action, args);
    }

    /// Like `request_process_action`, with the signal or CPU list for the new 7b actions.
    fn request_process_action_with(
        &mut self,
        targets: Vec<(ProcessKey, String)>,
        action: ProcAction,
        args: ActionArgs,
    ) {
        self.request_process_action_origin(
            targets,
            action,
            args,
            crate::confirm::ActionOrigin::Pointer,
        );
    }

    /// The core entry point. `origin` decides whether skip flags may bypass the dialog.
    fn request_process_action_origin(
        &mut self,
        targets: Vec<(ProcessKey, String)>,
        action: ProcAction,
        args: ActionArgs,
        origin: crate::confirm::ActionOrigin,
    ) {
        let self_pid = std::process::id();
        let my_uid = crate::confirm::os_uid_of(self_pid);
        let mut allowed = Vec::new();
        let mut refused = Vec::new();
        for (key, name) in targets {
            let owner = crate::confirm::os_uid_of(u32::try_from(key.pid).unwrap_or(0));
            match crate::confirm::refusal(key.pid, &name, self_pid, owner, my_uid) {
                Some(msg) => refused.push(msg),
                None => allowed.push((key, name)),
            }
        }
        if allowed.is_empty() {
            if !refused.is_empty() {
                self.action_status = refused.join(" ");
            }
            return;
        }
        if crate::confirm::must_confirm(&self.confirm_skips, action, origin) {
            if !refused.is_empty() {
                self.action_status = refused.join(" ");
            }
            self.pending_confirm = Some(PendingConfirm {
                action,
                targets: allowed,
                args,
                dont_ask: false,
                focus_pending: true,
            });
        } else {
            self.execute_process_action(&allowed, action, &args, &refused);
        }
    }

    /// Runs the action for real (`dry_run = false`) on every target and reports the result.
    fn execute_process_action(
        &mut self,
        targets: &[(ProcessKey, String)],
        action: ProcAction,
        args: &ActionArgs,
        refused: &[String],
    ) {
        let mut done = 0usize;
        let mut failures = Vec::new();
        let label = args.label(action);
        for (key, name) in targets {
            let result = if action == ProcAction::SetAffinity {
                self.action_coord
                    .execute_affinity(key, args.cpus.as_deref().unwrap_or(&[]), false)
            } else {
                self.action_coord.execute(
                    key,
                    ActionRequest {
                        action_type: action.action_type(),
                        signal: args.signal.map(|(n, _)| n),
                        priority: args.priority,
                    },
                    false,
                )
            };
            match result {
                Ok(()) => done += 1,
                Err(e) => failures.push(format!(
                    "{} failed for {} (PID {}): {}.",
                    label,
                    name,
                    key.pid,
                    crate::confirm::describe_error(&e)
                )),
            }
        }
        let mut parts = Vec::new();
        if done > 0 {
            let who = match targets {
                [(k, n)] => format!("{n} (PID {})", k.pid),
                _ => format!("{done} processes"),
            };
            parts.push(format!("{label} sent to {who}."));
        }
        parts.extend(failures);
        parts.extend(refused.iter().cloned());
        self.action_status = parts.join(" ");
    }

    /// Draws the confirm dialog for a pending process action.
    fn draw_process_confirm(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.pending_confirm.take() else {
            return;
        };
        let mut run = false;
        let mut cancel = false;
        let style_spec = self.style_spec;
        let style_tokens = self.style_tokens;
        let reduced_motion = crate::theme::os_prefers_reduced_motion();
        // Ending a process needs a press-and-hold, not a single click.
        let destructive = matches!(
            p.action,
            ProcAction::Quit | ProcAction::ForceQuit | ProcAction::Signal
        );
        let modal = egui::Modal::new(egui::Id::unique("process_confirm_modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(format!("{}?", p.args.label(p.action)));
            ui.add_space(SPACE_SM);
            ui.label(p.args.effect(p.action));
            ui.add_space(SPACE_SM);
            egui::ScrollArea::vertical()
                .id_salt("process_confirm_targets")
                .max_height(220.0)
                .show(ui, |ui| {
                    for (key, name) in &p.targets {
                        ui.label(format!("{name}  (PID {})", key.pid));
                    }
                });
            if let Some(n) = p.args.priority {
                ui.label(format!("Nice value: {n:+}"));
                if crate::confirm::nice_needs_privileges(n) {
                    ui.label("A value below 0 needs administrator rights. The OS error is shown if it is refused.");
                }
            }
            if let Some(list) = p
                .args
                .cpus
                .as_deref()
                .and_then(nexus_automation::affinity_cpu_list)
            {
                ui.label(format!("Allowed CPUs: {list}"));
            }
            ui.add_space(SPACE_SM);
            if crate::confirm::can_skip(p.action) {
                ui.checkbox(&mut p.dont_ask, "Do not ask again for this action");
                ui.add_space(SPACE_SM);
            }
            ui.horizontal(|ui| {
                let cancel_btn = ui.button("Cancel");
                if p.focus_pending {
                    cancel_btn.request_focus();
                    p.focus_pending = false;
                }
                if cancel_btn.clicked() {
                    cancel = true;
                }
                if destructive {
                    let label = format!("Hold to {}", p.args.label(p.action));
                    let (resp, confirmed) = crate::style_painters::hold_to_confirm_button(
                        ui,
                        &label,
                        crate::style_painters::DEFAULT_HOLD_SECS,
                        style_spec,
                        &style_tokens,
                        reduced_motion,
                    );
                    resp.on_hover_text(
                        "Press and hold (pointer, Space or Enter) for about 0.7 s to confirm",
                    );
                    if confirmed {
                        run = true;
                    }
                } else if ui.button(p.args.label(p.action)).clicked() {
                    run = true;
                }
            });
        });
        if modal.should_close() {
            cancel = true;
        }
        if run {
            if p.dont_ask && crate::confirm::can_skip(p.action) {
                self.confirm_skips.set(p.action, true);
                self.mark_prefs_dirty();
            }
            let refused: Vec<String> = Vec::new();
            self.execute_process_action(&p.targets, p.action, &p.args, &refused);
        } else if !cancel {
            self.pending_confirm = Some(p);
        }
    }
}

/// A process action waiting for the user's confirm or cancel.
struct PendingConfirm {
    action: ProcAction,
    targets: Vec<(ProcessKey, String)>,
    args: ActionArgs,
    dont_ask: bool,
    focus_pending: bool,
}

/// Extra input for a process action: nice value, signal, or allowed CPUs.
#[derive(Debug, Clone, Default)]
struct ActionArgs {
    priority: Option<i32>,
    /// Signal number and short name, for `ProcAction::Signal`.
    signal: Option<(i32, &'static str)>,
    cpus: Option<Vec<usize>>,
}

impl ActionArgs {
    fn label(&self, action: ProcAction) -> String {
        match (action, self.signal) {
            (ProcAction::Signal, Some((_, name))) => format!("Send SIG{name}"),
            _ => action.label().to_string(),
        }
    }

    fn effect(&self, action: ProcAction) -> String {
        match (action, self.signal) {
            (ProcAction::Signal, Some((n, name))) => {
                format!(
                    "Sends SIG{name} (signal {n}) to the process. What happens depends on the program."
                )
            }
            _ => action.effect().to_string(),
        }
    }
}

/// Set Priority dialog: pick a nice value, then the confirm dialog follows.
struct PriorityDialog {
    targets: Vec<(ProcessKey, String)>,
    nice: i32,
}

/// Set Affinity dialog (Linux): one checkbox per CPU, then the confirm dialog follows.
struct AffinityDialog {
    targets: Vec<(ProcessKey, String)>,
    cpus: Vec<bool>,
    /// Filled by the worker thread that runs `taskset`. `None` once applied.
    loading: Option<AffinitySlot>,
}

/// Result of the background affinity read: `Some(Some(list))`, `Some(None)` when unknown.
type AffinitySlot = Arc<Mutex<Option<Option<Vec<usize>>>>>;

/// Keeps a "name (value)" leader chip short so it never wraps inside a narrow card.
fn shorten_leader(text: &str) -> String {
    const MAX_CHARS: usize = 28;
    match text.rsplit_once(" (") {
        Some((name, value)) if name.chars().count() > MAX_CHARS - 8 => {
            let head: String = name.chars().take(MAX_CHARS - 9).collect();
            format!("{head}… ({value}")
        }
        _ => text.to_string(),
    }
}

/// Actions offered by the Processes selection toolbar and context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcessRowAction {
    Inspect,
    Quit,
    ForceQuit,
    Suspend,
    Resume,
    Priority,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Affinity,
    /// Index into `nexus_automation::common_signals()`.
    Signal(usize),
    EfficiencyMode(bool),
    Pin,
    CopyPid,
    CopyName,
}

impl ProcessRowAction {
    const ALL: &[Self] = &[
        Self::Inspect,
        Self::Quit,
        Self::ForceQuit,
        Self::Suspend,
        Self::Resume,
        Self::Priority,
        #[cfg(not(target_os = "macos"))]
        Self::Affinity,
        Self::Pin,
        Self::CopyPid,
        Self::CopyName,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Inspect",
            Self::Quit => "Quit",
            Self::ForceQuit => "Force Quit",
            Self::Suspend => "Suspend",
            Self::Resume => "Resume",
            Self::Priority => "Priority...",
            Self::Affinity => "Affinity...",
            Self::Signal(_) => "Send Signal",
            Self::EfficiencyMode(true) => "Enable Efficiency Mode (EcoQoS)",
            Self::EfficiencyMode(false) => "Disable Efficiency Mode (EcoQoS)",
            Self::Pin => "Pin",
            Self::CopyPid => "Copy PID",
            Self::CopyName => "Copy Name",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Inspect => "Open Process Inspector dossier",
            Self::Quit => "Ask the selected processes to quit (asks first)",
            Self::ForceQuit => "End the selected processes at once (asks first)",
            Self::Suspend => "Freeze the selected processes (asks first)",
            Self::Resume => "Continue the selected suspended processes (asks first)",
            Self::Priority => "Set the nice value of the selected processes (asks first)",
            Self::Affinity => "Choose which CPUs the selected processes may use (asks first)",
            Self::Signal(_) => "Send a signal to the selected processes (asks first)",
            Self::EfficiencyMode(_) => {
                "Toggle Efficiency Mode (EcoQoS / background throttling) on the selected processes"
            }
            Self::Pin => "Pin process record to SQLite SnapshotDatabase",
            Self::CopyPid => "Copy the selected PIDs",
            Self::CopyName => "Copy the selected process names",
        }
    }
}

impl ProcessRowAction {
    /// Why this action is off on this platform, or `None` when it is available.
    fn platform_reason(self) -> Option<&'static str> {
        match self {
            Self::Affinity if !nexus_automation::affinity_supported() => {
                Some(nexus_automation::affinity_unsupported_reason())
            }
            _ => None,
        }
    }
}

/// Draws the Send Signal submenu. Signals this platform cannot send are disabled with a reason.
fn signal_menu(ui: &mut egui::Ui, enabled: bool) -> Option<ProcessRowAction> {
    let mut out = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Send Signal", |ui| {
            for (i, sig) in nexus_automation::common_signals().iter().enumerate() {
                let text = format!("SIG{}  ({})", sig.name, sig.number);
                let r = ui.add_enabled(sig.supported, egui::Button::new(text));
                let r = if sig.supported {
                    r.on_hover_text("Asks first")
                } else {
                    r.on_disabled_hover_text(
                        "Windows cannot send this signal. Only Quit and Force Quit work there.",
                    )
                };
                if r.clicked() {
                    out = Some(ProcessRowAction::Signal(i));
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(ProcessRowAction::Signal(0).hint());
    });
    out
}

/// Draws the Efficiency Mode (EcoQoS) submenu for the Processes toolbar and context menu.
fn efficiency_mode_menu(ui: &mut egui::Ui, enabled: bool) -> Option<ProcessRowAction> {
    let mut out = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Efficiency Mode (EcoQoS)", |ui| {
            if ui
                .button("Enable")
                .on_hover_text("Enable EcoQoS / background efficiency throttling")
                .clicked()
            {
                out = Some(ProcessRowAction::EfficiencyMode(true));
                ui.close();
            }
            if ui
                .button("Disable")
                .on_hover_text("Disable EcoQoS / restore normal scheduling")
                .clicked()
            {
                out = Some(ProcessRowAction::EfficiencyMode(false));
                ui.close();
            }
        })
        .response
        .on_hover_text(ProcessRowAction::EfficiencyMode(true).hint());
    });
    out
}

/// Draws the action set once; used by both the toolbar and the context menu.
/// Returns the clicked action.
fn process_action_buttons(ui: &mut egui::Ui, enabled: bool) -> Option<ProcessRowAction> {
    let mut out = None;
    for &a in ProcessRowAction::ALL {
        let reason = a.platform_reason();
        let r = ui.add_enabled(enabled && reason.is_none(), egui::Button::new(a.label()));
        let r = match reason {
            Some(why) => r.on_disabled_hover_text(why),
            None => r.on_hover_text(a.hint()),
        };
        if r.clicked() {
            out = Some(a);
        }
    }
    if let Some(a) = efficiency_mode_menu(ui, enabled) {
        out = Some(a);
    }
    if let Some(a) = signal_menu(ui, enabled) {
        out = Some(a);
    }
    out
}

/// Inline actions on the dense Processes toolbar (at most three). `Inspect` is primary.
const PROCESS_BAR_INLINE: [ProcessRowAction; 3] = [
    ProcessRowAction::Inspect,
    ProcessRowAction::Suspend,
    ProcessRowAction::Resume,
];

/// Secondary actions in the "More actions" overflow menu.
const PROCESS_BAR_OVERFLOW: &[ProcessRowAction] = &[
    ProcessRowAction::Priority,
    #[cfg(not(target_os = "macos"))]
    ProcessRowAction::Affinity,
    ProcessRowAction::Pin,
    ProcessRowAction::CopyPid,
    ProcessRowAction::CopyName,
];

/// Destructive actions, last in the overflow menu. Each one opens the hold-to-confirm dialog.
const PROCESS_BAR_DESTRUCTIVE: [ProcessRowAction; 2] =
    [ProcessRowAction::Quit, ProcessRowAction::ForceQuit];

/// One dense toolbar button: hit target >= 24x24, tooltip, accessible name, and a 2.0 px
/// focus ring while it has keyboard focus.
fn process_bar_button(
    ui: &mut egui::Ui,
    action: ProcessRowAction,
    enabled: bool,
    primary: bool,
    spec: &crate::style::StyleSpec,
    tokens: &crate::style::ResolvedStyleTokens,
) -> egui::Response {
    let reason = action.platform_reason();
    let text = if primary {
        RichText::new(action.label())
            .strong()
            .color(tokens.text_accent)
    } else {
        RichText::new(action.label())
    };
    let mut button = egui::Button::new(text)
        .min_size(Vec2::splat(24.0))
        .corner_radius(CornerRadius::same(
            spec.geometry.control_radius.round().clamp(0.0, 255.0) as u8,
        ));
    if primary {
        button = button.stroke(Stroke::new(1.0, tokens.accent));
    }
    let resp = ui.add_enabled(enabled && reason.is_none(), button);
    let label = action.label();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), label));
    if resp.has_focus() {
        crate::style_painters::draw_focus_ring(
            ui.painter(),
            resp.rect,
            spec.geometry.control_radius,
            tokens,
        );
    }
    match reason {
        Some(why) => resp.on_disabled_hover_text(why),
        None => resp.on_hover_text(action.hint()),
    }
}

/// Dense Processes toolbar: Inspect (primary), Suspend, Resume inline; every other action
/// in a "More actions" overflow menu that fades in over `spec.motion.menu_ms` (~250 ms).
fn process_action_bar(
    ui: &mut egui::Ui,
    enabled: bool,
    spec: &crate::style::StyleSpec,
    tokens: &crate::style::ResolvedStyleTokens,
    reduced_motion: bool,
) -> Option<ProcessRowAction> {
    let mut out = None;
    for (i, &a) in PROCESS_BAR_INLINE.iter().enumerate() {
        if process_bar_button(ui, a, enabled, i == 0, spec, tokens).clicked() {
            out = Some(a);
        }
    }

    let anim_id = egui::Id::unique("nexus_process_more_actions_fade");
    let fade_secs = if reduced_motion {
        0.0
    } else {
        spec.motion.menu_ms / 1000.0
    };
    let more = egui::Button::new("More actions \u{25BE}")
        .min_size(Vec2::splat(24.0))
        .corner_radius(CornerRadius::same(
            spec.geometry.control_radius.round().clamp(0.0, 255.0) as u8,
        ));
    let (more_resp, menu) = ui
        .add_enabled_ui(enabled, |ui| {
            egui::containers::menu::MenuButton::from_button(more).ui(ui, |ui| {
                let t = ui.ctx().animate_bool_with_time(anim_id, true, fade_secs);
                ui.set_opacity(t);
                let mut picked = None;
                for &a in PROCESS_BAR_OVERFLOW {
                    let reason = a.platform_reason();
                    let r = ui.add_enabled(reason.is_none(), egui::Button::new(a.label()));
                    let r = match reason {
                        Some(why) => r.on_disabled_hover_text(why),
                        None => r.on_hover_text(a.hint()),
                    };
                    if r.clicked() {
                        picked = Some(a);
                    }
                }
                if let Some(a) = efficiency_mode_menu(ui, true) {
                    picked = Some(a);
                }
                if let Some(a) = signal_menu(ui, true) {
                    picked = Some(a);
                }
                ui.separator();
                for a in PROCESS_BAR_DESTRUCTIVE {
                    let r = ui
                        .button(RichText::new(a.label()).color(hig_red(ui)))
                        .on_hover_text(format!("{} (hold to confirm)", a.hint()));
                    if r.clicked() {
                        picked = Some(a);
                    }
                }
                if picked.is_some() {
                    ui.close();
                }
                picked
            })
        })
        .inner;
    if menu.is_none() {
        // Closed: reset so the next open fades in again.
        ui.ctx().animate_bool_with_time(anim_id, false, 0.0);
    }
    more_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, more_resp.enabled(), "More actions")
    });
    if more_resp.has_focus() {
        crate::style_painters::draw_focus_ring(
            ui.painter(),
            more_resp.rect,
            spec.geometry.control_radius,
            tokens,
        );
    }
    more_resp.on_hover_text("More actions: priority, copy, signals, quit and force quit");
    if let Some(a) = menu.and_then(|m| m.inner) {
        out = Some(a);
    }
    out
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
        let glass_cfg = glass_config_for(&self.app.theme);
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
            WindowEvent::Focused(true) => {
                if self.window_visible && !self.window_occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::Moved(_) | WindowEvent::Focused(false) => {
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

impl GuiApp {
    fn draw_screensaver_overlay(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let pointer_moved = ui
            .ctx()
            .input(|inp| inp.pointer.delta().length_sq() > 0.0 || inp.pointer.any_pressed());
        if pointer_moved {
            self.screensaver_last_pointer_activity = Instant::now();
        }

        let is_stale = self.last_snapshot_received_at.elapsed() > SCREENSAVER_STALENESS_LIMIT;
        let metric_load = |m: &Metric<f64>| -> f64 {
            if is_stale {
                return -1.0;
            }
            match m.reading {
                MetricReading::Measured { value, .. } if value.is_finite() => value,
                _ => -1.0,
            }
        };
        let cpu_load = metric_load(&self.snapshot.system.cpu_percent);
        let mem_load = metric_load(&self.snapshot.system.mem_used_percent);
        let gpu_load = metric_load(&self.snapshot.system.gpu_utilization_percent);
        let disk_load = self
            .snapshot
            .disks
            .first()
            .map(|d| metric_load(&d.root_used_percent))
            .unwrap_or(-1.0);

        let speed_boost = if cpu_load >= 0.0 {
            1.0 + (cpu_load as f32 / 100.0) * 0.6
        } else {
            1.0
        };

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("NEXUS VECTOR TUNNEL SCREENSAVER (F12 / ESC to exit)")
                        .font(FontId::new(13.0, FontFamily::Name("michroma".into())))
                        .color(accent),
                );
                if ui.button("Exit Screensaver").clicked() {
                    self.screensaver_active = false;
                }
            });

            let hud_h = 34.0;
            let avail = ui.available_size();
            let shader_size = Vec2::new(avail.x.max(1.0), (avail.y - hud_h).max(120.0));
            embed_wgsl_pass(
                ui,
                self.target_format,
                shader_size,
                ShaderPassKind::VectorTunnel {
                    time_sec: self.start_instant.elapsed().as_secs_f32() * speed_boost,
                    viewport: [shader_size.x, shader_size.y],
                    edr_headroom: self.edr_headroom,
                },
            );

            // Auto-fade bottom HUD legend after 8.0 seconds of pointer inactivity
            let inactive_s = self.screensaver_last_pointer_activity.elapsed().as_secs_f32();
            let alpha = if inactive_s <= 8.0 {
                1.0
            } else {
                (1.0 - (inactive_s - 8.0)).clamp(0.0, 1.0)
            };
            if alpha > 0.01 {
                let fmt_hud = |v: f64| -> String {
                    if v < 0.0 {
                        "n/a".to_string()
                    } else {
                        format!("{v:.1}%")
                    }
                };
                let hud_color = Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    (alpha * 255.0) as u8,
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "CPU: {}  |  Memory: {}  |  GPU: {}  |  Disk: {}  |  Press Esc to return to Nexus{}",
                            fmt_hud(cpu_load),
                            fmt_hud(mem_load),
                            fmt_hud(gpu_load),
                            fmt_hud(disk_load),
                            if is_stale { " [STALE >5s]" } else { "" }
                        ))
                        .monospace()
                        .color(hud_color),
                    );
                });
            }
        });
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

fn embed_wgsl_pass(
    ui: &mut egui::Ui,
    target_format: wgpu::TextureFormat,
    size: Vec2,
    pass: ShaderPassKind,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(size, egui::Sense::click().union(egui::Sense::hover()));
    let cb = Callback::new_paint_callback(
        rect,
        WgslPaintCallback {
            format: target_format,
            pass,
        },
    );
    ui.painter().add(cb);
    resp
}

fn empty_disk_report(root: &Path) -> DiskScanReport {
    let categories = DiskCategory::ALL
        .iter()
        .map(|&cat| CategoryTotal {
            category: cat,
            bytes: 0,
            file_count: 0,
            share_fraction: 1.0 / 7.0,
        })
        .collect();
    DiskScanReport {
        root_path: CompactString::from(root.to_string_lossy().as_ref()),
        total_bytes: 0,
        total_files: 0,
        categories,
        root_node: DiskNode {
            name: CompactString::from(root.file_name().and_then(|s| s.to_str()).unwrap_or("root")),
            full_path: CompactString::from(root.to_string_lossy().as_ref()),
            is_dir: true,
            size: 0,
            file_count: 0,
            folder_count: 0,
            category: DiskCategory::Other,
            children: Vec::new(),
        },
        top_directories: Vec::new(),
        largest_files: Vec::new(),
    }
}

fn list_trace_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("nexustrace"))
        .collect();
    files.sort();
    files.reverse();
    files
}

fn mean_opt(vals: &[Option<f64>]) -> Option<f64> {
    let mut sum = 0.0;
    let mut cnt = 0usize;
    for v in vals.iter().flatten() {
        if v.is_finite() {
            sum += *v;
            cnt += 1;
        }
    }
    if cnt > 0 {
        Some(sum / cnt as f64)
    } else {
        None
    }
}

fn fmt_opt(val: Option<f64>, unit: &str) -> String {
    match val {
        Some(v) if unit.is_empty() => format!("{v:.1}"),
        Some(v) => format!("{v:.1} {unit}"),
        None => "null".to_string(),
    }
}

fn load_winit_window_icon() -> Option<winit::window::Icon> {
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

fn configure_bundled_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_bundled_font_definitions());
}

/// Builds the app font set. Monospace starts with the bundled JetBrains Mono.
fn build_bundled_font_definitions() -> FontDefinitions {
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

fn save_color_image_png(image: &egui::ColorImage, path: &PathBuf) {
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
    let mut screenshot_redact = false;
    let mut auto_exit_ms: Option<u64> = None;
    let mut initial_view = GuiView::Dest(Destination::Summary);
    let mut initial_disk_mode: i32 = 1;
    let mut no_single_instance = false;
    let mut harness = LaunchHarnessOptions::default();

    let mut args = std::env::args().skip(1);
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

/// Runs timed offscreen `wgpu` Compute (`benchmarkCompute`) and Fragment (`benchmarkFragment`)
/// benchmark passes using `device.poll(wgpu::PollType::wait_indefinitely())` on each batch.
pub fn run_gpu_benchmark_offscreen(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target_format: wgpu::TextureFormat,
    duration: Duration,
    cancel: &AtomicBool,
    mut progress_cb: impl FnMut(f32),
) -> (f64, f64) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("nexus_bench_offscreen_wgsl"),
        source: wgpu::ShaderSource::Wgsl(SHADER_BENCHMARK_WGSL.into()),
    });

    let compute_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("nexus_bench_offscreen_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let compute_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("nexus_bench_offscreen_cpl"),
        bind_group_layouts: &[Some(&compute_bgl)],
        immediate_size: 0,
    });
    let compute_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("nexus_bench_offscreen_cp"),
        layout: Some(&compute_pl),
        module: &shader,
        entry_point: Some("benchmarkCompute"),
        compilation_options: Default::default(),
        cache: None,
    });
    let storage_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nexus_bench_offscreen_buf"),
        size: 16_384 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let compute_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nexus_bench_offscreen_bg"),
        layout: &compute_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: storage_buf.as_entire_binding(),
        }],
    });

    // Pass 1: Compute (256 workgroups * 64 threads * 512 FLOPs = 8,388,608 FLOPs per dispatch)
    const WORKGROUPS: u32 = 256;
    const THREADS_PER_WG: f64 = 64.0;
    const COMPUTE_FLOPS_PER_THREAD: f64 = 512.0;
    const DISPATCHES_PER_BATCH: u32 = 8;
    let flops_per_compute_batch = (WORKGROUPS as f64)
        * THREADS_PER_WG
        * COMPUTE_FLOPS_PER_THREAD
        * (DISPATCHES_PER_BATCH as f64);

    let comp_start = Instant::now();
    let mut comp_flops = 0.0_f64;
    let dur_secs = duration.as_secs_f64().max(1e-6);
    while comp_start.elapsed() < duration && !cancel.load(AtomicOrdering::Relaxed) {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("nexus_bench_comp_enc"),
        });
        {
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("nexus_bench_comp_pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&compute_pipe);
            cpass.set_bind_group(0, &compute_bg, &[]);
            for _ in 0..DISPATCHES_PER_BATCH {
                cpass.dispatch_workgroups(WORKGROUPS, 1, 1);
            }
        }
        queue.submit(Some(enc.finish()));
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        comp_flops += flops_per_compute_batch;
        progress_cb(((comp_start.elapsed().as_secs_f64() / dur_secs) * 0.5).clamp(0.0, 0.5) as f32);
    }
    let comp_gflops = comp_flops / (comp_start.elapsed().as_secs_f64().max(1e-6) * 1e9);

    // Pass 2: Offscreen Graphics (`benchmarkFragment`, 512 FLOPs/pixel over 1024x1024 target)
    let render_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("nexus_bench_offscreen_rpl"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let render_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nexus_bench_offscreen_rp"),
        layout: Some(&render_pl),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("benchmarkVertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("benchmarkFragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    const TEX_DIM: u32 = 1024;
    const GFX_DRAWS_PER_BATCH: u32 = 4;
    const FRAG_FLOPS_PER_PIXEL: f64 = 512.0;
    let flops_per_gfx_batch =
        (TEX_DIM as f64) * (TEX_DIM as f64) * FRAG_FLOPS_PER_PIXEL * (GFX_DRAWS_PER_BATCH as f64);

    let offscreen_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nexus_bench_offscreen_tex"),
        size: wgpu::Extent3d {
            width: TEX_DIM,
            height: TEX_DIM,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let offscreen_view = offscreen_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let gfx_start = Instant::now();
    let mut gfx_flops = 0.0_f64;
    while gfx_start.elapsed() < duration && !cancel.load(AtomicOrdering::Relaxed) {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("nexus_bench_gfx_enc"),
        });
        {
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nexus_bench_gfx_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &offscreen_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(&render_pipe);
            for _ in 0..GFX_DRAWS_PER_BATCH {
                rpass.draw(0..3, 0..1);
            }
        }
        queue.submit(Some(enc.finish()));
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        gfx_flops += flops_per_gfx_batch;
        progress_cb(
            (0.5 + (gfx_start.elapsed().as_secs_f64() / dur_secs) * 0.5).clamp(0.5, 1.0) as f32,
        );
    }
    let gfx_gflops = gfx_flops / (gfx_start.elapsed().as_secs_f64().max(1e-6) * 1e9);
    progress_cb(1.0);
    (comp_gflops, gfx_gflops)
}

/// Runs headless `wgpu` Compute (`benchmarkCompute`) and Fragment (`benchmarkFragment`)
/// benchmarks using a temporary current-thread Tokio runtime and default high-performance adapter
/// (falling back to software/Lavapipe adapter when running inside a headless VM or Wine).
pub fn run_headless_gpu_benchmark(duration: Duration, cancel: &AtomicBool) -> Option<(f64, f64)> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let instance = wgpu::Instance::default();
    let adapter = match rt.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    })) {
        Ok(a) => a,
        Err(_) => rt
            .block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: true,
                ..Default::default()
            }))
            .ok()?,
    };
    let (device, queue) = rt
        .block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .ok()?;
    Some(run_gpu_benchmark_offscreen(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8Unorm,
        duration,
        cancel,
        |_| {},
    ))
}

/// Runs an HTTP download/upload transfer benchmark via `curl` (returning `(down_mbps, up_mbps, note)`).
/// Returns `0.0` honestly if offline or unreachable.
pub fn run_internet_benchmark(duration: Duration, cancel: &AtomicBool) -> (f64, f64, String) {
    if cancel.load(AtomicOrdering::Relaxed) {
        return (0.0, 0.0, "Cancelled".to_string());
    }
    let max_secs = duration.as_secs().clamp(2, 10).to_string();
    let curl_bin = if cfg!(target_os = "macos") && Path::new("/usr/bin/curl").exists() {
        "/usr/bin/curl"
    } else {
        "curl"
    };
    let dev_null = if cfg!(windows) { "NUL" } else { "/dev/null" };

    let mut down_cmd = std::process::Command::new(curl_bin);
    down_cmd.args([
        "-sS",
        "-o",
        dev_null,
        "--max-time",
        &max_secs,
        "-w",
        "%{speed_download}",
        "https://speed.cloudflare.com/__down?bytes=25000000",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        down_cmd.creation_flags(0x0800_0000);
    }
    let down_mbps = down_cmd
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        })
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|bps| (bps * 8.0) / 1_000_000.0)
        .unwrap_or(0.0);

    if cancel.load(AtomicOrdering::Relaxed) {
        return (down_mbps, 0.0, "Cancelled".to_string());
    }

    let tmp_upload = std::env::temp_dir().join(format!("nexus_up_{}.bin", std::process::id()));
    let _ = std::fs::write(&tmp_upload, vec![0xA5u8; 2 * 1024 * 1024]);
    let mut up_cmd = std::process::Command::new(curl_bin);
    up_cmd
        .args(["-sS", "-o", dev_null, "--max-time", &max_secs, "-T"])
        .arg(&tmp_upload)
        .args(["-w", "%{speed_upload}", "https://speed.cloudflare.com/__up"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        up_cmd.creation_flags(0x0800_0000);
    }
    let up_mbps = up_cmd
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        })
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|bps| (bps * 8.0) / 1_000_000.0)
        .unwrap_or(0.0);
    let _ = std::fs::remove_file(&tmp_upload);

    let note = if down_mbps == 0.0 && up_mbps == 0.0 {
        "Offline or transfer endpoint unreachable".to_string()
    } else {
        format!("curl HTTP down={down_mbps:.2} Mbps up={up_mbps:.2} Mbps")
    };
    (down_mbps, up_mbps, note)
}

fn measured_opt(m: &Metric<f64>) -> Option<f64> {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => Some(value),
        _ => None,
    }
}

fn measured_zero(m: &Metric<f64>) -> f64 {
    measured_opt(m).unwrap_or(0.0)
}

fn sum_measured_metrics<'a>(iter: impl IntoIterator<Item = &'a Metric<f64>>) -> Option<f64> {
    let mut sum = 0.0;
    let mut any = false;
    for m in iter {
        if let Some(v) = measured_opt(m) {
            sum += v;
            any = true;
        }
    }
    any.then_some(sum)
}

fn push_graph_sample(
    graph: &mut CompressedHistoryGraph,
    pre_sec: f64,
    sec: f64,
    seed_two_points: bool,
    val: Option<f64>,
) {
    let clean = val.filter(|v| v.is_finite());
    if seed_two_points {
        graph.push_raw(pre_sec, clean);
    }
    graph.push_raw(sec, clean);
}

fn push_graph_metric(
    graph: &mut CompressedHistoryGraph,
    pre_sec: f64,
    sec: f64,
    seed_two_points: bool,
    m: &Metric<f64>,
) {
    if seed_two_points {
        graph.push_metric(pre_sec, m);
    }
    graph.push_metric(sec, m);
}

fn stepped_control_fill(base: Color32, is_dark: bool) -> Color32 {
    let (tr, tg, tb, t) = if is_dark {
        (255.0_f32, 255.0_f32, 255.0_f32, 0.22_f32)
    } else {
        (15.0_f32, 23.0_f32, 42.0_f32, 0.18_f32)
    };
    let lerp = |a: u8, b: f32| -> u8 {
        ((f32::from(a) * (1.0 - t) + b * t).round().clamp(0.0, 255.0)) as u8
    };
    let alpha = if base.a() < 200 { 220 } else { base.a() };
    Color32::from_rgba_unmultiplied(
        lerp(base.r(), tr),
        lerp(base.g(), tg),
        lerp(base.b(), tb),
        alpha,
    )
}

fn draw_legend_item(ui: &mut egui::Ui, color: Color32, text: &str, font: FontId) {
    let galley = egui::WidgetText::from(RichText::new(text).font(font.clone()).color(color))
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, font);
    let dot_col_w = 12.0_f32;
    let size = Vec2::new(dot_col_w + galley.size().x, galley.size().y.max(14.0));
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .circle_filled(egui::pos2(rect.left() + 4.0, rect.center().y), 3.5, color);
        ui.painter().galley(
            egui::pos2(
                rect.left() + dot_col_w,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_responsive_bar_row(
    ui: &mut egui::Ui,
    label_text: &str,
    strong_label: bool,
    caption_font: bool,
    frac: f32,
    bar_height: f32,
    bar_color: Color32,
    value_text: &str,
    value_color: Option<Color32>,
) {
    let avail = ui.available_width().max(160.0);
    let gap = ui.spacing().item_spacing.x;
    let val_w = 64.0_f32;
    let bar_w = (avail * 0.28).clamp(56.0, 105.0);
    let name_w = (avail - val_w - bar_w - gap * 2.0).max(60.0);
    let row_h = 18.0_f32;
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(avail, row_h), egui::Sense::hover());

    let mut lbl_rt = RichText::new(label_text);
    if strong_label {
        lbl_rt = lbl_rt.strong();
    }
    if caption_font {
        lbl_rt = lbl_rt.font(FontId::proportional(TEXT_CAPTION));
    }
    let name_rect = egui::Rect::from_min_max(
        row_rect.min,
        egui::pos2(row_rect.left() + name_w, row_rect.bottom()),
    );
    let mut name_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(name_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    // Intersect with parent clip rect (e.g. ScrollArea viewport) instead of
    // replacing it, so scrolled rows never paint over adjacent cards.
    name_ui.shrink_clip_rect(name_rect);
    name_ui.add(egui::Label::new(lbl_rt).truncate());

    let bar_left = name_rect.right() + gap;
    let bar_top = row_rect.center().y - bar_height * 0.5;
    let bar_rect = egui::Rect::from_min_max(
        egui::pos2(bar_left, bar_top),
        egui::pos2(
            (bar_left + bar_w).min(row_rect.right() - val_w - gap),
            bar_top + bar_height,
        ),
    );
    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    draw_hig_progress_bar(
        &mut bar_ui,
        bar_rect.width(),
        bar_height,
        frac.clamp(0.0, 1.0),
        bar_color,
    );

    let mut val_rt = RichText::new(value_text);
    if caption_font {
        val_rt = val_rt.font(FontId::proportional(TEXT_CAPTION));
    }
    if let Some(c) = value_color {
        val_rt = val_rt.color(c);
    }
    let val_rect = egui::Rect::from_min_max(
        egui::pos2(
            (row_rect.right() - val_w).max(bar_rect.right() + gap),
            row_rect.top(),
        ),
        row_rect.max,
    );
    let mut val_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(val_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    val_ui.add(egui::Label::new(val_rt).wrap_mode(egui::TextWrapMode::Extend));
}

fn draw_hig_progress_bar(ui: &mut egui::Ui, width: f32, height: f32, frac: f32, fill: Color32) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width.max(40.0), height), egui::Sense::hover());
    if let Some((spec, tokens)) = crate::desktop_views::ui_style_of(ui.ctx()) {
        crate::style_painters::draw_styled_meter(
            &ui.painter_at(rect),
            rect,
            frac,
            spec,
            &tokens,
            fill,
        );
        return;
    }
    let track = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 18)
    };
    let radius = CornerRadius::same((height * 0.5).round().max(2.0) as u8);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, radius, track);
    let clamped = frac.clamp(0.0, 1.0);
    let fw = (rect.width() * clamped).max(if clamped > 0.005 { height } else { 0.0 });
    if fw > 0.5 {
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(fw.min(rect.width()), rect.height())),
            radius,
            fill,
        );
    }
}

fn draw_stacked_bar(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    radius: u8,
    segments: &[(&str, f64, Color32)],
    total: f64,
) {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width.max(40.0), height), egui::Sense::hover());
    let track = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 18)
    };
    let cr = CornerRadius::same(radius);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, cr, track);

    let denom = if total.is_finite() && total > 0.0 {
        total
    } else {
        segments
            .iter()
            .map(|(_, v, _)| v.max(0.0))
            .sum::<f64>()
            .max(1e-9)
    };

    let mut cur_x = rect.min.x;
    let total_w = rect.width();
    for (idx, (_, val, col)) in segments.iter().enumerate() {
        let frac = (val.max(0.0) / denom).clamp(0.0, 1.0) as f32;
        if frac <= 0.001 {
            continue;
        }
        let seg_w = (total_w * frac).min(rect.max.x - cur_x);
        if seg_w <= 0.5 {
            continue;
        }
        let seg_rect = Rect::from_min_size(Pos2::new(cur_x, rect.min.y), Vec2::new(seg_w, height));
        let seg_cr = if idx == 0 && (cur_x + seg_w + 1.0) >= rect.max.x {
            cr
        } else if idx == 0 {
            CornerRadius {
                nw: radius,
                sw: radius,
                ne: 0,
                se: 0,
            }
        } else if (cur_x + seg_w + 1.0) >= rect.max.x {
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: radius,
                se: radius,
            }
        } else {
            CornerRadius::ZERO
        };
        painter.rect_filled(seg_rect, seg_cr, *col);
        cur_x += seg_w;
    }

    if resp.hovered() && !segments.is_empty() {
        resp.on_hover_ui(|ui| {
            for (lbl, val, col) in segments {
                let pct = (val.max(0.0) / denom) * 100.0;
                ui.colored_label(*col, format!("{lbl}: {pct:.1}%"));
            }
        });
    }
}

/// The unit a VFD bar shows for a sensor (same rule as the VFD face).
/// A metric with its unit. Bytes per second read as KiB/s, MiB/s, GiB/s (`format_bytes`).
fn format_metric_with_unit(m: &Metric<f64>, unit: &str) -> String {
    if unit == "B/s" {
        format!("{}/s", format_metric_bytes(m))
    } else {
        m.format_with_unit(1, unit)
    }
}

/// A sensor value with its unit. Bytes per second read as KiB/s, MiB/s, GiB/s.
fn format_sensor_value(v: &SensorValue, unit: &str) -> String {
    match v {
        SensorValue::Numeric(m) => format_metric_with_unit(m, unit),
        other => other.format_display(unit),
    }
}

/// A 76 px ring gauge: track, arc for `frac` (None draws only the track), the value text and
/// a caption. The `gauge` face draws with it.
fn draw_gauge_ring(ui: &mut egui::Ui, frac: Option<f64>, text: &str, caption: &str, col: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(76.0, 76.0), egui::Sense::hover());
    let center = rect.center();
    let radius = 31.0;
    let track = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 22)
    };
    let painter = ui.painter_at(rect);
    painter.circle_stroke(center, radius, Stroke::new(7.0, track));
    let frac = frac.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    if frac > 0.01 {
        let steps = ((frac * 36.0).ceil() as usize).max(2);
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = (i as f32) / (steps as f32);
            let angle = -std::f32::consts::FRAC_PI_2 + t * frac * std::f32::consts::TAU;
            pts.push(Pos2::new(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(7.0, col)));
    }
    painter.text(
        center - Vec2::new(0.0, 6.0),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::proportional(TEXT_TITLE),
        col,
    );
    painter.text(
        center + Vec2::new(0.0, 12.0),
        egui::Align2::CENTER_CENTER,
        caption,
        FontId::proportional(TEXT_CAPTION),
        ui.visuals().weak_text_color(),
    );
}

fn human_sensor_subtitle(sp: &SensorPath, snap: &SystemSnapshot) -> String {
    let plat = HostPlatform::current();
    match (
        sp.category.as_str(),
        sp.instance.as_str(),
        sp.metric.as_str(),
    ) {
        ("cpu", "total", "utilization") => "Host CPU utilization".to_string(),
        ("cpu", "[Group:AllCores]", "utilization") => "Per-core CPU utilization".to_string(),
        ("cpu", "[P-Cluster]", _) => "Performance core cluster".to_string(),
        ("cpu", "[E-Cluster]", _) => "Efficiency core cluster".to_string(),
        ("memory", "system", "used_percent") => "Physical memory utilization".to_string(),
        ("memory", "system", "pressure") => match plat {
            HostPlatform::MacOs => "macOS memory pressure index".to_string(),
            HostPlatform::Windows => "Windows memory pressure index".to_string(),
            HostPlatform::Linux => "Linux memory pressure index".to_string(),
        },
        ("gpu", "0", "utilization") => {
            if plat.is_macos() {
                "Apple Silicon GPU activity".to_string()
            } else if !snap.system.gpu_model.is_empty() {
                format!("{} GPU activity", snap.system.gpu_model)
            } else {
                "Dedicated / integrated GPU activity".to_string()
            }
        }
        ("soc", "package", "watts") => "Processor & GPU package power".to_string(),
        ("soc", "p_cluster", "residency") => "Processor core & cluster residency".to_string(),
        ("soc", "e_cluster", "residency") => "Efficiency core cluster residency".to_string(),
        ("thermal", _, "celsius") => "Hardware thermal sensor".to_string(),
        ("disk", _, "categories") => "Storage category breakdown".to_string(),
        ("os", "system", "uptime") => "System host uptime".to_string(),
        (cat, inst, met) => {
            let pretty_inst = inst
                .trim_start_matches('[')
                .trim_end_matches(']')
                .replace('_', " ");
            let pretty_met = met.replace('_', " ");
            format!(
                "{} · {} ({})",
                cat.to_ascii_uppercase(),
                pretty_inst,
                pretty_met
            )
        }
    }
}

/// Renders the Hardware Architecture & Thermals view for the specified `HostPlatform`.
/// On macOS, renders `"Apple Silicon Architecture & Thermals"`.
/// On Windows and Linux, renders `"Processor, GPU & Thermal Architecture"` with 4 platform-native cards.
pub fn render_hardware_architecture_view_for_platform(
    ui: &mut egui::Ui,
    snap: &SystemSnapshot,
    hw: Option<&SystemHardwareSummary>,
    platform: HostPlatform,
    accent: Color32,
) {
    let sp = &snap.hardware_telemetry.soc_power;
    let th = &snap.hardware_telemetry.thermals;
    let chip_name = hw
        .map(|h| h.chip_model.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| snap.system.gpu_model.as_str());

    let soc_title = platform.hardware_architecture_heading();
    let soc_sub = match platform {
        HostPlatform::MacOs => {
            "Authoritative libIOReport cluster residency, Neural Engine, Media Engine, and AppleSMC die temperatures."
        }
        HostPlatform::Windows => {
            "Processor core topology, dedicated & integrated GPU telemetry, compute & media engines, and hardware thermal sensors."
        }
        HostPlatform::Linux => {
            "Linux processor core topology, DRM/hwmon GPU telemetry, compute & media engines, and sysfs thermal sensors."
        }
    };
    hig_view_header(ui, soc_title, soc_sub, accent);

    let die_c = measured_opt(&th.max_die_celsius);
    let (temp_badge, temp_col) = match die_c {
        Some(t) if t > 85.0 => (format!("Hot · {t:.1} C"), hig_red(ui)),
        Some(t) if t >= 65.0 => (format!("Warm · {t:.1} C"), hig_amber(ui)),
        Some(t) => (format!("Cool · {t:.1} C"), hig_green(ui)),
        None => ("Temp Unavailable".to_string(), hig_gray(ui)),
    };

    let perf_levels = if !snap.system.perf_levels.is_empty() {
        snap.system.perf_levels.as_slice()
    } else {
        hw.map_or(&[][..], |h| h.perf_levels.as_slice())
    };

    egui::ScrollArea::vertical()
        .id_salt("apple_silicon_scroll")
        .max_height((ui.available_height() - 4.0).max(200.0))
        .show(ui, |ui| {
            // Top Summary Strip
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    hig_status_pill(ui, &format!("Processor: {chip_name}"), accent);
                    if !perf_levels.is_empty() {
                        hig_status_pill(
                            ui,
                            &format!("Topology: {}", format_perf_levels(perf_levels)),
                            hig_purple(ui),
                        );
                    }
                    if !platform.is_macos() && !snap.system.gpu_model.is_empty() {
                        hig_status_pill(
                            ui,
                            &format!("GPU: {}", snap.system.gpu_model),
                            hig_green(ui),
                        );
                    }
                    hig_status_pill(
                        ui,
                        &format!(
                            "Package Power: {}",
                            sp.package_watts.format_with_unit(2, "W")
                        ),
                        hig_amber(ui),
                    );
                    if platform.is_macos() {
                        hig_status_pill(
                            ui,
                            &format!(
                                "System Power In: {}",
                                sp.system_power_in_watts.format_with_unit(2, "W")
                            ),
                            hig_blue(ui),
                        );
                    } else {
                        hig_status_pill(
                            ui,
                            &format!("Source: {}", platform.power_telemetry_badge()),
                            hig_blue(ui),
                        );
                    }
                    hig_status_pill(ui, &temp_badge, temp_col);
                });
            });

            ui.add_space(SPACE_MD);

            if platform.is_macos() {
                // Row 1: Efficiency Cluster & Performance Cluster
                hig_columns_2_equal(
                    ui,
                    "as_clusters_row",
                    |left_ui| {
                        hig_card(left_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Efficiency Cluster",
                                "Active residency (time spent non-idle) on E-cores for background and low-power tasks.",
                                accent,
                            );
                            let e_res = measured_opt(&sp.e_cluster_active_residency_percent);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(
                                        sp.e_cluster_active_residency_percent.format_with_unit(1, "%"),
                                    )
                                    .font(FontId::proportional(TEXT_TITLE))
                                    .strong()
                                    .color(hig_green(ui)),
                                );
                                let e_mhz_suffix = measured_opt(&sp.e_cluster_mhz)
                                    .map_or_else(String::new, |m| format!(" · {m:.0} MHz"));
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "Active Residency · {} cores{e_mhz_suffix}",
                                        snap.system.efficiency_core_count
                                    ),
                                    hig_green(ui),
                                );
                            });
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                10.0,
                                (e_res.unwrap_or(0.0) / 100.0) as f32,
                                hig_green(ui),
                            );
                        });
                    },
                    |right_ui| {
                        hig_card(right_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Performance Cluster",
                                "Active residency (time spent non-idle) on P-cores for interactive apps and heavy compute.",
                                accent,
                            );
                            let p_res = measured_opt(&sp.p_cluster_active_residency_percent);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(
                                        sp.p_cluster_active_residency_percent.format_with_unit(1, "%"),
                                    )
                                    .font(FontId::proportional(TEXT_TITLE))
                                    .strong()
                                    .color(hig_blue(ui)),
                                );
                                let p_mhz_suffix = measured_opt(&sp.p_cluster_mhz)
                                    .map_or_else(String::new, |m| format!(" · {m:.0} MHz"));
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "Active Residency · {} cores{p_mhz_suffix}",
                                        snap.system.performance_core_count
                                    ),
                                    hig_blue(ui),
                                );
                            });
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                10.0,
                                (p_res.unwrap_or(0.0) / 100.0) as f32,
                                hig_blue(ui),
                            );
                            if perf_levels.len() > 2 {
                                ui.add_space(SPACE_XS);
                                ui.label(
                                    RichText::new(format!(
                                        "3-tier topology active ({}): higher-tier cores report under P-cluster residency.",
                                        format_perf_levels(perf_levels)
                                    ))
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(ui.visuals().weak_text_color()),
                                );
                            }
                        });
                    },
                );

                ui.add_space(SPACE_MD);

                // Row 2: Apple GPU & Neural Engine (ANE)
                hig_columns_2_equal(
                    ui,
                    "as_gpu_ane_row",
                    |left_ui| {
                        hig_card(left_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Apple GPU",
                                "Unified-memory Metal graphics and compute cores.",
                                accent,
                            );
                            let gpu_pct = measured_opt(&snap.system.gpu_utilization_percent);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(
                                        snap.system.gpu_utilization_percent.format_with_unit(1, "%"),
                                    )
                                    .font(FontId::proportional(TEXT_TITLE))
                                    .strong()
                                    .color(accent),
                                );
                                let gpu_badge = match measured_opt(&sp.gpu_clock_mhz) {
                                    Some(mhz) => format!(
                                        "{mhz:.0} MHz · {}",
                                        sp.gpu_watts.format_with_unit(2, "W")
                                    ),
                                    None => {
                                        format!("Power: {}", sp.gpu_watts.format_with_unit(2, "W"))
                                    }
                                };
                                hig_status_pill(ui, &gpu_badge, accent);
                            });
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                10.0,
                                (gpu_pct.unwrap_or(0.0) / 100.0) as f32,
                                accent,
                            );
                            ui.add_space(SPACE_XS);
                            ui.label(
                                RichText::new(format!(
                                    "Memory In-Use: {} · Allocated: {}",
                                    format_metric_bytes(&snap.system.gpu_in_use_memory_bytes),
                                    format_metric_bytes(&snap.system.gpu_alloc_memory_bytes),
                                ))
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                    },
                    |right_ui| {
                        hig_card(right_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Neural Engine (ANE)",
                                "Dedicated machine-learning matrix accelerators for CoreML and on-device AI.",
                                accent,
                            );
                            let ane_res = measured_opt(&sp.ane_active_residency_percent);
                            let ane_watts = measured_opt(&sp.ane_watts);
                            let ane_headline = if ane_res.is_some() {
                                sp.ane_active_residency_percent.format_with_unit(1, "%")
                            } else if let Some(w) = ane_watts {
                                if w <= 0.005 {
                                    "Idle (0.00 W)".to_string()
                                } else {
                                    format!("Active ({w:.2} W)")
                                }
                            } else {
                                sp.ane_active_residency_percent.format_with_unit(1, "%")
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(ane_headline)
                                        .font(FontId::proportional(TEXT_TITLE))
                                        .strong()
                                        .color(hig_purple(ui)),
                                );
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "ANE Power: {} · SoC Floor: {}",
                                        sp.ane_watts.format_with_unit(2, "W"),
                                        sp.soc_floor_residency_percent.format_with_unit(1, "%")
                                    ),
                                    hig_purple(ui),
                                );
                            });
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                10.0,
                                (ane_res.unwrap_or(0.0) / 100.0) as f32,
                                hig_purple(ui),
                            );
                            ui.add_space(SPACE_XS);
                            ui.label(
                                RichText::new(format!(
                                    "PMP / Auxiliary SoC Power: {}",
                                    sp.pmp_power_watts.format_with_unit(2, "W")
                                ))
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                    },
                );

                ui.add_space(SPACE_MD);

                // Row 3: Media Engine Blocks & Thermal Sensors
                hig_columns_2_equal(
                    ui,
                    "as_media_thermals_row",
                    |left_ui| {
                        hig_card(left_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Media Engine Blocks",
                                "Dedicated hardware video encoders, decoders, and ProRes pipelines.",
                                accent,
                            );
                            if sp.media_blocks.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No active media engine residency counters reported.",
                                    )
                                    .color(ui.visuals().weak_text_color()),
                                );
                            } else {
                                for block in &sp.media_blocks {
                                    let v = measured_opt(&block.active_residency_percent)
                                        .unwrap_or(0.0);
                                    draw_responsive_bar_row(
                                        ui,
                                        block.label.as_str(),
                                        true,
                                        false,
                                        (v / 100.0) as f32,
                                        8.0,
                                        hig_blue(ui),
                                        &block.active_residency_percent.format_with_unit(1, "%"),
                                        None,
                                    );
                                }
                            }
                        });
                    },
                    |right_ui| {
                        hig_card(right_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Thermal Sensors (AppleSMC)",
                                "Selector 2 die temperature sensors and macOS thermal warning state.",
                                accent,
                            );
                            ui.horizontal_wrapped(|ui| {
                                hig_status_pill(ui, &temp_badge, temp_col);
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "Warning Level: {}",
                                        th.warning_level.format_with_unit(0, "")
                                    ),
                                    if measured_zero(&th.warning_level) > 0.0 {
                                        hig_amber(ui)
                                    } else {
                                        hig_green(ui)
                                    },
                                );
                            });
                            ui.add_space(SPACE_SM);
                            if th.sensors.is_empty() {
                                ui.label(
                                    RichText::new("No individual SMC die sensors available.")
                                        .color(ui.visuals().weak_text_color()),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("smc_thermals_scroll")
                                    .max_height(210.0)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for s in &th.sensors {
                                            let tc = measured_opt(&s.celsius);
                                            let col = match tc {
                                                Some(t) if t > 85.0 => hig_red(ui),
                                                Some(t) if t >= 65.0 => hig_amber(ui),
                                                Some(_) => hig_green(ui),
                                                None => hig_gray(ui),
                                            };
                                            draw_responsive_bar_row(
                                                ui,
                                                s.name.as_str(),
                                                false,
                                                false,
                                                (tc.unwrap_or(0.0) / 110.0) as f32,
                                                7.0,
                                                col,
                                                &s.celsius.format_with_unit(1, "C"),
                                                Some(col),
                                            );
                                        }
                                    });
                            }
                        });
                    },
                );
            } else {
                // Windows & Linux 4-Card Processor, GPU & Thermal Architecture Layout
                let phys_cores = hw.map_or(snap.system.performance_core_count, |h| {
                    h.physical_cores.max(1)
                });
                let logical_threads =
                    hw.map_or(snap.system.cores.len() as u32, |h| h.logical_cores.max(1));

                // Row 1: (1) CPU Core & Thread Topology Card + (2) Dedicated & Integrated GPU Telemetry Card
                hig_columns_2_equal(
                    ui,
                    "win_linux_cpu_gpu_row",
                    |left_ui| {
                        hig_card(left_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "CPU Core & Thread Topology",
                                "Processor model, physical cores, logical threads, clock frequency, and per-core load.",
                                accent,
                            );
                            let cpu_pct = measured_opt(&snap.system.cpu_percent);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(snap.system.cpu_percent.format_with_unit(1, "%"))
                                        .font(FontId::proportional(TEXT_TITLE))
                                        .strong()
                                        .color(hig_blue(ui)),
                                );
                                let mhz_suffix = measured_opt(&sp.p_cluster_mhz)
                                    .map_or_else(String::new, |m| format!(" · {m:.0} MHz"));
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "{phys_cores} Cores / {logical_threads} Threads{mhz_suffix}"
                                    ),
                                    hig_blue(ui),
                                );
                            });
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                10.0,
                                (cpu_pct.unwrap_or(0.0) / 100.0) as f32,
                                hig_blue(ui),
                            );
                            ui.add_space(SPACE_SM);
                            ui.label(
                                RichText::new(format!("Model: {chip_name}"))
                                    .font(FontId::proportional(TEXT_BODY))
                                    .strong(),
                            );
                            if !snap.system.cores.is_empty() {
                                ui.add_space(SPACE_XS);
                                egui::ScrollArea::vertical()
                                    .id_salt("win_linux_core_topology_scroll")
                                    .max_height(145.0)
                                    .show(ui, |ui| {
                                        for c in &snap.system.cores {
                                            let cv = measured_opt(&c.total_percent).unwrap_or(0.0);
                                            draw_responsive_bar_row(
                                                ui,
                                                &format!("Thread #{}", c.core_index),
                                                false,
                                                true,
                                                (cv / 100.0) as f32,
                                                7.0,
                                                hig_blue(ui),
                                                &c.total_percent.format_with_unit(1, "%"),
                                                None,
                                            );
                                        }
                                    });
                            }
                        });
                    },
                    |right_ui| {
                        hig_card(right_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            let gpu_title = if !snap.system.gpu_model.is_empty() {
                                format!(
                                    "Dedicated & Integrated GPU Telemetry ({})",
                                    snap.system.gpu_model
                                )
                            } else {
                                "Dedicated & Integrated GPU Telemetry".to_string()
                            };
                            hig_card_header(
                                ui,
                                &gpu_title,
                                "GPU core load, dedicated VRAM used/total, board power draw, clocks, and fan speed.",
                                accent,
                            );
                            let gpu_pct = measured_opt(&snap.system.gpu_utilization_percent);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(
                                        snap.system
                                            .gpu_utilization_percent
                                            .format_with_unit(1, "%"),
                                    )
                                    .font(FontId::proportional(TEXT_TITLE))
                                    .strong()
                                    .color(accent),
                                );
                                let gpu_badge = match measured_opt(&sp.gpu_clock_mhz) {
                                    Some(mhz) => format!(
                                        "{mhz:.0} MHz · {}",
                                        sp.gpu_watts.format_with_unit(1, "W")
                                    ),
                                    None => format!(
                                        "Board Power: {}",
                                        sp.gpu_watts.format_with_unit(1, "W")
                                    ),
                                };
                                hig_status_pill(ui, &gpu_badge, accent);
                                if let Some(fan_block) =
                                    sp.media_blocks.iter().find(|b| b.id == "gpu_fan")
                                    && let Some(fan_pct) =
                                        measured_opt(&fan_block.active_residency_percent)
                                {
                                    hig_status_pill(
                                        ui,
                                        &format!("Fan: {fan_pct:.0}%"),
                                        hig_green(ui),
                                    );
                                }
                            });
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                10.0,
                                (gpu_pct.unwrap_or(0.0) / 100.0) as f32,
                                accent,
                            );
                            ui.add_space(SPACE_SM);
                            let vram_used = measured_zero(&snap.system.gpu_in_use_memory_bytes);
                            let vram_tot = measured_zero(&snap.system.gpu_alloc_memory_bytes);
                            let vram_frac = if vram_tot > 0.0 {
                                (vram_used / vram_tot).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            };
                            ui.label(
                                RichText::new(format!(
                                    "VRAM Used: {} / {}",
                                    format_metric_bytes(&snap.system.gpu_in_use_memory_bytes),
                                    format_metric_bytes(&snap.system.gpu_alloc_memory_bytes),
                                ))
                                .font(FontId::proportional(TEXT_BODY))
                                .strong(),
                            );
                            ui.add_space(SPACE_XS);
                            draw_hig_progress_bar(
                                ui,
                                ui.available_width(),
                                8.0,
                                vram_frac,
                                hig_purple(ui),
                            );
                            if !sp.cluster_clocks.is_empty() {
                                ui.add_space(SPACE_XS);
                                let clocks_str = sp
                                    .cluster_clocks
                                    .iter()
                                    .map(|c| {
                                        format!(
                                            "{}: {}",
                                            c.cluster_name,
                                            c.effective_mhz.format_with_unit(0, "MHz")
                                        )
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                ui.label(
                                    RichText::new(clocks_str)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(ui.visuals().weak_text_color()),
                                );
                            }
                        });
                    },
                );

                ui.add_space(SPACE_MD);

                // Row 2: (3) Compute & Media Engines Card + (4) Hardware Thermal Sensors Card
                hig_columns_2_equal(
                    ui,
                    "win_linux_media_thermals_row",
                    |left_ui| {
                        hig_card(left_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Compute & Media Engines",
                                "3D graphics, compute shaders, DMA copy, and hardware video decode/encode engine load.",
                                accent,
                            );
                            if sp.media_blocks.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No individual 3D / Compute / Video engine counters reported.",
                                    )
                                    .color(ui.visuals().weak_text_color()),
                                );
                            } else {
                                for block in &sp.media_blocks {
                                    let v = measured_opt(&block.active_residency_percent)
                                        .unwrap_or(0.0);
                                    draw_responsive_bar_row(
                                        ui,
                                        block.label.as_str(),
                                        true,
                                        false,
                                        (v / 100.0) as f32,
                                        8.0,
                                        hig_blue(ui),
                                        &block.active_residency_percent.format_with_unit(1, "%"),
                                        None,
                                    );
                                }
                            }
                        });
                    },
                    |right_ui| {
                        hig_card(right_ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                &format!(
                                    "Hardware Thermal Sensors ({})",
                                    platform.thermal_source_badge()
                                ),
                                "GPU core temperature, CPU package / ACPI thermal zones, and thermal throttling state.",
                                accent,
                            );
                            ui.horizontal_wrapped(|ui| {
                                hig_status_pill(ui, &temp_badge, temp_col);
                                hig_status_pill(
                                    ui,
                                    &format!("Source: {}", platform.thermal_source_badge()),
                                    hig_blue(ui),
                                );
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "Warning Level: {}",
                                        th.warning_level.format_with_unit(0, "")
                                    ),
                                    if measured_zero(&th.warning_level) > 0.0 {
                                        hig_amber(ui)
                                    } else {
                                        hig_green(ui)
                                    },
                                );
                            });
                            ui.add_space(SPACE_SM);
                            if th.sensors.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No hardware thermal sensors reported by active drivers.",
                                    )
                                    .color(ui.visuals().weak_text_color()),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("hw_thermals_scroll")
                                    .max_height(210.0)
                                    .show(ui, |ui| {
                                        for s in &th.sensors {
                                            let tc = measured_opt(&s.celsius);
                                            let col = match tc {
                                                Some(t) if t > 85.0 => hig_red(ui),
                                                Some(t) if t >= 65.0 => hig_amber(ui),
                                                Some(_) => hig_green(ui),
                                                None => hig_gray(ui),
                                            };
                                            draw_responsive_bar_row(
                                                ui,
                                                s.name.as_str(),
                                                false,
                                                false,
                                                (tc.unwrap_or(0.0) / 110.0) as f32,
                                                7.0,
                                                col,
                                                &s.celsius.format_with_unit(1, "C"),
                                                Some(col),
                                            );
                                        }
                                    });
                            }
                        });
                    },
                );
            }
        });
}

/// Requests from the Settings chrome card that need `&mut self` on the app.
enum ChromeAction {
    SetRate(u64),
    ToggleGaming,
    TogglePopout,
    ResetPopoutPosition,
    ResetConfirmations,
}

/// Formats the quiet single-line bottom health strip.
fn format_status_bar_text(
    snapshot: &SystemSnapshot,
    primary_ip: Option<&str>,
    alert_count: usize,
    action_status: &str,
) -> String {
    let provider_str = if snapshot.provider_health.is_empty() {
        "Native providers initializing".to_string()
    } else {
        let total = snapshot.provider_health.len();
        let unhealthy = snapshot
            .provider_health
            .iter()
            .filter(|p| p.state != ProviderHealthState::Healthy)
            .count();
        if unhealthy == 0 {
            "Native providers healthy".to_string()
        } else if unhealthy == total {
            "Native providers unavailable".to_string()
        } else {
            format!("Native providers degraded ({unhealthy}/{total})")
        }
    };
    let proc_count = snapshot.processes.len();
    let proc_str = if proc_count == 1 {
        "1 process".to_string()
    } else {
        format!("{proc_count} processes")
    };
    let ip_str = match primary_ip.map(str::trim) {
        Some(ip) if !ip.is_empty() => format!("IP {ip}"),
        _ => "IP unavailable".to_string(),
    };
    let mut line = format!("{provider_str} · {proc_str} · {ip_str}");
    if alert_count > 0 {
        line.push_str(&format!(" · Alerts: {alert_count}"));
    }
    let trimmed_action = action_status.trim();
    if !trimmed_action.is_empty() {
        line.push_str(" · ");
        line.push_str(trimmed_action);
    }
    line
}

/// Display, VFD, refresh rate and Gaming Mode card of the Popout & Display category.
/// Returns (prefs dirty, deferred actions).
fn draw_display_cadence_card(
    ui: &mut egui::Ui,
    theme: &mut crate::theme::ThemeEngine,
    last_tint_mode: &mut DisplayMode,
    rate_ms: u64,
    gaming_active: bool,
    accent: Color32,
) -> (bool, Vec<ChromeAction>) {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, draw_hairline, settings_group_card,
        settings_group_header, settings_item_row,
    };

    let mut dirty = false;
    let mut actions = Vec::new();
    let ctx = ui.ctx().clone();
    let mut reset = false;

    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Popout,
            "Display & Telemetry Cadence",
            "Configure display tint, VFD phosphor color, telemetry refresh cadence, and Gaming Mode.",
            accent,
            |ui| reset = crate::settings_views::card_reset_button(ui, accent),
        );
        let is_tint = !matches!(theme.display_mode, DisplayMode::Color | DisplayMode::Mono);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.display_mode");
        settings_item_row(
            ui,
            Some(SettingsIcon::Appearance),
            "Display Mode",
            Some("Use full-color palette, monochrome, or phosphor tint."),
            hl,
            scr,
            accent,
            |ui| {
                if ui
                    .selectable_label(theme.display_mode == DisplayMode::Color, "Color")
                    .on_hover_text("Use full-color Crystal Glass theme palette")
                    .clicked()
                {
                    theme.display_mode = DisplayMode::Color;
                    dirty = true;
                }
                if ui
                    .selectable_label(theme.display_mode == DisplayMode::Mono, "Mono")
                    .on_hover_text("Desaturate display to neutral monochrome")
                    .clicked()
                {
                    theme.display_mode = DisplayMode::Mono;
                    dirty = true;
                }
                if ui
                    .selectable_label(is_tint, "Tint")
                    .on_hover_text("Apply phosphor monochrome color tint")
                    .clicked()
                {
                    theme.display_mode = *last_tint_mode;
                    dirty = true;
                }
                if is_tint {
                    egui::ComboBox::from_id_salt("settings_tint_picker")
                        .selected_text(theme.display_mode.title())
                        .show_ui(ui, |ui| {
                            for tint in [
                                DisplayMode::Green,
                                DisplayMode::Amber,
                                DisplayMode::Blue,
                                DisplayMode::Red,
                                DisplayMode::Purple,
                            ] {
                                if ui
                                    .selectable_value(&mut theme.display_mode, tint, tint.title())
                                    .changed()
                                {
                                    *last_tint_mode = tint;
                                    dirty = true;
                                }
                            }
                        })
                        .response
                        .on_hover_text("Choose phosphor tint hue");
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.vfd_color");
        settings_item_row(
            ui,
            Some(SettingsIcon::Bloom),
            "VFD Color",
            Some("Set VFD instrument phosphor color."),
            hl,
            scr,
            accent,
            |ui| {
                for (vc, label) in [
                    (VfdTextColor::Automatic, "Auto"),
                    (VfdTextColor::Amber, "Amber"),
                    (VfdTextColor::Green, "Green"),
                    (VfdTextColor::Blue, "Cyan"),
                ] {
                    if ui
                        .selectable_label(theme.vfd_text_color == vc, label)
                        .on_hover_text("Set VFD instrument phosphor color")
                        .clicked()
                    {
                        theme.vfd_text_color = vc;
                        dirty = true;
                    }
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.refresh_rate");
        settings_item_row(
            ui,
            Some(SettingsIcon::Speed),
            "Refresh Rate",
            Some("Telemetry sampling cadence."),
            hl,
            scr,
            accent,
            |ui| {
                for (ms, label, tip) in [
                    (250u64, "4Hz", "Fast telemetry sampling (250 ms)"),
                    (500, "2Hz", "Normal telemetry sampling (500 ms)"),
                    (1000, "1Hz", "Low-overhead telemetry sampling (1000 ms)"),
                    (2000, "0.5Hz", "Eco telemetry sampling (2000 ms)"),
                ] {
                    if ui
                        .selectable_label(rate_ms == ms, label)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        actions.push(ChromeAction::SetRate(ms));
                    }
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.gaming_mode");
        settings_item_row(
            ui,
            Some(SettingsIcon::Speed),
            "Gaming Mode",
            Some("Pause background shaders and throttle background hogs for maximum frame rate."),
            hl,
            scr,
            accent,
            |ui| {
                let label = if gaming_active { "Turn off" } else { "Turn on" };
                if ui
                    .button(label)
                    .on_hover_text(
                        "Gaming Mode: pause background shaders and throttle background hogs for maximum frame rate",
                    )
                    .clicked()
                {
                    actions.push(ChromeAction::ToggleGaming);
                }
            },
        );
    });

    if reset {
        dirty |= crate::settings_views::reset_theme_card("pop.display", theme);
        let default_rate = crate::prefs::UserPreferences::default().update_interval_ms;
        if rate_ms != default_rate {
            actions.push(ChromeAction::SetRate(default_rate));
        }
        ui.ctx().request_repaint();
    }

    (dirty, actions)
}

/// Popout mini-monitor card of the Popout & Display category.
/// Returns (prefs dirty, deferred actions).
fn draw_popout_card(
    ui: &mut egui::Ui,
    theme: &mut crate::theme::ThemeEngine,
    popout_active: bool,
    accent: Color32,
) -> (bool, Vec<ChromeAction>) {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, draw_hairline, liquid_slider, liquid_toggle,
        settings_group_card, settings_group_header, settings_item_row,
    };

    let mut dirty = false;
    let mut actions = Vec::new();
    let is_glass = theme.effective_nexusglass_enabled();
    let ctx = ui.ctx().clone();
    let mut reset = false;

    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Popout,
            "Popout Mini-Monitor",
            "Configure the floating .nexusskin desktop mini-monitor window, skin, opacity, and placement.",
            accent,
            |ui| reset = crate::settings_views::card_reset_button(ui, accent),
        );
        let (hl, scr) = consume_row_highlight(&ctx, "pop.window");
        settings_item_row(
            ui,
            Some(SettingsIcon::Popout),
            "Popout Window",
            Some("Open or close the independent floating .nexusskin mini-monitor."),
            hl,
            scr,
            accent,
            |ui| {
                let toggle_lbl = if popout_active {
                    "Dock Popout (On Desktop)"
                } else {
                    "Launch Popout Window"
                };
                if ui
                    .button(toggle_lbl)
                    .on_hover_text(
                        "Open or close the independent floating .nexusskin desktop mini-monitor window",
                    )
                    .clicked()
                {
                    actions.push(ChromeAction::TogglePopout);
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.skin");
        settings_item_row(
            ui,
            Some(SettingsIcon::Appearance),
            "Popout Skin",
            Some("Choose .nexusskin faceplate style."),
            hl,
            scr,
            accent,
            |ui| {
                let cur_skin_label = popout_skin_short_label(theme.active_skin_id.as_str());
                egui::ComboBox::from_id_salt("settings_popout_skin_combo")
                    .selected_text(cur_skin_label)
                    .show_ui(ui, |ui| {
                        for (skin_id, skin_label) in [
                            ("com.nexus.console", "Console (Default)"),
                            ("com.nexus.traces", "Traces (Graphs)"),
                            ("winamp", "Winamp (Positional)"),
                            ("mediaPlayer", "Media Player"),
                            ("com.nexus.wintaskman", "Win2000 Task Manager"),
                        ] {
                            if ui
                                .selectable_label(
                                    theme.active_skin_id.as_str() == skin_id,
                                    skin_label,
                                )
                                .clicked()
                            {
                                theme.active_skin_id = CompactString::from(skin_id);
                                dirty = true;
                            }
                        }
                    });
            },
        );
        if popout_active {
            draw_hairline(ui);
            settings_item_row(
                ui,
                Some(SettingsIcon::Popout),
                "Window Level",
                Some("Stacking level of the floating mini-monitor window."),
                0.0,
                false,
                accent,
                |ui| {
                    for (pm, lbl) in [
                        (PopoutMode::TopMost, "TopMost"),
                        (PopoutMode::Normal, "Normal"),
                        (PopoutMode::Desktop, "Desktop"),
                    ] {
                        if ui.selectable_label(theme.popout_mode == pm, lbl).clicked() {
                            theme.popout_mode = pm;
                            dirty = true;
                        }
                    }
                },
            );
        }
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.opacity");
        settings_item_row(
            ui,
            Some(SettingsIcon::Sliders),
            "Popout Opacity",
            Some("Transparency of the floating mini-monitor."),
            hl,
            scr,
            accent,
            |ui| {
                if liquid_slider(ui, &mut theme.popout_opacity, 0.20..=1.0, "", is_glass).changed()
                {
                    dirty = true;
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.hover_opaque");
        settings_item_row(
            ui,
            Some(SettingsIcon::Popout),
            "Full Opacity on Hover",
            Some("Restore 100% opacity when the pointer hovers the mini-monitor."),
            hl,
            scr,
            accent,
            |ui| {
                if liquid_toggle(
                    ui,
                    &mut theme.popout_opaque_on_hover,
                    "Full Opacity on Hover",
                    is_glass,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.reset_pos");
        settings_item_row(
            ui,
            Some(SettingsIcon::Popout),
            "Default Placement",
            Some("Move the floating mini-monitor back to its default screen position."),
            hl,
            scr,
            accent,
            |ui| {
                if ui
                    .button("Reset Popout Position")
                    .on_hover_text(
                        "Move the floating desktop mini-monitor back to its default screen position",
                    )
                    .clicked()
                {
                    actions.push(ChromeAction::ResetPopoutPosition);
                }
            },
        );
    });

    if reset {
        dirty |= crate::settings_views::reset_theme_card("pop.popout", theme);
        ui.ctx().request_repaint();
    }

    (dirty, actions)
}

fn draw_watchdog_rules_card(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    rules_engine: &mut RulesEngine,
    mem_reclaim: &MemoryReclaimService,
    new_rule_pattern: &mut String,
    new_rule_cpu_threshold: &mut f64,
    accent: Color32,
) -> bool {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, draw_hairline, liquid_slider, settings_group_card,
        settings_group_header, settings_item_row,
    };

    let mut rules_changed = false;
    let ctx = ui.ctx().clone();
    let (hl, scr) = consume_row_highlight(&ctx, "auto.watchdog");
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Shield,
            "Watchdog Rules",
            "Create persistent process patterns that automatically adjust priority or trigger alerts.",
            accent,
            |_| {},
        );
        settings_item_row(
            ui,
            Some(SettingsIcon::Search),
            "Process Pattern",
            Some("Glob pattern matching process names."),
            hl,
            scr,
            accent,
            |ui| {
                let w = (ui.available_width() - 8.0).clamp(120.0, 220.0);
                ui.add(
                    egui::TextEdit::singleline(new_rule_pattern)
                        .hint_text("e.g. mdworker, node, python")
                        .desired_width(w),
                );
            },
        );
        draw_hairline(ui);
        settings_item_row(
            ui,
            Some(SettingsIcon::Sliders),
            "CPU % Threshold",
            Some("Trigger rule when matching process exceeds this CPU share."),
            0.0,
            false,
            accent,
            |ui| {
                liquid_slider(ui, new_rule_cpu_threshold, 0.5..=95.0, "%", true);
            },
        );
        draw_hairline(ui);
        settings_item_row(
            ui,
            Some(SettingsIcon::Shield),
            "Save Watchdog Rule",
            Some("Persist pattern into automation rules."),
            0.0,
            false,
            accent,
            |ui| {
                let can_add = !new_rule_pattern.trim().is_empty();
                if ui
                    .add_enabled(can_add, egui::Button::new("Add Rule & Persist"))
                    .clicked()
                {
                    let id = format!("rule.{}", rules_engine.rules.len() + 1);
                    rules_engine.add_rule(ProcessRule {
                        id: CompactString::from(id),
                        process_pattern: CompactString::from(new_rule_pattern.trim()),
                        cpu_percent_threshold: Some(*new_rule_cpu_threshold),
                        target_priority: Some(10),
                        ..Default::default()
                    });
                    rules_changed = true;
                }
            },
        );
        ui.add_space(SPACE_XS);
        let events = rules_engine.evaluate_snapshot(snapshot, now_unix_ms());
        let reclaim_candidates = mem_reclaim.candidates(snapshot, 5);
        ui.horizontal_wrapped(|ui| {
            hig_status_pill(
                ui,
                &format!("Persisted Rules: {}", rules_engine.rules.len()),
                hig_blue(ui),
            );
            hig_status_pill(
                ui,
                &format!("Active Triggers: {}", events.len()),
                if events.is_empty() {
                    hig_green(ui)
                } else {
                    hig_amber(ui)
                },
            );
            hig_status_pill(
                ui,
                &format!("Memory Reclaim Candidates: {}", reclaim_candidates.len()),
                hig_purple(ui),
            );
        });
        if !events.is_empty() {
            ui.add_space(SPACE_XS);
            for ev in events.iter().take(8) {
                let target = ev
                    .target_priority
                    .map_or_else(|| "alert".to_string(), |n| format!("nice {n:+}"));
                ui.label(format!(
                    "• [{}] {} (PID {}) -> {}",
                    ev.rule_id, ev.process_name, ev.process_key.pid, target,
                ));
            }
        }
    });
    rules_changed
}

fn draw_confirmations_card(ui: &mut egui::Ui, skips_set: bool, accent: Color32) -> bool {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, settings_group_card, settings_group_header,
        settings_item_row,
    };

    let mut reset_clicked = false;
    let ctx = ui.ctx().clone();
    let (hl, scr) = consume_row_highlight(&ctx, "auto.confirmations");
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Shield,
            "Safety & Confirmations",
            "Restore confirmation prompts for Quit, Force Quit, Suspend, Resume, and Set Priority.",
            accent,
            |_| {},
        );
        settings_item_row(
            ui,
            Some(SettingsIcon::Shield),
            "Process Action Confirmations",
            Some("Ask before terminating, suspending, or reprioritizing processes."),
            hl,
            scr,
            accent,
            |ui| {
                if ui
                    .add_enabled(skips_set, egui::Button::new("Reset Confirmations"))
                    .on_hover_text(
                        "Ask for confirmation again before Quit, Force Quit, Suspend, Resume and Set Priority",
                    )
                    .clicked()
                {
                    reset_clicked = true;
                }
            },
        );
    });
    reset_clicked
}

fn popout_skin_short_label(skin_id: &str) -> &'static str {
    match nexus_core::canonical_popout_skin_id(skin_id) {
        "com.nexus.console" => "Console",
        "com.nexus.traces" => "Traces",
        "winamp" => "Winamp",
        "mediaPlayer" => "Media Player",
        "com.nexus.wintaskman" => "Win2000",
        _ => "Console",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SummaryTileTarget {
    CpuMeter,
    PowerMeter,
    TempMeter,
    GpuMeter,
    CpuOverview,
    MemoryUtilization,
    Network,
    Disks,
    AneNpu,
    SystemPressureHealth,
}

fn summary_tile_route(target: SummaryTileTarget) -> (Destination, PerfSubTab) {
    let subtab = match target {
        SummaryTileTarget::CpuMeter | SummaryTileTarget::CpuOverview => PerfSubTab::Cpu,
        SummaryTileTarget::PowerMeter => PerfSubTab::Energy,
        SummaryTileTarget::TempMeter => PerfSubTab::Thermals,
        SummaryTileTarget::GpuMeter => PerfSubTab::Gpu,
        SummaryTileTarget::MemoryUtilization | SummaryTileTarget::SystemPressureHealth => {
            PerfSubTab::Memory
        }
        SummaryTileTarget::Network => PerfSubTab::Network,
        SummaryTileTarget::Disks => PerfSubTab::Disks,
        SummaryTileTarget::AneNpu => PerfSubTab::Npu,
    };
    (Destination::Performance, subtab)
}

fn top_cpu_indices(processes: &[ProcessSnapshot], limit: usize) -> Vec<usize> {
    if limit == 0 || processes.is_empty() {
        return Vec::new();
    }
    let mut indices: Vec<usize> = (0..processes.len()).collect();
    let cmp = |&ia: &usize, &ib: &usize| {
        let a = &processes[ia];
        let b = &processes[ib];
        let ca = measured_opt(&a.cpu_percent).unwrap_or(0.0);
        let cb = measured_opt(&b.cpu_percent).unwrap_or(0.0);
        cb.partial_cmp(&ca)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let ma = metric_mib(&a.phys_footprint_bytes);
                let mb = metric_mib(&b.phys_footprint_bytes);
                mb.partial_cmp(&ma).unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.key.pid.cmp(&b.key.pid))
    };
    if indices.len() > limit {
        indices.select_nth_unstable_by(limit, cmp);
        indices.truncate(limit);
    }
    indices.sort_by(cmp);
    indices
}

#[cfg(test)]
fn rank_top_cpu_processes(processes: &[ProcessSnapshot], limit: usize) -> Vec<&ProcessSnapshot> {
    top_cpu_indices(processes, limit)
        .into_iter()
        .map(|idx| &processes[idx])
        .collect()
}

fn process_visible_limit(
    rows: &[ProcessTableRowView],
    selected_pid: Option<i32>,
    base_limit: usize,
) -> usize {
    let Some(pid) = selected_pid else {
        return base_limit;
    };
    rows.iter()
        .position(|r| r.snapshot.key.pid == pid)
        .map_or(base_limit, |idx| (idx + 10).max(base_limit))
}

/// The process a context-menu action targets: the key captured when the menu opened,
/// only if that process is still in the live set. `None` means it exited.
fn resolve_menu_target(
    captured: Option<ProcessKey>,
    mut live: impl Iterator<Item = ProcessKey>,
) -> Option<ProcessKey> {
    let k = captured?;
    live.any(|l| l == k).then_some(k)
}

#[cfg(test)]
mod toolbar_sidebar_tests {
    use super::*;
    use crate::style::{StyleCategory, UiStyle, WorkspaceLayout};

    #[test]
    fn toolbar_height_per_layout() {
        assert_eq!(toolbar_height(WorkspaceLayout::InstrumentConsole), 38.0);
        assert_eq!(toolbar_height(WorkspaceLayout::BentoStudio), 42.0);
    }

    #[test]
    fn console_sidebar_auto_collapses() {
        let w = |settings, vw, collapsed| {
            sidebar_target_width(
                WorkspaceLayout::InstrumentConsole,
                settings,
                vw,
                collapsed,
                false,
                false,
            )
        };
        assert_eq!(w(false, 1400.0, false), SIDEBAR_CONSOLE_W);
        assert_eq!(w(true, 1400.0, false), 56.0);
        assert_eq!(w(false, 959.0, false), 56.0);
        assert_eq!(w(false, 960.0, false), SIDEBAR_CONSOLE_W);
        assert_eq!(w(false, 1400.0, true), 56.0);
        // Hover and pin do not expand the Console rail.
        assert_eq!(
            sidebar_target_width(
                WorkspaceLayout::InstrumentConsole,
                true,
                1400.0,
                false,
                true,
                true
            ),
            56.0
        );
    }

    #[test]
    fn bento_sidebar_is_rail_until_hover_or_pin() {
        let w = |hovered, pinned| {
            sidebar_target_width(
                WorkspaceLayout::BentoStudio,
                false,
                1400.0,
                false,
                hovered,
                pinned,
            )
        };
        assert_eq!(w(false, false), 56.0);
        assert_eq!(w(true, false), 220.0);
        assert_eq!(w(false, true), 220.0);
        // Narrow viewports do not change Bento behavior.
        assert_eq!(
            sidebar_target_width(
                WorkspaceLayout::BentoStudio,
                false,
                600.0,
                false,
                true,
                false
            ),
            220.0
        );
        // The Settings view forces the 56 px rail even when hovered or pinned.
        assert_eq!(
            sidebar_target_width(
                WorkspaceLayout::BentoStudio,
                true,
                1400.0,
                false,
                true,
                true
            ),
            56.0
        );
    }

    #[test]
    fn quick_style_groups_cover_every_style_once() {
        let mut seen: Vec<UiStyle> = Vec::new();
        for (cat, _) in crate::desktop_views::QUICK_STYLE_GROUPS {
            for s in crate::desktop_views::quick_styles_in(cat) {
                assert_eq!(s.category(), cat);
                assert!(!seen.contains(&s), "{s:?} listed twice");
                seen.push(s);
            }
        }
        assert_eq!(seen.len(), 11);
        for s in UiStyle::ALL {
            assert!(seen.contains(&s), "{s:?} missing");
        }
        let cats: Vec<StyleCategory> = crate::desktop_views::QUICK_STYLE_GROUPS
            .iter()
            .map(|(c, _)| *c)
            .collect();
        assert_eq!(
            cats,
            [
                StyleCategory::Modern,
                StyleCategory::Classic,
                StyleCategory::Aesthetic
            ]
        );
    }

    #[test]
    fn sidebar_section_labels_are_sentence_case() {
        let titles: Vec<&str> = GuiView::SIDEBAR_SECTIONS.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            [
                "Overview",
                "Apps & processes",
                "Storage & network",
                "Hardware & pro tools"
            ]
        );
    }

    #[test]
    fn telemetry_pill_text() {
        assert_eq!(
            toolbar_load_text(Some(33.4), Some(77.0)),
            "CPU 33% · MEM 77%"
        );
        assert_eq!(toolbar_load_text(None, Some(f64::NAN)), "CPU -- · MEM --");
        assert_eq!(toolbar_temp_text(Some(61.6)).as_deref(), Some("62°C"));
        assert_eq!(toolbar_temp_text(None), None);
        assert_eq!(toolbar_temp_text(Some(0.0)), None);
    }

    #[test]
    fn rail_icon_mapping_basics() {
        assert_eq!(
            rail_icons::rail_icon_for("Dashboard"),
            rail_icons::RailIcon::Dashboard
        );
        assert_eq!(rail_icons::rail_icon_for(""), rail_icons::RailIcon::Page);
    }
}

#[cfg(test)]
mod menu_target_tests {
    use super::*;
    use nexus_core::ProviderHealth;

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
            format_status_bar_text(&snap, Some("10.0.0.40"), 0, ""),
            "Native providers healthy · 0 processes · IP 10.0.0.40"
        );
        assert_eq!(
            format_status_bar_text(&snap, Some("10.0.0.40"), 2, "Gaming Mode on"),
            "Native providers healthy · 0 processes · IP 10.0.0.40 · Alerts: 2 · Gaming Mode on"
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
