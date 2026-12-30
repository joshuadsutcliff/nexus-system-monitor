use crate::faces::{
    ColumnDisplayStyle, TableColumnConfig, WorkspaceProfile, default_app_columns,
    default_process_columns,
};
use crate::style::{InstrumentStyleOverride, UiStyle, WorkspaceLayout};
use crate::theme::{CrystalGlassPreset, ThemeEngine, ThemePresetMetadata};
use compact_str::CompactString;
use nexus_automation::ProcessRule;
use nexus_core::{DisplayMode, PopoutMode, VfdTextColor, canonical_popout_skin_id, constants};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn default_quiet_start() -> CompactString {
    CompactString::const_new("22:00")
}

fn default_quiet_end() -> CompactString {
    CompactString::const_new("07:00")
}

fn default_alerts_cpu() -> f64 {
    95.0
}

fn default_alerts_mem() -> f64 {
    90.0
}

fn default_alerts_temp() -> f64 {
    105.0
}

fn default_alerts_disk() -> f64 {
    95.0
}

fn default_true() -> bool {
    true
}

fn default_welcome_seen_true() -> bool {
    true
}

fn default_one_f32() -> f32 {
    1.0
}

fn default_lhm_bridge_url() -> String {
    "http://127.0.0.1:8085/data.json".to_string()
}

fn default_nexusglass_frost() -> u8 {
    nexus_glass::NexusGlassParams::DEFAULT_FROST
}

fn default_nexusglass_tint() -> u8 {
    nexus_glass::NexusGlassParams::DEFAULT_TINT
}

fn default_nexusglass_refraction() -> u8 {
    nexus_glass::NexusGlassParams::DEFAULT_REFRACTION
}

fn default_nexusglass_saturation() -> u8 {
    nexus_glass::NexusGlassParams::DEFAULT_SATURATION
}

fn default_nexusglass_surface_wash() -> u8 {
    nexus_glass::NexusGlassParams::DEFAULT_SURFACE_WASH
}

/// Parses `workspaceProfile` through a `serde_json::Value`. Any error logs and yields `None`
/// instead of failing the whole preferences file.
fn lenient_workspace_profile<'de, D>(d: D) -> Result<Option<WorkspaceProfile>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<serde_json::Value>::deserialize(d)?;
    match raw {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(v) => match serde_json::from_value::<WorkspaceProfile>(v) {
            Ok(wp) => Ok(Some(wp)),
            Err(e) => {
                eprintln!("nexus: ignoring unreadable legacy workspaceProfile: {e}");
                Ok(None)
            }
        },
    }
}

/// The preferences schema this build writes. 4 added `density` (Edit Page spec PR 9); 5
/// migrates legacy all-visible `app_columns` to the slim 2-column default (`App Name`, `Size`);
/// 6 adds NexusGlass optical tuning fields (`frost`, `tint`, `refraction`, `saturation`,
/// `surface_wash`, `freeze_behind`); 7 adds `ui_style`, `workspace_layout` and
/// `instrument_style_override` (legacy RetroVfd `instrument_style` migrates to an explicit override);
/// 8 adopts the locked 13-style `UiStyle` roster with serde alias migration, host-OS first-launch
/// default, and preserves existing `dashboard_uses_custom_tiles` users without data loss.
pub const SCHEMA_REVISION: u32 = 8;

/// Persistent user configuration storing active `DisplayMode`, `VfdTextColor`, `CrystalGlassPreset`,
/// custom preset JSON, workspace profile, `.nexusskin` selection, update cadence, text scale,
/// Quiet Hours, Alert thresholds, and `RulesEngine` rules across application restarts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPreferences {
    pub schema_revision: u32,
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub instrument_style: nexus_core::InstrumentStyle,
    #[serde(default)]
    pub ui_style: UiStyle,
    #[serde(default)]
    pub workspace_layout: WorkspaceLayout,
    #[serde(default)]
    pub instrument_style_override: Option<InstrumentStyleOverride>,
    pub vfd_text_color: VfdTextColor,
    pub glass_preset: CrystalGlassPreset,
    #[serde(
        default,
        alias = "useCrystalGlassBackdrop",
        alias = "hyperglassEnabled"
    )]
    pub nexusglass_enabled: bool,
    #[serde(default = "default_nexusglass_frost", alias = "hyperglassFrost")]
    pub nexusglass_frost: u8,
    #[serde(default = "default_nexusglass_tint", alias = "hyperglassTint")]
    pub nexusglass_tint: u8,
    #[serde(
        default = "default_nexusglass_refraction",
        alias = "hyperglassRefraction"
    )]
    pub nexusglass_refraction: u8,
    #[serde(
        default = "default_nexusglass_saturation",
        alias = "hyperglassSaturation"
    )]
    pub nexusglass_saturation: u8,
    #[serde(
        default = "default_nexusglass_surface_wash",
        alias = "hyperglassSurfaceWash"
    )]
    pub nexusglass_surface_wash: u8,
    #[serde(default, alias = "hyperglassFreezeBehind")]
    pub nexusglass_freeze_behind: bool,
    pub popout_mode: PopoutMode,
    pub popout_opacity: f32,
    pub popout_opaque_on_hover: bool,
    pub active_skin_id: CompactString,
    pub update_interval_ms: u64,
    pub text_size_percent: u16,
    pub visual_bloom: bool,
    pub visual_bloom_level: u32,
    pub rules: Vec<ProcessRule>,
    #[serde(default)]
    pub custom_preset: Option<ThemePresetMetadata>,
    /// Legacy page layout. Read leniently: a bad legacy page costs the page, never the rest of
    /// the preferences (Edit Page spec, Migration step 1). The page store reads it once at the
    /// first start of the page build and it stays as written for one release.
    #[serde(default, deserialize_with = "lenient_workspace_profile")]
    pub workspace_profile: Option<WorkspaceProfile>,
    #[serde(default)]
    pub quiet_hours_enabled: bool,
    #[serde(default = "default_quiet_start")]
    pub quiet_hours_start: CompactString,
    #[serde(default = "default_quiet_end")]
    pub quiet_hours_end: CompactString,
    #[serde(default = "default_alerts_cpu")]
    pub alerts_cpu_threshold: f64,
    #[serde(default = "default_alerts_mem")]
    pub alerts_mem_threshold: f64,
    #[serde(default = "default_alerts_temp")]
    pub alerts_temp_threshold: f64,
    #[serde(default = "default_alerts_disk")]
    pub alerts_disk_threshold: f64,
    #[serde(default)]
    pub alerts_webhook_url: Option<CompactString>,
    #[serde(default)]
    pub sleep_prevention_enabled: bool,
    #[serde(default)]
    pub idle_throttle_enabled: bool,
    #[serde(default = "default_true")]
    pub autobalance_enabled: bool,
    /// Opt-in gate for automatically executing automation actions on live processes.
    /// Defaults to `false` so existing users are never silently reniced on upgrade.
    #[serde(default)]
    pub automation_auto_execute: bool,
    #[serde(default = "default_true")]
    pub smooth_graph_curves: bool,
    #[serde(default = "default_true")]
    pub high_frequency_visuals: bool,
    #[serde(default)]
    pub smooth_graph_scrolling: bool,
    #[serde(default = "default_one_f32")]
    pub display_saturation: f32,
    #[serde(default)]
    pub saved_custom_presets: Vec<ThemePresetMetadata>,
    #[serde(default = "default_process_columns")]
    pub process_columns: Vec<TableColumnConfig>,
    #[serde(default = "default_app_columns")]
    pub app_columns: Vec<TableColumnConfig>,
    #[serde(default)]
    pub process_show_filter: crate::table_header::ShowFilter,
    /// Processes table shows the parent-child tree (step 7c). Off means List.
    #[serde(default)]
    pub process_tree_mode: bool,
    #[serde(default)]
    pub popout_pos_x: Option<i32>,
    #[serde(default)]
    pub popout_pos_y: Option<i32>,
    #[serde(default)]
    pub density: crate::theme::Density,
    /// "Do not ask again" choices for process actions (UX plan step 4c). All off by default.
    #[serde(default)]
    pub confirm_skips: crate::confirm::ConfirmSkips,
    /// Opt-in Windows Layer 2 hardware sensor bridge (HWiNFO64 shared memory). Default OFF.
    #[serde(default)]
    pub hwinfo_bridge_enabled: bool,
    /// Opt-in Windows Layer 2 hardware sensor bridge (LibreHardwareMonitor HTTP). Default OFF.
    #[serde(default)]
    pub lhm_bridge_enabled: bool,
    /// Loopback URL for LibreHardwareMonitor JSON endpoint.
    #[serde(default = "default_lhm_bridge_url")]
    pub lhm_bridge_url: String,
    /// Opt-in local AI access (`nexus --mcp` configuration card). Default OFF.
    #[serde(default)]
    pub ai_mcp_enabled: bool,
    /// Whether the first-launch Welcome Tour has been completed or dismissed.
    /// Existing `prefs.json` files without this key default to `true` so upgrades are never interrupted.
    #[serde(default = "default_welcome_seen_true")]
    pub welcome_seen: bool,
    /// When true, the built-in Dashboard renders the user's customized tile layout
    /// instead of the built-in Studio concept across restarts.
    #[serde(default)]
    pub dashboard_uses_custom_tiles: bool,
}

impl Default for UserPreferences {
    fn default() -> Self {
        let ng = nexus_glass::NexusGlassParams::default();
        Self {
            schema_revision: SCHEMA_REVISION,
            display_mode: DisplayMode::Color,
            instrument_style: nexus_core::InstrumentStyle::Modern,
            ui_style: UiStyle::default_for_host_os(),
            workspace_layout: WorkspaceLayout::default(),
            instrument_style_override: None,
            vfd_text_color: VfdTextColor::Automatic,
            glass_preset: CrystalGlassPreset::CrystalGlass,
            nexusglass_enabled: crate::theme::DEFAULT_NEXUSGLASS_ENABLED,
            nexusglass_frost: ng.frost,
            nexusglass_tint: ng.tint,
            nexusglass_refraction: ng.refraction,
            nexusglass_saturation: ng.saturation,
            nexusglass_surface_wash: ng.surface_wash,
            nexusglass_freeze_behind: ng.freeze_behind,
            popout_mode: PopoutMode::Off,
            popout_opacity: 1.0,
            popout_opaque_on_hover: true,
            active_skin_id: CompactString::const_new("com.nexus.console"),
            update_interval_ms: 500,
            text_size_percent: 100,
            visual_bloom: true,
            visual_bloom_level: 7,
            rules: vec![ProcessRule {
                id: CompactString::const_new("watchdog.renderer_cpu"),
                name: CompactString::const_new("Background Helper Throttle"),
                process_pattern: CompactString::const_new("*Helper*"),
                cpu_percent_threshold: Some(3.0),
                target_priority: Some(10),
                ..Default::default()
            }],
            custom_preset: None,
            workspace_profile: None,
            quiet_hours_enabled: false,
            quiet_hours_start: default_quiet_start(),
            quiet_hours_end: default_quiet_end(),
            alerts_cpu_threshold: default_alerts_cpu(),
            alerts_mem_threshold: default_alerts_mem(),
            alerts_temp_threshold: default_alerts_temp(),
            alerts_disk_threshold: default_alerts_disk(),
            alerts_webhook_url: None,
            sleep_prevention_enabled: false,
            idle_throttle_enabled: false,
            autobalance_enabled: true,
            automation_auto_execute: false,
            smooth_graph_curves: true,
            high_frequency_visuals: true,
            smooth_graph_scrolling: false,
            display_saturation: 1.0,
            saved_custom_presets: Vec::new(),
            process_columns: default_process_columns(),
            app_columns: default_app_columns(),
            process_show_filter: crate::table_header::ShowFilter::default(),
            process_tree_mode: false,
            popout_pos_x: None,
            popout_pos_y: None,
            density: crate::theme::Density::default(),
            confirm_skips: crate::confirm::ConfirmSkips::default(),
            hwinfo_bridge_enabled: false,
            lhm_bridge_enabled: false,
            lhm_bridge_url: default_lhm_bridge_url(),
            ai_mcp_enabled: false,
            welcome_seen: false,
            dashboard_uses_custom_tiles: false,
        }
    }
}

/// Snaps `percent` to the nearest discrete step in `TEXT_SIZE_PERCENTS` (`[100, 110, 125, 150, 175, 200]`).
pub fn clamp_text_size_percent(percent: u16) -> u16 {
    let mut best = 100u16;
    let mut best_diff = u16::MAX;
    for &step in &constants::TEXT_SIZE_PERCENTS {
        let diff = percent.abs_diff(step);
        if diff < best_diff {
            best_diff = diff;
            best = step;
        }
    }
    best
}

/// Returns the default platform application support directory:
/// - macOS: `~/Library/Application Support/NexusSystemMonitor`
/// - Linux: `$XDG_DATA_HOME/NexusSystemMonitor` or `~/.local/share/NexusSystemMonitor`
/// - Windows: `%APPDATA%\NexusSystemMonitor` or `%LOCALAPPDATA%\NexusSystemMonitor`
pub fn app_support_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(appdata).join("NexusSystemMonitor");
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("NexusSystemMonitor");
        }
        std::env::temp_dir().join("NexusSystemMonitor")
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg).join("NexusSystemMonitor");
        }
        if let Ok(home) = std::env::var("HOME")
            && !home.is_empty()
        {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("NexusSystemMonitor");
        }
        std::env::temp_dir().join("NexusSystemMonitor")
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        if let Ok(home) = std::env::var("HOME")
            && !home.is_empty()
        {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("NexusSystemMonitor");
        }
        std::env::temp_dir().join("NexusSystemMonitor")
    }
}

/// Returns the default telemetry SQLite DB path, delegating to `nexus_disk::default_telemetry_db_path()`.
pub fn default_telemetry_db_path() -> PathBuf {
    nexus_disk::default_telemetry_db_path()
}

impl UserPreferences {
    /// Returns the default macOS Application Support path:
    /// `~/Library/Application Support/NexusSystemMonitor/preferences.json`.
    pub fn default_path() -> PathBuf {
        if let Ok(custom) = std::env::var("NEXUS_PREFS_PATH")
            && !custom.is_empty()
        {
            return PathBuf::from(custom);
        }
        app_support_dir().join("preferences.json")
    }

    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        let mut prefs: Self = serde_json::from_str(&raw)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        prefs.active_skin_id = CompactString::from(canonical_popout_skin_id(&prefs.active_skin_id));
        prefs.update_interval_ms = prefs.update_interval_ms.clamp(100, 10_000);
        prefs.visual_bloom_level = prefs.visual_bloom_level.clamp(1, 11);
        prefs.text_size_percent = clamp_text_size_percent(prefs.text_size_percent);
        prefs.display_saturation = prefs.display_saturation.clamp(0.0, 1.5);
        prefs.nexusglass_frost = prefs.nexusglass_frost.min(100);
        prefs.nexusglass_tint = prefs.nexusglass_tint.min(100);
        prefs.nexusglass_refraction = prefs.nexusglass_refraction.min(100);
        prefs.nexusglass_saturation = prefs.nexusglass_saturation.min(100);
        prefs.nexusglass_surface_wash = prefs.nexusglass_surface_wash.min(100);
        if prefs.lhm_bridge_url.trim().is_empty() {
            prefs.lhm_bridge_url = default_lhm_bridge_url();
        }
        if prefs.schema_revision < 3 {
            prefs.schema_revision = 3;
            let defaults = default_process_columns();
            for col in &mut prefs.process_columns {
                if col.id == "token" {
                    col.style = ColumnDisplayStyle::Hidden;
                }
                if let Some(def) = defaults.iter().find(|d| d.id == col.id) {
                    col.label = def.label.clone();
                }
            }
            if !prefs.process_columns.iter().any(|c| c.id == "impact")
                && let Some(impact_col) = defaults.iter().find(|c| c.id == "impact").cloned()
            {
                let insert_pos = prefs
                    .process_columns
                    .iter()
                    .position(|c| c.id == "name")
                    .map_or(0, |idx| idx + 1)
                    .min(prefs.process_columns.len());
                prefs.process_columns.insert(insert_pos, impact_col);
            }
            // Place Application / Process and Impact first if PID was still at index 0 from v1
            if prefs.process_columns.first().is_some_and(|c| c.id == "pid") {
                prefs.process_columns.sort_by_key(|c| {
                    defaults
                        .iter()
                        .position(|d| d.id == c.id)
                        .unwrap_or(usize::MAX)
                });
            }
        }
        if prefs.schema_revision < 4 {
            // 3 -> 4 adds `density` only (serde default Comfortable); nothing to migrate.
            prefs.schema_revision = 4;
        }
        if prefs.schema_revision < 5 {
            let legacy_all_visible = [
                "name",
                "version",
                "size",
                "cpu",
                "mem",
                "bundle_id",
                "inspect",
            ]
            .iter()
            .all(|id| {
                prefs
                    .app_columns
                    .iter()
                    .any(|c| c.id == *id && c.style != ColumnDisplayStyle::Hidden)
            });
            if legacy_all_visible {
                prefs.app_columns = default_app_columns();
            }
            prefs.schema_revision = 5;
        }
        if prefs.schema_revision < 6 {
            // 5 -> 6 adds NexusGlass tuning fields via serde defaults.
            prefs.schema_revision = 6;
        }
        if prefs.schema_revision < 7 {
            // 6 -> 7 adds `uiStyle`, `workspaceLayout`, `instrumentStyleOverride`. A legacy
            // RetroVfd instrument style with no override becomes an explicit RetroVfd override.
            if prefs.instrument_style_override.is_none()
                && prefs.instrument_style == nexus_core::InstrumentStyle::RetroVfd
            {
                prefs.instrument_style_override = Some(InstrumentStyleOverride::RetroVfd);
            }
            prefs.schema_revision = 7;
        }
        if prefs.schema_revision < 8 {
            // 7 -> 8 adopts the 13-style `UiStyle` roster via serde aliases and keeps
            // existing `dashboard_uses_custom_tiles` layouts untouched.
            prefs.schema_revision = 8;
        }
        for missing_col in default_app_columns() {
            if !prefs.app_columns.iter().any(|c| c.id == missing_col.id) {
                let insert_pos = prefs
                    .app_columns
                    .iter()
                    .position(|c| c.id == "bundle_id")
                    .unwrap_or(prefs.app_columns.len());
                prefs.app_columns.insert(insert_pos, missing_col);
            }
        }
        Ok(prefs)
    }

    pub fn load_or_default(path: &Path) -> Self {
        match Self::load_from(path) {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "nexus: failed to load preferences from {}: {e}",
                    path.display()
                );
                Self::default()
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp_path = path.with_extension(format!("json.tmp.{}", std::process::id()));
        let write_result = (|| {
            let mut file = fs::File::create(&tmp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, path)
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }

    pub fn apply_to_theme(&self, theme: &mut ThemeEngine) {
        theme.display_mode = self.display_mode;
        theme.instrument_style = self.instrument_style;
        theme.ui_style = self.ui_style;
        theme.workspace_layout = self.workspace_layout;
        theme.instrument_style_override = match self.instrument_style_override {
            Some(o) => o,
            None if self.instrument_style == nexus_core::InstrumentStyle::RetroVfd => {
                InstrumentStyleOverride::RetroVfd
            }
            None => InstrumentStyleOverride::default(),
        };
        theme.sync_instrument_style();
        theme.vfd_text_color = self.vfd_text_color;
        theme.glass_preset = self.glass_preset;
        theme.custom_preset = self.custom_preset.clone();
        theme.nexusglass_enabled = self.nexusglass_enabled;
        theme.nexusglass_frost = self.nexusglass_frost.min(100);
        theme.nexusglass_tint = self.nexusglass_tint.min(100);
        theme.nexusglass_refraction = self.nexusglass_refraction.min(100);
        theme.nexusglass_saturation = self.nexusglass_saturation.min(100);
        theme.nexusglass_surface_wash = self.nexusglass_surface_wash.min(100);
        theme.nexusglass_freeze_behind = self.nexusglass_freeze_behind;
        theme.popout_mode = self.popout_mode;
        theme.popout_opacity = self.popout_opacity.clamp(0.2, 1.0);
        theme.popout_opaque_on_hover = self.popout_opaque_on_hover;
        theme.active_skin_id = CompactString::from(canonical_popout_skin_id(&self.active_skin_id));
        theme.text_size_percent = clamp_text_size_percent(self.text_size_percent);
        theme.visual_bloom = self.visual_bloom;
        theme.visual_bloom_level = self.visual_bloom_level.clamp(1, 11);
        theme.display_saturation = self.display_saturation.clamp(0.0, 1.5);
        theme.smooth_graph_curves = self.smooth_graph_curves;
        theme.high_frequency_visuals = self.high_frequency_visuals;
        theme.smooth_graph_scrolling = self.smooth_graph_scrolling;
        theme.density = self.density;
    }

    pub fn capture_from(
        theme: &ThemeEngine,
        update_interval_ms: u64,
        rules: &[ProcessRule],
    ) -> Self {
        Self {
            schema_revision: SCHEMA_REVISION,
            display_mode: theme.display_mode,
            instrument_style: theme.effective_instrument_style(),
            ui_style: theme.ui_style,
            workspace_layout: theme.workspace_layout,
            instrument_style_override: Some(theme.instrument_style_override),
            vfd_text_color: theme.vfd_text_color,
            glass_preset: theme.glass_preset,
            nexusglass_enabled: theme.nexusglass_enabled,
            nexusglass_frost: theme.nexusglass_frost.min(100),
            nexusglass_tint: theme.nexusglass_tint.min(100),
            nexusglass_refraction: theme.nexusglass_refraction.min(100),
            nexusglass_saturation: theme.nexusglass_saturation.min(100),
            nexusglass_surface_wash: theme.nexusglass_surface_wash.min(100),
            nexusglass_freeze_behind: theme.nexusglass_freeze_behind,
            popout_mode: theme.popout_mode,
            popout_opacity: theme.popout_opacity,
            popout_opaque_on_hover: theme.popout_opaque_on_hover,
            active_skin_id: theme.active_skin_id.clone(),
            update_interval_ms: update_interval_ms.clamp(100, 10_000),
            text_size_percent: clamp_text_size_percent(theme.text_size_percent),
            visual_bloom: theme.visual_bloom,
            visual_bloom_level: theme.visual_bloom_level.clamp(1, 11),
            rules: rules.to_vec(),
            custom_preset: theme.custom_preset.clone(),
            smooth_graph_curves: theme.smooth_graph_curves,
            high_frequency_visuals: theme.high_frequency_visuals,
            smooth_graph_scrolling: theme.smooth_graph_scrolling,
            density: theme.density,
            display_saturation: theme.display_saturation.clamp(0.0, 1.5),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_file(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!(
            "nexus_prefs_{name}_{}_{nanos}.json",
            std::process::id()
        ))
    }

    #[test]
    fn corrupt_legacy_workspace_keeps_other_preferences() {
        let mut prefs = UserPreferences {
            update_interval_ms: 1500,
            quiet_hours_enabled: true,
            text_size_percent: 125,
            ..UserPreferences::default()
        };
        prefs.workspace_profile = None;
        let mut v = serde_json::to_value(&prefs).expect("to value");
        // An unknown face name inside the legacy page used to fail the whole file.
        v["workspaceProfile"] = serde_json::json!({
            "id": "default", "name": "Default Workspace",
            "page": { "tiles": [ { "id": "t", "title": "T", "face": "NoSuchFace", "sensors": [] } ] }
        });
        let path = tmp_file("corrupt_legacy");
        std::fs::write(&path, v.to_string()).expect("write");
        let loaded = UserPreferences::load_from(&path).expect("other fields still parse");
        let _ = std::fs::remove_file(&path);
        assert!(loaded.workspace_profile.is_none());
        assert_eq!(loaded.update_interval_ms, 1500);
        assert!(loaded.quiet_hours_enabled);
        assert_eq!(loaded.text_size_percent, 125);
    }

    #[test]
    fn good_legacy_workspace_still_loads() {
        let prefs = UserPreferences {
            workspace_profile: Some(WorkspaceProfile {
                id: CompactString::const_new("default"),
                name: CompactString::const_new("Default Workspace"),
                page: crate::faces::PageEngine::new_default_summary(),
            }),
            ..UserPreferences::default()
        };
        let path = tmp_file("good_legacy");
        prefs.save_to(&path).expect("save");
        let loaded = UserPreferences::load_from(&path).expect("load");
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded.workspace_profile, prefs.workspace_profile);
    }

    #[test]
    fn smooth_graph_scrolling_defaults_false_and_round_trips() {
        assert!(!UserPreferences::default().smooth_graph_scrolling);
        let mut theme = ThemeEngine::new();
        assert!(!theme.smooth_graph_scrolling);

        theme.smooth_graph_scrolling = true;
        let prefs = UserPreferences::capture_from(&theme, 500, &[]);
        assert!(prefs.smooth_graph_scrolling);

        let path = tmp_file("smooth_scroll");
        prefs.save_to(&path).expect("save");
        let raw = std::fs::read_to_string(&path).expect("read");
        assert!(raw.contains("\"smoothGraphScrolling\": true"));

        let loaded = UserPreferences::load_from(&path).expect("load");
        assert!(loaded.smooth_graph_scrolling);

        let mut restored_theme = ThemeEngine::new();
        loaded.apply_to_theme(&mut restored_theme);
        assert!(restored_theme.smooth_graph_scrolling);

        // Missing field in older JSON files defaults to false.
        let mut v: serde_json::Value = serde_json::from_str(&raw).expect("parse json");
        v.as_object_mut().unwrap().remove("smoothGraphScrolling");
        std::fs::write(&path, v.to_string()).expect("write without field");
        let legacy = UserPreferences::load_from(&path).expect("load legacy");
        let _ = std::fs::remove_file(&path);
        assert!(!legacy.smooth_graph_scrolling);
    }

    #[test]
    fn revision_5_migrates_to_6_with_nexusglass_defaults_and_round_trips() {
        let mut rev5_json = serde_json::to_value(UserPreferences::default()).expect("to value");
        let obj = rev5_json.as_object_mut().expect("object");
        obj.insert("schemaRevision".to_string(), serde_json::json!(5));
        for k in [
            "nexusglassFrost",
            "nexusglassTint",
            "nexusglassRefraction",
            "nexusglassSaturation",
            "nexusglassSurfaceWash",
            "nexusglassFreezeBehind",
        ] {
            obj.remove(k);
        }
        let path = tmp_file("rev5_to_rev6");
        std::fs::write(&path, rev5_json.to_string()).expect("write rev5");

        let migrated = UserPreferences::load_from(&path).expect("load rev5");
        assert_eq!(migrated.schema_revision, SCHEMA_REVISION);
        assert_eq!(migrated.nexusglass_frost, 52);
        assert_eq!(migrated.nexusglass_tint, 50);
        assert_eq!(migrated.nexusglass_refraction, 67);
        assert_eq!(migrated.nexusglass_saturation, 62);
        assert_eq!(migrated.nexusglass_surface_wash, 50);
        assert!(!migrated.nexusglass_freeze_behind);
        assert!(!migrated.nexusglass_enabled);

        let mut theme = ThemeEngine::new();
        migrated.apply_to_theme(&mut theme);
        theme.nexusglass_frost = 88;
        theme.nexusglass_tint = 24;
        theme.nexusglass_refraction = 91;
        theme.nexusglass_saturation = 45;
        theme.nexusglass_surface_wash = 72;
        theme.nexusglass_freeze_behind = true;

        let captured = UserPreferences::capture_from(&theme, 500, &[]);
        captured.save_to(&path).expect("save rev6");
        let raw_saved = std::fs::read_to_string(&path).expect("read saved rev6");
        assert!(raw_saved.contains("\"nexusglassFrost\": 88"));
        assert!(raw_saved.contains("\"nexusglassTint\": 24"));
        assert!(raw_saved.contains("\"nexusglassRefraction\": 91"));
        assert!(raw_saved.contains("\"nexusglassSaturation\": 45"));
        assert!(raw_saved.contains("\"nexusglassSurfaceWash\": 72"));
        assert!(raw_saved.contains("\"nexusglassFreezeBehind\": true"));
        assert!(!raw_saved.contains("hyperglass"));

        let reloaded = UserPreferences::load_from(&path).expect("reload rev6");
        let _ = std::fs::remove_file(&path);

        assert_eq!(reloaded.schema_revision, SCHEMA_REVISION);
        assert_eq!(reloaded.nexusglass_frost, 88);
        assert_eq!(reloaded.nexusglass_tint, 24);
        assert_eq!(reloaded.nexusglass_refraction, 91);
        assert_eq!(reloaded.nexusglass_saturation, 45);
        assert_eq!(reloaded.nexusglass_surface_wash, 72);
        assert!(reloaded.nexusglass_freeze_behind);
    }

    fn rev6_json(instrument_style: nexus_core::InstrumentStyle) -> serde_json::Value {
        let prefs = UserPreferences {
            instrument_style,
            ..UserPreferences::default()
        };
        let mut v = serde_json::to_value(prefs).expect("to value");
        let obj = v.as_object_mut().expect("object");
        obj.insert("schemaRevision".to_string(), serde_json::json!(6));
        for k in ["uiStyle", "workspaceLayout", "instrumentStyleOverride"] {
            obj.remove(k);
        }
        v
    }

    #[test]
    fn revision_6_migrates_to_7_with_auto_override_by_default() {
        let path = tmp_file("rev6_to_rev7_default");
        std::fs::write(
            &path,
            rev6_json(nexus_core::InstrumentStyle::Modern).to_string(),
        )
        .expect("write rev6");
        let migrated = UserPreferences::load_from(&path).expect("load rev6");
        let _ = std::fs::remove_file(&path);
        assert_eq!(migrated.schema_revision, SCHEMA_REVISION);
        assert_eq!(migrated.ui_style, UiStyle::NexusModern);
        assert_eq!(
            migrated.workspace_layout,
            WorkspaceLayout::InstrumentConsole
        );
        assert_eq!(migrated.instrument_style_override, None);

        let mut theme = ThemeEngine::new();
        theme.instrument_style_override = InstrumentStyleOverride::RetroVfd;
        migrated.apply_to_theme(&mut theme);
        assert_eq!(
            theme.instrument_style_override,
            InstrumentStyleOverride::Auto
        );
        assert_eq!(
            theme.effective_instrument_style(),
            nexus_core::InstrumentStyle::Modern
        );
    }

    #[test]
    fn revision_6_retro_vfd_instrument_style_is_preserved_as_override() {
        let path = tmp_file("rev6_to_rev7_retro");
        std::fs::write(
            &path,
            rev6_json(nexus_core::InstrumentStyle::RetroVfd).to_string(),
        )
        .expect("write rev6");
        let migrated = UserPreferences::load_from(&path).expect("load rev6");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            migrated.instrument_style_override,
            Some(InstrumentStyleOverride::RetroVfd)
        );

        let mut theme = ThemeEngine::new();
        migrated.apply_to_theme(&mut theme);
        assert_eq!(
            theme.effective_instrument_style(),
            nexus_core::InstrumentStyle::RetroVfd
        );
        let captured = UserPreferences::capture_from(&theme, 500, &[]);
        assert_eq!(
            captured.instrument_style_override,
            Some(InstrumentStyleOverride::RetroVfd)
        );
    }

    #[test]
    fn save_to_round_trips_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!(
            "nexus_prefs_atomic_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let path = dir.join("preferences.json");
        let prefs = UserPreferences {
            ui_style: UiStyle::Retro,
            workspace_layout: WorkspaceLayout::BentoStudio,
            instrument_style_override: Some(InstrumentStyleOverride::Modern),
            ..UserPreferences::default()
        };
        prefs.save_to(&path).expect("save");
        prefs.save_to(&path).expect("overwrite");
        let loaded = UserPreferences::load_from(&path).expect("load");
        let leftovers = std::fs::read_dir(&dir).expect("read dir").count();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.ui_style, UiStyle::Retro);
        assert_eq!(loaded.workspace_layout, WorkspaceLayout::BentoStudio);
        assert_eq!(
            loaded.instrument_style_override,
            Some(InstrumentStyleOverride::Modern)
        );
        assert_eq!(leftovers, 1, "only preferences.json may remain");
    }

    #[test]
    fn legacy_hyperglass_json_keys_deserialize_seamlessly() {
        let mut legacy_json = serde_json::to_value(UserPreferences::default()).expect("to value");
        let obj = legacy_json.as_object_mut().expect("object");
        for k in [
            "nexusglassFrost",
            "nexusglassTint",
            "nexusglassRefraction",
            "nexusglassSaturation",
            "nexusglassSurfaceWash",
            "nexusglassFreezeBehind",
        ] {
            obj.remove(k);
        }
        obj.insert("hyperglassFrost".to_string(), serde_json::json!(77));
        obj.insert("hyperglassTint".to_string(), serde_json::json!(33));
        obj.insert("hyperglassRefraction".to_string(), serde_json::json!(81));
        obj.insert("hyperglassSaturation".to_string(), serde_json::json!(49));
        obj.insert("hyperglassSurfaceWash".to_string(), serde_json::json!(64));
        obj.insert(
            "hyperglassFreezeBehind".to_string(),
            serde_json::json!(true),
        );

        let path = tmp_file("legacy_hyperglass_aliases");
        std::fs::write(&path, legacy_json.to_string()).expect("write legacy");
        let loaded = UserPreferences::load_from(&path).expect("load legacy");
        let _ = std::fs::remove_file(&path);

        assert_eq!(loaded.nexusglass_frost, 77);
        assert_eq!(loaded.nexusglass_tint, 33);
        assert_eq!(loaded.nexusglass_refraction, 81);
        assert_eq!(loaded.nexusglass_saturation, 49);
        assert_eq!(loaded.nexusglass_surface_wash, 64);
        assert!(loaded.nexusglass_freeze_behind);
    }

    #[test]
    fn automation_auto_execute_defaults_false_and_preserves_legacy_upgrade_safety() {
        assert!(!UserPreferences::default().automation_auto_execute);

        let mut legacy_json = serde_json::to_value(UserPreferences::default()).expect("to value");
        let obj = legacy_json.as_object_mut().expect("object");
        obj.insert("autobalanceEnabled".to_string(), serde_json::json!(true));
        obj.remove("automationAutoExecute");

        let path = tmp_file("legacy_auto_execute");
        std::fs::write(&path, legacy_json.to_string()).expect("write legacy");
        let loaded = UserPreferences::load_from(&path).expect("load legacy");
        let _ = std::fs::remove_file(&path);

        assert!(loaded.autobalance_enabled);
        assert!(!loaded.automation_auto_execute);

        let enabled_prefs = UserPreferences {
            automation_auto_execute: true,
            ..UserPreferences::default()
        };
        let path2 = tmp_file("enabled_auto_execute");
        enabled_prefs.save_to(&path2).expect("save");
        let reloaded = UserPreferences::load_from(&path2).expect("reload");
        let _ = std::fs::remove_file(&path2);
        assert!(reloaded.automation_auto_execute);
    }

    #[test]
    fn sensor_bridges_and_ai_mcp_default_off_including_legacy_json() {
        let def = UserPreferences::default();
        assert!(!def.hwinfo_bridge_enabled);
        assert!(!def.lhm_bridge_enabled);
        assert_eq!(def.lhm_bridge_url, "http://127.0.0.1:8085/data.json");
        assert!(!def.ai_mcp_enabled);

        let mut legacy_json = serde_json::to_value(&def).expect("to value");
        let obj = legacy_json.as_object_mut().expect("object");
        for k in [
            "hwinfoBridgeEnabled",
            "lhmBridgeEnabled",
            "lhmBridgeUrl",
            "aiMcpEnabled",
        ] {
            obj.remove(k);
        }

        let path = tmp_file("legacy_bridges_mcp");
        std::fs::write(&path, legacy_json.to_string()).expect("write legacy");
        let loaded = UserPreferences::load_from(&path).expect("load legacy");
        let _ = std::fs::remove_file(&path);

        assert!(!loaded.hwinfo_bridge_enabled);
        assert!(!loaded.lhm_bridge_enabled);
        assert_eq!(loaded.lhm_bridge_url, "http://127.0.0.1:8085/data.json");
        assert!(!loaded.ai_mcp_enabled);

        let custom = UserPreferences {
            hwinfo_bridge_enabled: true,
            lhm_bridge_enabled: true,
            lhm_bridge_url: "http://127.0.0.1:9090/data.json".to_string(),
            ai_mcp_enabled: true,
            ..UserPreferences::default()
        };
        let path2 = tmp_file("enabled_bridges_mcp");
        custom.save_to(&path2).expect("save");
        let reloaded = UserPreferences::load_from(&path2).expect("reload");
        let _ = std::fs::remove_file(&path2);

        assert!(reloaded.hwinfo_bridge_enabled);
        assert!(reloaded.lhm_bridge_enabled);
        assert_eq!(reloaded.lhm_bridge_url, "http://127.0.0.1:9090/data.json");
        assert!(reloaded.ai_mcp_enabled);
    }

    #[test]
    fn default_telemetry_db_path_matches_nexus_disk() {
        assert_eq!(
            default_telemetry_db_path(),
            nexus_disk::default_telemetry_db_path()
        );
    }

    #[test]
    fn fresh_default_uses_standard_visuals_and_unseen_welcome() {
        let def = UserPreferences::default();
        assert!(!def.nexusglass_enabled);
        assert!(!def.welcome_seen);

        let missing = tmp_file("missing_fresh_install");
        let loaded = UserPreferences::load_from(&missing).expect("missing file yields defaults");
        assert!(!loaded.nexusglass_enabled);
        assert!(!loaded.welcome_seen);
    }

    #[test]
    fn legacy_prefs_preserve_nexusglass_enabled_and_default_welcome_seen_true() {
        for key in [
            "nexusglassEnabled",
            "hyperglassEnabled",
            "useCrystalGlassBackdrop",
        ] {
            let mut v = serde_json::to_value(UserPreferences::default()).expect("to value");
            let obj = v.as_object_mut().expect("object");
            obj.remove("nexusglassEnabled");
            obj.remove("welcomeSeen");
            obj.insert(key.to_string(), serde_json::json!(true));

            let path = tmp_file(&format!("legacy_{key}"));
            std::fs::write(&path, v.to_string()).expect("write legacy");
            let loaded = UserPreferences::load_from(&path).expect("load legacy");
            let _ = std::fs::remove_file(&path);

            assert!(loaded.nexusglass_enabled, "key {key} must preserve true");
            assert!(
                loaded.welcome_seen,
                "legacy prefs without welcomeSeen must default welcome_seen = true"
            );
        }
    }

    #[test]
    fn welcome_seen_round_trips_through_save_and_load() {
        let prefs = UserPreferences {
            welcome_seen: true,
            nexusglass_enabled: true,
            ..UserPreferences::default()
        };
        let path = tmp_file("welcome_seen_roundtrip");
        prefs.save_to(&path).expect("save");
        let raw = std::fs::read_to_string(&path).expect("read");
        assert!(raw.contains("\"welcomeSeen\": true"));
        assert!(raw.contains("\"nexusglassEnabled\": true"));
        let loaded = UserPreferences::load_from(&path).expect("load");
        let _ = std::fs::remove_file(&path);
        assert!(loaded.welcome_seen);
        assert!(loaded.nexusglass_enabled);
    }

    #[test]
    fn fresh_profile_uses_host_os_style_default() {
        let def = UserPreferences::default();
        assert_eq!(def.schema_revision, 8);
        assert_eq!(def.ui_style, UiStyle::default_for_host_os());

        let missing = tmp_file("missing_host_os_style");
        let loaded = UserPreferences::load_from(&missing).expect("fresh default");
        assert_eq!(loaded.schema_revision, 8);
        assert_eq!(loaded.ui_style, UiStyle::default_for_host_os());
    }

    #[test]
    fn legacy_v6_and_v7_prefs_migrate_to_revision_8_preserving_aliases_and_custom_tiles() {
        let cases = [
            (7, "ModernGlass", UiStyle::NexusModern),
            (7, "WindowsXp", UiStyle::Windows7),
            (7, "Fancy", UiStyle::NexusModern),
            (7, "MacOs", UiStyle::MacOs27),
            (7, "KdePlasma", UiStyle::KdePlasma68),
            (7, "Futuristic", UiStyle::Jarvis),
            (6, "ModernGlass", UiStyle::NexusModern),
            (6, "WindowsXp", UiStyle::Windows7),
        ];
        for (rev, raw_style, expected_style) in cases {
            let mut v = serde_json::to_value(UserPreferences::default()).expect("to value");
            let obj = v.as_object_mut().expect("object");
            obj.insert("schemaRevision".to_string(), serde_json::json!(rev));
            obj.insert("uiStyle".to_string(), serde_json::json!(raw_style));
            obj.insert(
                "dashboardUsesCustomTiles".to_string(),
                serde_json::json!(true),
            );
            obj.insert("updateIntervalMs".to_string(), serde_json::json!(750));
            obj.insert("quietHoursEnabled".to_string(), serde_json::json!(true));

            let path = tmp_file(&format!("v{rev}_{raw_style}"));
            std::fs::write(&path, v.to_string()).expect("write legacy");
            let loaded = UserPreferences::load_from(&path).expect("load legacy");
            let _ = std::fs::remove_file(&path);

            assert_eq!(loaded.schema_revision, 8, "v{rev} {raw_style}");
            assert_eq!(loaded.ui_style, expected_style, "v{rev} {raw_style}");
            assert!(
                loaded.dashboard_uses_custom_tiles,
                "v{rev} {raw_style} must preserve dashboard_uses_custom_tiles"
            );
            assert_eq!(loaded.update_interval_ms, 750);
            assert!(loaded.quiet_hours_enabled);
        }
    }
}
