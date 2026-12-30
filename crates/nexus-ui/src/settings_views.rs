//! Liquid Settings: a two-column, searchable Settings view.
//!
//! The left column (216 px) holds a live search field and the five category rows. The
//! right column shows the cards of the active category, or every matching card across
//! all categories while a search query is present.
//!
//! A static card registry ([`SETTINGS_CARDS`]) drives search, category membership and the
//! per-card "Reset to defaults" button ([`reset_card`]).

use crate::desktop_views::{
    AutomationRuntimeState, ColorWheelState, SensorAndAiSettings, apply_curated_theme_preset,
    build_mcp_json_config, draw_hsv_color_wheel, hig_amber, hig_blue, hig_gray, hig_green,
    hig_status_pill, resolve_nexus_mcp_executable_for, srgb_to_color32,
};
use crate::liquid::{
    SettingsIcon, draw_hairline, draw_settings_icon, focus_ring_color, settings_expander_card,
    settings_group_card, settings_group_header, settings_item_row,
};
use crate::style::{
    EnvFlags, InstrumentStyleOverride, ResolvedStyleTokens, StyleSpec, UiStyle,
    resolve_surface_tokens,
};
use crate::style_painters::{
    draw_focus_ring, draw_focus_ring_color, draw_optical_row_highlight, draw_style_mini_preview,
    draw_styled_card_chrome, draw_styled_meter,
};
use crate::theme::spacing::{SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION};
use crate::theme::{CrystalGlassPreset, Density, ThemeEngine, ThemePresetMetadata};
use crate::widgets::kit::{kit_slider, kit_toggle};
use compact_str::CompactString;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use nexus_automation::{AutoBalanceService, IdleThrottleService, QuietHoursService};
use nexus_collectors_macos::system_ops::{
    SensorBridgeConfig, sensor_bridge_status, set_sensor_bridge_config,
};
use nexus_core::{
    BONJOUR_SERVICE_TYPE, DEFAULT_REMOTE_PORT, DisplayMode, RemoteServerConfig, RemoteServerHandle,
    VfdTextColor,
};

/// Width of the left column (search + category rows).
pub const SETTINGS_LEFT_W: f32 = 216.0;
/// Height of one category row (>= 28 px hit target).
pub const SETTINGS_NAV_ROW_H: f32 = 32.0;
/// Minimum height of a "Reset to defaults" button.
pub const RESET_BUTTON_MIN_H: f32 = 24.0;
/// Remote-server defaults. Mirrors the `DesktopApp` field initialisers.
pub const DEFAULT_REMOTE_ALLOW_CGNAT: bool = false;
pub const DEFAULT_REMOTE_ADVERTISE_BONJOUR: bool = true;

// ---------------------------------------------------------------------------
// Categories
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    StyleAndTheme,
    GlassAndEffects,
    PopoutAndDisplay,
    AutomationAndAlerts,
    RemoteAndUpdates,
}

impl SettingsTab {
    pub const ALL: [Self; 5] = [
        Self::StyleAndTheme,
        Self::GlassAndEffects,
        Self::PopoutAndDisplay,
        Self::AutomationAndAlerts,
        Self::RemoteAndUpdates,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::StyleAndTheme => "Style & Theme",
            Self::GlassAndEffects => "Glass & Effects",
            Self::PopoutAndDisplay => "Popout & Display",
            Self::AutomationAndAlerts => "Automation & Alerts",
            Self::RemoteAndUpdates => "Remote & Updates",
        }
    }

    const fn icon(self) -> SettingsIcon {
        match self {
            Self::StyleAndTheme => SettingsIcon::Appearance,
            Self::GlassAndEffects => SettingsIcon::Sparkles,
            Self::PopoutAndDisplay => SettingsIcon::Popout,
            Self::AutomationAndAlerts => SettingsIcon::Automation,
            Self::RemoteAndUpdates => SettingsIcon::Remote,
        }
    }

    /// Parses a CLI/slug name into a [`SettingsTab`] (case-insensitive, ignoring hyphens/spaces).
    pub fn from_slug(raw: &str) -> Option<Self> {
        let norm: String = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match norm.as_str() {
            "style" | "styleandtheme" | "theme" => Some(Self::StyleAndTheme),
            "glass" | "glassandeffects" | "effects" | "nexusglass" => Some(Self::GlassAndEffects),
            "popout" | "popoutanddisplay" | "display" => Some(Self::PopoutAndDisplay),
            "automation" | "automationandalerts" | "alerts" => Some(Self::AutomationAndAlerts),
            "remote" | "remoteandupdates" | "updates" => Some(Self::RemoteAndUpdates),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Card registry
// ---------------------------------------------------------------------------

/// One Settings card: drives search, category membership and per-card reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsCard {
    pub category: SettingsTab,
    pub id: &'static str,
    pub title: &'static str,
    pub controls: &'static [&'static str],
    /// The card holds persisted values with defaults and shows "Reset to defaults".
    pub tunable: bool,
}

pub const SETTINGS_CARDS: &[SettingsCard] = &[
    // Style & Theme
    SettingsCard {
        category: SettingsTab::StyleAndTheme,
        id: "style.preview",
        title: "Live Widget Preview",
        controls: &[
            "Preview toggle",
            "Preview slider",
            "Status pill",
            "Meter",
            "Card chrome",
            "Focus ring",
        ],
        tunable: false,
    },
    SettingsCard {
        category: SettingsTab::StyleAndTheme,
        id: "style.ui_style",
        title: "UI Style",
        controls: &[
            "Modern / Native OS",
            "Classic / Heritage OS",
            "Custom / Aesthetic",
            "macOS 27",
            "Windows 11",
            "KDE Plasma 6.8",
            "Nexus Modern",
            "Windows 7",
            "Windows Vista",
            "Retro",
            "SteamOS",
            "Anime",
            "JARVIS",
            "Minimalist",
            "Sakura",
            "SteamPunk",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::StyleAndTheme,
        id: "style.color_theme",
        title: "Color Theme",
        controls: &[
            "Color theme preset",
            "Curated Theme Presets",
            "Crystal Glass",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::StyleAndTheme,
        id: "style.instrument",
        title: "Instrument Style Override",
        controls: &["Auto (per Style)", "Modern", "Retro VFD", "Meter style"],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::StyleAndTheme,
        id: "style.studio",
        title: "Custom Theme Studio (HSV Wheel & JSON)",
        controls: &[
            "HSV color wheel",
            "Export Preset JSON",
            "Import Custom Preset JSON",
        ],
        tunable: false,
    },
    SettingsCard {
        category: SettingsTab::StyleAndTheme,
        id: "style.welcome",
        title: "Welcome Tour",
        controls: &["Replay Welcome Tour"],
        tunable: false,
    },
    // Glass & Effects
    SettingsCard {
        category: SettingsTab::GlassAndEffects,
        id: "glass.preview",
        title: "Live Preview",
        controls: &["Live Preview", "Frosted glass card", "Sample telemetry"],
        tunable: false,
    },
    SettingsCard {
        category: SettingsTab::GlassAndEffects,
        id: "glass.nexusglass",
        title: "NexusGlass",
        controls: &[
            "NexusGlass Backdrop",
            "Frost",
            "Tint",
            "Edge refraction",
            "Color saturation",
            "Surface wash",
            "Freeze glass while not in front",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::GlassAndEffects,
        id: "glass.effects",
        title: "Visual Effects",
        controls: &[
            "Visual Bloom (VFD Phosphor & Trace Glow)",
            "Bloom Level",
            "Display Saturation",
            "Smooth Graph Curves (Cubic Bezier)",
            "High-Frequency Visuals (60 Hz Frame Pacing)",
            "Smooth 60 Hz graph scrolling",
            "Density",
        ],
        tunable: true,
    },
    // Popout & Display
    SettingsCard {
        category: SettingsTab::PopoutAndDisplay,
        id: "pop.display",
        title: "Display & Telemetry Cadence",
        controls: &["Display Mode", "VFD Color", "Refresh Rate", "Gaming Mode"],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::PopoutAndDisplay,
        id: "pop.popout",
        title: "Popout Mini-Monitor",
        controls: &[
            "Popout Window",
            "Popout Skin",
            "Window Level",
            "Popout Opacity",
            "Full Opacity on Hover",
            "Default Placement",
        ],
        tunable: true,
    },
    // Automation & Alerts
    SettingsCard {
        category: SettingsTab::AutomationAndAlerts,
        id: "auto.quiet",
        title: "Quiet Hours & Background Automation",
        controls: &[
            "Quiet Hours Window",
            "Window (Start / End HH:MM)",
            "Auto-Balance High-CPU (>80% CPU to nice +10)",
            "Throttle Idle Background (nice +19)",
            "Execute automation actions automatically",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::AutomationAndAlerts,
        id: "auto.alerts",
        title: "Alert Thresholds & Webhook",
        controls: &[
            "CPU Alert %",
            "Memory Alert %",
            "Thermal Alert C",
            "Disk Alert %",
            "Webhook URL",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::AutomationAndAlerts,
        id: "auto.rules",
        title: "Watchdog Rules",
        controls: &["Process Pattern", "CPU % Threshold", "Save Watchdog Rule"],
        tunable: false,
    },
    SettingsCard {
        category: SettingsTab::AutomationAndAlerts,
        id: "auto.confirm",
        title: "Safety & Confirmations",
        controls: &["Process Action Confirmations", "Reset Confirmations"],
        tunable: false,
    },
    // Remote & Updates
    SettingsCard {
        category: SettingsTab::RemoteAndUpdates,
        id: "rem.server",
        title: "Companion Remote Server",
        controls: &[
            "Encrypted Telemetry Server",
            "Allow Tailscale / CGNAT peers (100.64.0.0/10)",
            "Advertise via Bonjour (dns-sd -R)",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::RemoteAndUpdates,
        id: "rem.sensors",
        title: "Sensors",
        controls: &[
            "HWiNFO Shared Memory (Windows)",
            "LibreHardwareMonitor Local HTTP",
            "Localhost URL",
        ],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::RemoteAndUpdates,
        id: "rem.ai",
        title: "AI Access",
        controls: &["Enable Local AI Access (MCP)", "Copy MCP JSON Config"],
        tunable: true,
    },
    SettingsCard {
        category: SettingsTab::RemoteAndUpdates,
        id: "rem.updates",
        title: "Updates",
        controls: &["Updates", "Check for updates"],
        tunable: false,
    },
];

/// Case-insensitive substring match of `query` against the card's category label,
/// title and control labels. An empty (or blank) query matches nothing.
pub fn card_matches(card: &SettingsCard, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return false;
    }
    card.category.label().to_lowercase().contains(&q)
        || card.title.to_lowercase().contains(&q)
        || card.controls.iter().any(|c| c.to_lowercase().contains(&q))
}

/// Every registry card matching `query`, in registry order.
pub fn matching_cards(query: &str) -> Vec<&'static SettingsCard> {
    SETTINGS_CARDS
        .iter()
        .filter(|c| card_matches(c, query))
        .collect()
}

// ---------------------------------------------------------------------------
// Pure style / layout logic
// ---------------------------------------------------------------------------

/// Style picker groups. Every [`UiStyle`] appears in exactly one group.
pub const STYLE_GROUPS: [(&str, &[UiStyle]); 3] = [
    (
        "Modern / Native OS",
        &[
            UiStyle::MacOs27,
            UiStyle::Windows11,
            UiStyle::KdePlasma68,
            UiStyle::NexusModern,
        ],
    ),
    (
        "Classic / Heritage OS",
        &[UiStyle::Windows7, UiStyle::WindowsVista],
    ),
    (
        "Custom / Aesthetic",
        &[
            UiStyle::Retro,
            UiStyle::SteamOs,
            UiStyle::Anime,
            UiStyle::Jarvis,
            UiStyle::Minimalist,
            UiStyle::Sakura,
            UiStyle::SteamPunk,
        ],
    ),
];

/// Applies a picked UI style. Returns `true` when the style changed (caller marks dirty).
pub fn apply_style_choice(theme: &mut ThemeEngine, style: UiStyle) -> bool {
    if theme.ui_style == style {
        return false;
    }
    theme.ui_style = style;
    theme.sync_instrument_style();
    true
}

/// Applies an instrument style override. Returns `true` when it changed.
pub fn apply_instrument_override(theme: &mut ThemeEngine, o: InstrumentStyleOverride) -> bool {
    if theme.instrument_style_override == o {
        return false;
    }
    theme.instrument_style_override = o;
    theme.sync_instrument_style();
    true
}

/// Hint text for the `Auto (per Style)` instrument override, e.g. `Retro -> Retro VFD`.
pub fn instrument_auto_hint(style: UiStyle) -> String {
    format!(
        "Auto: {} -> {}",
        style.display_name(),
        InstrumentStyleOverride::Auto.resolve(style).label()
    )
}

fn instrument_override_label(o: InstrumentStyleOverride) -> &'static str {
    match o {
        InstrumentStyleOverride::Auto => "Auto (per Style)",
        InstrumentStyleOverride::Modern => "Modern",
        InstrumentStyleOverride::RetroVfd => "Retro VFD",
    }
}

// ---------------------------------------------------------------------------
// Reset to defaults
// ---------------------------------------------------------------------------

/// Mutable state reset by [`reset_card`].
pub struct SettingsResetTarget<'a> {
    pub theme: &'a mut ThemeEngine,
    pub color_wheel: &'a mut ColorWheelState,
    pub quiet_hours: &'a mut QuietHoursService,
    pub autobalance: &'a mut AutoBalanceService,
    pub idle_throttle: &'a mut IdleThrottleService,
    pub automation_auto_execute: &'a mut bool,
    pub alerts_cpu_thresh: &'a mut f64,
    pub alerts_mem_thresh: &'a mut f64,
    pub alerts_temp_thresh: &'a mut f64,
    pub alerts_disk_thresh: &'a mut f64,
    pub alerts_webhook_buf: &'a mut String,
    pub remote_allow_cgnat: &'a mut bool,
    pub remote_advertise_bonjour: &'a mut bool,
    pub sensor_ai: &'a mut SensorAndAiSettings,
}

/// Resets the theme-only fields of one card. Values mirror `ThemeEngine::new()`.
/// Returns `false` for card ids that are not theme-only.
pub fn reset_theme_card(card_id: &str, theme: &mut ThemeEngine) -> bool {
    match card_id {
        "style.ui_style" => {
            theme.ui_style = UiStyle::default_for_host_os();
            theme.sync_instrument_style();
        }
        "style.instrument" => {
            theme.instrument_style_override = InstrumentStyleOverride::default();
            theme.sync_instrument_style();
        }
        "glass.nexusglass" => theme.reset_nexusglass(),
        "glass.effects" => {
            theme.visual_bloom = true;
            theme.visual_bloom_level = 7;
            theme.display_saturation = 1.0;
            theme.smooth_graph_curves = true;
            theme.high_frequency_visuals = true;
            theme.smooth_graph_scrolling = false;
            theme.density = Density::default();
        }
        "pop.display" => {
            theme.display_mode = DisplayMode::Color;
            theme.vfd_text_color = VfdTextColor::Automatic;
        }
        "pop.popout" => {
            theme.active_skin_id = CompactString::const_new("com.nexus.console");
            theme.popout_opacity = 1.0;
            theme.popout_opaque_on_hover = true;
        }
        _ => return false,
    }
    true
}

/// Resets only the fields of `card_id` to their defaults. Pure: no live-server or
/// sensor-bridge side effects. Returns `false` for unknown or non-tunable ids.
pub fn reset_card(card_id: &str, t: &mut SettingsResetTarget<'_>) -> bool {
    match card_id {
        "style.color_theme" => {
            apply_curated_theme_preset(t.theme, t.color_wheel, CrystalGlassPreset::CrystalGlass);
        }
        "auto.quiet" => {
            let q = QuietHoursService::default();
            t.quiet_hours.enabled = q.enabled;
            t.quiet_hours.start_hhmm = q.start_hhmm;
            t.quiet_hours.end_hhmm = q.end_hhmm;
            t.autobalance.enabled = AutoBalanceService::default().enabled;
            t.idle_throttle.enabled = IdleThrottleService::default().enabled;
            *t.automation_auto_execute =
                crate::prefs::UserPreferences::default().automation_auto_execute;
        }
        "auto.alerts" => {
            let p = crate::prefs::UserPreferences::default();
            *t.alerts_cpu_thresh = p.alerts_cpu_threshold;
            *t.alerts_mem_thresh = p.alerts_mem_threshold;
            *t.alerts_temp_thresh = p.alerts_temp_threshold;
            *t.alerts_disk_thresh = p.alerts_disk_threshold;
            *t.alerts_webhook_buf = p
                .alerts_webhook_url
                .map(|u| u.to_string())
                .unwrap_or_default();
        }
        "rem.server" => {
            *t.remote_allow_cgnat = DEFAULT_REMOTE_ALLOW_CGNAT;
            *t.remote_advertise_bonjour = DEFAULT_REMOTE_ADVERTISE_BONJOUR;
        }
        "rem.sensors" => {
            let d = SensorAndAiSettings::with_defaults();
            t.sensor_ai.hwinfo_bridge_enabled = d.hwinfo_bridge_enabled;
            t.sensor_ai.lhm_bridge_enabled = d.lhm_bridge_enabled;
            t.sensor_ai.lhm_bridge_url = d.lhm_bridge_url;
        }
        "rem.ai" => {
            t.sensor_ai.ai_mcp_enabled = SensorAndAiSettings::with_defaults().ai_mcp_enabled;
        }
        other => return reset_theme_card(other, t.theme),
    }
    true
}

/// A "Reset to defaults" button for a card header: >= 24 px tall, 2 px focus ring.
pub fn card_reset_button(ui: &mut egui::Ui, accent: Color32) -> bool {
    let resp = ui
        .add(
            egui::Button::new(
                RichText::new("Reset to defaults").font(FontId::proportional(TEXT_CAPTION)),
            )
            .min_size(Vec2::new(0.0, RESET_BUTTON_MIN_H)),
        )
        .on_hover_text("Reset this card's settings to their default values");
    if resp.has_focus() {
        let ring = focus_ring_color(ui, accent, ui.visuals().panel_fill);
        draw_focus_ring_color(ui.painter(), resp.rect, 6.0, ring);
    }
    resp.clicked()
}

// ---------------------------------------------------------------------------
// View context
// ---------------------------------------------------------------------------

/// Everything the Settings view reads or edits. Replaces the old 27-argument signature.
pub struct SettingsViewCtx<'a> {
    pub active_tab: &'a mut SettingsTab,
    pub theme: &'a mut ThemeEngine,
    pub color_wheel: &'a mut ColorWheelState,
    pub saved_custom_presets: &'a mut Vec<ThemePresetMetadata>,
    pub preset_json_buf: &'a mut String,
    pub quiet_hours: &'a mut QuietHoursService,
    pub autobalance: &'a mut AutoBalanceService,
    pub idle_throttle: &'a mut IdleThrottleService,
    pub automation_auto_execute: &'a mut bool,
    pub alerts_cpu_thresh: &'a mut f64,
    pub alerts_mem_thresh: &'a mut f64,
    pub alerts_temp_thresh: &'a mut f64,
    pub alerts_disk_thresh: &'a mut f64,
    pub alerts_webhook_buf: &'a mut String,
    pub runtime_state: &'a AutomationRuntimeState,
    pub remote_server: &'a mut Option<RemoteServerHandle>,
    pub remote_allow_cgnat: &'a mut bool,
    pub remote_advertise_bonjour: &'a mut bool,
    pub sensor_ai: &'a mut SensorAndAiSettings,
    pub tokio_handle: &'a tokio::runtime::Handle,
    pub status_out: &'a mut String,
    pub replay_welcome: &'a mut bool,
    pub accent: Color32,
    /// Draws one Popout & Display card (`"pop.display"` or `"pop.popout"`).
    pub popout_display: &'a mut dyn FnMut(&mut egui::Ui, &mut ThemeEngine, &'static str),
    /// Draws one extra Automation card (`"auto.rules"` or `"auto.confirm"`).
    pub automation_extra: &'a mut dyn FnMut(&mut egui::Ui, &'static str),
    /// Draws the update controls inside the Updates card.
    pub updates: &'a mut dyn FnMut(&mut egui::Ui),
}

impl SettingsViewCtx<'_> {
    fn reset_target(&mut self) -> SettingsResetTarget<'_> {
        SettingsResetTarget {
            theme: self.theme,
            color_wheel: self.color_wheel,
            quiet_hours: self.quiet_hours,
            autobalance: self.autobalance,
            idle_throttle: self.idle_throttle,
            automation_auto_execute: self.automation_auto_execute,
            alerts_cpu_thresh: self.alerts_cpu_thresh,
            alerts_mem_thresh: self.alerts_mem_thresh,
            alerts_temp_thresh: self.alerts_temp_thresh,
            alerts_disk_thresh: self.alerts_disk_thresh,
            alerts_webhook_buf: self.alerts_webhook_buf,
            remote_allow_cgnat: self.remote_allow_cgnat,
            remote_advertise_bonjour: self.remote_advertise_bonjour,
            sensor_ai: self.sensor_ai,
        }
    }

    /// Resets one card and applies the live side effects. Returns dirty.
    fn reset_and_apply(&mut self, ui: &egui::Ui, card_id: &str) -> bool {
        if !reset_card(card_id, &mut self.reset_target()) {
            return false;
        }
        match card_id {
            "rem.server" => {
                if let Some(srv) = self.remote_server.as_mut() {
                    if let Ok(mut st) = srv.status.lock() {
                        st.allow_cgnat = *self.remote_allow_cgnat;
                    }
                    if let Err(err) = srv.set_bonjour_advertising(*self.remote_advertise_bonjour) {
                        *self.status_out = format!("Bonjour toggle failed: {err}");
                    }
                }
            }
            "rem.sensors" => apply_sensor_bridge(self.sensor_ai),
            _ => {}
        }
        ui.ctx().request_repaint();
        true
    }
}

fn apply_sensor_bridge(sensor_ai: &SensorAndAiSettings) {
    set_sensor_bridge_config(SensorBridgeConfig {
        hwinfo_enabled: sensor_ai.hwinfo_bridge_enabled,
        lhm_enabled: sensor_ai.lhm_bridge_enabled,
        lhm_url: sensor_ai.lhm_bridge_url.clone(),
    });
}

/// Contrast-safe tokens for `style` under the active theme, resolved fresh each call so a
/// style or theme change shows in the same frame.
fn resolve_tokens_for(theme: &ThemeEngine, style: UiStyle) -> ResolvedStyleTokens {
    let meta = theme.active_preset_metadata();
    let env = EnvFlags {
        dark_mode: meta.is_dark || theme.display_mode.forces_dark_appearance(),
        reduced_motion: crate::theme::os_prefers_reduced_motion(),
        reduced_transparency: theme.os_reduced_transparency,
        wallpaper_opacity_floor: (theme.luminance_analyzer.current_opacity_floor as f32)
            .clamp(0.0, 1.0),
        on_battery: crate::theme::os_on_battery_power(),
        window_focused: true,
    };
    resolve_surface_tokens(
        style,
        &meta,
        theme.display_mode,
        theme.display_saturation,
        env,
    )
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

/// Two-column searchable Liquid Settings view. Returns `true` when prefs changed.
pub fn draw_settings_view(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>) -> bool {
    let mut dirty = false;
    let ctx = ui.ctx().clone();
    let search_id = egui::Id::unique("nexus_settings_search_query");
    let mut query = ctx.data_mut(|d| d.get_temp::<String>(search_id).unwrap_or_default());

    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let spec = c.theme.ui_style.spec();
    let accent = c.accent;
    let full_h = ui.available_height().max(240.0);

    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(SETTINGS_LEFT_W, full_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(SETTINGS_LEFT_W);
                ui.label(
                    RichText::new("Settings")
                        .font(crate::theme::spacing::font_semibold(20.0))
                        .color(ui.visuals().strong_text_color()),
                );
                ui.add_space(SPACE_SM);
                draw_search_box(ui, &mut query, &tokens);
                ui.add_space(SPACE_SM);
                for tab in SettingsTab::ALL {
                    let active = query.trim().is_empty() && *c.active_tab == tab;
                    if draw_nav_row(ui, tab, active, spec, &tokens, accent).clicked() {
                        *c.active_tab = tab;
                        query.clear();
                    }
                    ui.add_space(2.0);
                }
            },
        );
        ui.add_space(SPACE_MD);
        let right_w = ui.available_width().max(200.0);
        ui.allocate_ui_with_layout(
            Vec2::new(right_w, full_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("settings_view_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(right_w - 8.0);
                        dirty |= draw_right_column(ui, c, &query);
                        ui.add_space(12.0);
                    });
            },
        );
    });

    ctx.data_mut(|d| d.insert_temp(search_id, query));
    dirty
}

fn draw_right_column(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, query: &str) -> bool {
    let mut dirty = false;
    let trimmed = query.trim();
    if !trimmed.is_empty() {
        let matches = matching_cards(trimmed);
        ui.label(
            RichText::new(format!("Search results for \"{trimmed}\""))
                .font(FontId::proportional(TEXT_SECTION))
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
        ui.add_space(SPACE_SM);
        if matches.is_empty() {
            ui.label(
                RichText::new("No settings match")
                    .font(FontId::proportional(TEXT_BODY))
                    .color(ui.visuals().weak_text_color()),
            );
            return false;
        }
        for tab in SettingsTab::ALL {
            let group: Vec<&SettingsCard> = matches
                .iter()
                .copied()
                .filter(|m| m.category == tab)
                .collect();
            if group.is_empty() {
                continue;
            }
            draw_category_heading(ui, tab);
            for card in group {
                dirty |= draw_card(ui, c, card);
                ui.add_space(SPACE_SM);
            }
        }
        return dirty;
    }

    let tab = *c.active_tab;
    draw_category_heading(ui, tab);
    for card in SETTINGS_CARDS.iter().filter(|card| card.category == tab) {
        dirty |= draw_card(ui, c, card);
        ui.add_space(SPACE_SM);
    }
    dirty
}

fn draw_category_heading(ui: &mut egui::Ui, tab: SettingsTab) {
    ui.label(
        RichText::new(tab.label())
            .font(FontId::proportional(TEXT_SECTION))
            .strong()
            .color(ui.visuals().strong_text_color()),
    );
    ui.add_space(SPACE_XS);
}

fn draw_search_box(ui: &mut egui::Ui, query: &mut String, tokens: &ResolvedStyleTokens) {
    ui.horizontal(|ui| {
        let clear_w = if query.is_empty() { 0.0 } else { 30.0 };
        let w = (ui.available_width() - clear_w).max(80.0);
        let resp = ui.add(
            egui::TextEdit::singleline(query)
                .desired_width(w)
                .hint_text("Search settings..."),
        );
        if resp.has_focus() {
            draw_focus_ring(ui.painter(), resp.rect, 6.0, tokens);
        }
        if !query.is_empty() {
            let clear = ui
                .add_sized(Vec2::splat(24.0), egui::Button::new("×"))
                .on_hover_text("Clear search");
            if clear.has_focus() {
                draw_focus_ring(ui.painter(), clear.rect, 6.0, tokens);
            }
            if clear.clicked() {
                query.clear();
            }
        }
    });
}

fn draw_nav_row(
    ui: &mut egui::Ui,
    tab: SettingsTab,
    active: bool,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    accent: Color32,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, SETTINGS_NAV_ROW_H), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, active, tab.label()));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active {
            draw_optical_row_highlight(painter, rect, spec, tokens, 2.0);
        } else if resp.hovered() {
            let hover = if ui.visuals().dark_mode {
                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 10)
            };
            painter.rect_filled(rect, CornerRadius::same(7), hover);
        }
        let fg = if active {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().text_color()
        };
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 18.0, rect.center().y),
            Vec2::splat(16.0),
        );
        draw_settings_icon(
            painter,
            icon_rect,
            tab.icon(),
            if active { accent } else { fg },
        );
        let font = if active {
            crate::theme::spacing::font_medium(13.5)
        } else {
            FontId::proportional(13.5)
        };
        painter.text(
            Pos2::new(rect.left() + 34.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            tab.label(),
            font,
            fg,
        );
        if resp.has_focus() {
            draw_focus_ring(painter, rect, spec.geometry.control_radius, tokens);
        }
    }
    resp
}

fn draw_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) -> bool {
    match card.id {
        "style.preview" => {
            draw_preview_card(ui, c);
            false
        }
        "style.ui_style" => draw_style_picker_card(ui, c, card),
        "style.color_theme" => draw_color_theme_card(ui, c, card),
        "style.instrument" => draw_instrument_card(ui, c, card),
        "style.studio" => draw_studio_card(ui, c),
        "style.welcome" => {
            draw_welcome_card(ui, c);
            false
        }
        "glass.preview" => {
            draw_glass_preview_card(ui, c, card);
            false
        }
        "glass.nexusglass" => draw_nexusglass_card(ui, c, card),
        "glass.effects" => draw_effects_card(ui, c, card),
        "pop.display" | "pop.popout" => {
            (c.popout_display)(ui, c.theme, card.id);
            false
        }
        "auto.quiet" => draw_quiet_card(ui, c, card),
        "auto.alerts" => draw_alerts_card(ui, c, card),
        "auto.rules" | "auto.confirm" => {
            (c.automation_extra)(ui, card.id);
            false
        }
        "rem.server" => draw_remote_server_card(ui, c, card),
        "rem.sensors" => draw_sensors_card(ui, c, card),
        "rem.ai" => draw_ai_card(ui, c, card),
        "rem.updates" => {
            draw_updates_card(ui, c);
            false
        }
        _ => false,
    }
}

/// `settings_item_row` without the (retired) search-jump highlight.
fn row(
    ui: &mut egui::Ui,
    icon: Option<SettingsIcon>,
    title: &str,
    subtitle: &str,
    accent: Color32,
    control: impl FnOnce(&mut egui::Ui),
) {
    settings_item_row(ui, icon, title, Some(subtitle), 0.0, false, accent, control);
}

// ---------------------------------------------------------------------------
// Style & Theme cards
// ---------------------------------------------------------------------------

fn draw_preview_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>) {
    let accent = c.accent;
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let spec = c.theme.ui_style.spec();
    let reduced = crate::theme::os_prefers_reduced_motion();
    let pid = egui::Id::unique("nexus_settings_preview_state");
    let (mut on, mut level) = ui
        .ctx()
        .data(|d| d.get_temp::<(bool, f32)>(pid))
        .unwrap_or((true, 0.6));
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Sparkles,
            "Live Widget Preview",
            "Sample controls drawn with the active style and theme. Preview values are not saved.",
            accent,
            |_| {},
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            kit_toggle(ui, &mut on, "Preview toggle", spec, &tokens, reduced);
            ui.scope(|ui| {
                ui.set_max_width(170.0);
                kit_slider(ui, &mut level, 0.0..=1.0, "", spec, &tokens, reduced);
            });

            // Status pill
            let font = FontId::proportional(TEXT_CAPTION);
            let galley = ui
                .painter()
                .layout_no_wrap("Online".to_string(), font, tokens.pill_fg);
            let pill_size = galley.size() + Vec2::new(16.0, 6.0);
            let (pill, _) = ui.allocate_exact_size(pill_size, Sense::hover());
            ui.painter()
                .rect_filled(pill, CornerRadius::same(255), tokens.pill_bg);
            ui.painter()
                .galley(pill.center() - galley.size() * 0.5, galley, tokens.pill_fg);

            // Meter
            let (meter, _) = ui.allocate_exact_size(Vec2::new(110.0, 10.0), Sense::hover());
            draw_styled_meter(ui.painter(), meter, level, spec, &tokens, tokens.accent);

            // Card chrome
            let (chrome, _) = ui.allocate_exact_size(Vec2::new(56.0, 34.0), Sense::hover());
            draw_styled_card_chrome(ui.painter(), chrome, spec, &tokens, false, false);

            // Focus ring swatch
            let (swatch, _) = ui.allocate_exact_size(Vec2::new(44.0, 26.0), Sense::hover());
            ui.painter()
                .rect_filled(swatch.shrink(3.0), CornerRadius::same(4), tokens.card_fill);
            draw_focus_ring(ui.painter(), swatch.shrink(3.0), 4.0, &tokens);
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(pid, (on, level)));
}

fn draw_style_card(
    ui: &mut egui::Ui,
    style: UiStyle,
    active: bool,
    size: Vec2,
    style_tokens: &ResolvedStyleTokens,
    theme_tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, style.display_name())
    });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let accent = theme_tokens.text_accent;
    {
        let painter = ui.painter();
        let fill = if resp.hovered() {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            ui.visuals().extreme_bg_color
        };
        let stroke = if active {
            Stroke::new(2.0, accent)
        } else {
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
        };
        painter.rect(
            rect,
            CornerRadius::same(8),
            fill,
            stroke,
            StrokeKind::Inside,
        );
    }
    let preview_h = (size.x * 0.42).clamp(36.0, 72.0);
    let preview = Rect::from_min_size(
        rect.min + Vec2::splat(6.0),
        Vec2::new((size.x - 12.0).max(1.0), preview_h),
    );
    draw_style_mini_preview(ui, preview, style, style_tokens);
    let painter = ui.painter_at(rect);
    painter.text(
        Pos2::new(rect.left() + 8.0, preview.bottom() + 6.0),
        egui::Align2::LEFT_TOP,
        style.display_name(),
        crate::theme::spacing::font_medium(12.5),
        ui.visuals().strong_text_color(),
    );
    let galley = painter.layout(
        style.tagline().to_string(),
        FontId::proportional(TEXT_CAPTION),
        ui.visuals().weak_text_color(),
        (size.x - 16.0).max(20.0),
    );
    painter.galley(
        Pos2::new(rect.left() + 8.0, preview.bottom() + 23.0),
        galley,
        ui.visuals().weak_text_color(),
    );
    if active {
        let dot = Pos2::new(rect.right() - 11.0, rect.top() + 11.0);
        painter.circle_filled(dot, 6.0, accent);
        painter.circle_stroke(dot, 6.0, Stroke::new(1.5, Color32::WHITE));
    }
    if resp.has_focus() {
        draw_focus_ring(ui.painter(), rect, 8.0, theme_tokens);
    }
    resp
}

fn draw_style_picker_card(
    ui: &mut egui::Ui,
    c: &mut SettingsViewCtx<'_>,
    card: &SettingsCard,
) -> bool {
    let accent = c.accent;
    let current = c.theme.ui_style;
    let theme_tokens = resolve_tokens_for(c.theme, current);
    let mut reset = false;
    let mut picked = None;
    {
        let theme: &ThemeEngine = c.theme;
        settings_group_card(ui, |ui| {
            settings_group_header(
                ui,
                SettingsIcon::Appearance,
                card.title,
                "Visual style family for every surface. Independent of the color theme.",
                accent,
                |ui| reset = card_reset_button(ui, accent),
            );
            let gap = 8.0;
            let card_w = ((ui.available_width() - 2.0 * gap) / 3.0).max(80.0);
            let preview_h = (card_w * 0.42).clamp(36.0, 72.0);
            let size = Vec2::new(card_w, preview_h + 62.0);
            for (group, styles) in STYLE_GROUPS {
                ui.add_space(SPACE_XS);
                ui.label(
                    RichText::new(group)
                        .font(FontId::proportional(TEXT_CAPTION))
                        .color(ui.visuals().weak_text_color()),
                );
                for chunk in styles.chunks(3) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &style in chunk {
                            let style_tokens = resolve_tokens_for(theme, style);
                            let resp = draw_style_card(
                                ui,
                                style,
                                style == current,
                                size,
                                &style_tokens,
                                &theme_tokens,
                            )
                            .on_hover_text(style.tagline());
                            if resp.clicked() {
                                picked = Some(style);
                            }
                        }
                    });
                    ui.add_space(gap * 0.5);
                }
            }
        });
    }
    let mut dirty = false;
    if let Some(style) = picked
        && apply_style_choice(c.theme, style)
    {
        ui.ctx().request_repaint();
        dirty = true;
    }
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_color_theme_card(
    ui: &mut egui::Ui,
    c: &mut SettingsViewCtx<'_>,
    card: &SettingsCard,
) -> bool {
    let accent = c.accent;
    let mut reset = false;
    let mut dirty = false;
    let theme = &mut *c.theme;
    let wheel = &mut *c.color_wheel;
    let selected_label = if let Some(custom) = &theme.custom_preset {
        format!("{} (Custom)", custom.name)
    } else {
        theme.glass_preset.metadata().name.to_string()
    };
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Appearance,
            card.title,
            &format!(
                "{} curated presets. Custom HSV and JSON themes live in the Theme Studio below.",
                CrystalGlassPreset::ALL.len()
            ),
            accent,
            |ui| reset = card_reset_button(ui, accent),
        );
        row(
            ui,
            Some(SettingsIcon::Appearance),
            "Color theme preset",
            "Select a built-in Crystal-Glass or KDE scheme.",
            accent,
            |ui| {
                egui::ComboBox::from_id_salt("settings_curated_presets_dropdown")
                    .width(230.0)
                    .selected_text(selected_label.as_str())
                    .show_ui(ui, |ui| {
                        for p in CrystalGlassPreset::ALL {
                            let meta = p.metadata();
                            let sw = srgb_to_color32(meta.accent_srgb);
                            let is_active =
                                theme.glass_preset == p && theme.custom_preset.is_none();
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 6.0, sw);
                                ui.painter().circle_stroke(
                                    r.center(),
                                    6.0,
                                    Stroke::new(1.0, ui.visuals().weak_text_color()),
                                );
                                if ui
                                    .selectable_label(
                                        is_active,
                                        format!("{} ({})", meta.name, meta.accent_hex),
                                    )
                                    .clicked()
                                {
                                    apply_curated_theme_preset(theme, wheel, p);
                                    dirty = true;
                                    ui.close();
                                }
                            });
                        }
                    });
            },
        );
    });
    if dirty {
        ui.ctx().request_repaint();
    }
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_instrument_card(
    ui: &mut egui::Ui,
    c: &mut SettingsViewCtx<'_>,
    card: &SettingsCard,
) -> bool {
    let accent = c.accent;
    let mut reset = false;
    let mut picked = None;
    let current = c.theme.instrument_style_override;
    let hint = instrument_auto_hint(c.theme.ui_style);
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Sliders,
            card.title,
            "Meter style for gauges and bars. Auto follows the active UI style.",
            accent,
            |ui| reset = card_reset_button(ui, accent),
        );
        ui.horizontal(|ui| {
            for o in [
                InstrumentStyleOverride::Auto,
                InstrumentStyleOverride::Modern,
                InstrumentStyleOverride::RetroVfd,
            ] {
                let resp = ui.add_sized(
                    Vec2::new(116.0, 26.0),
                    egui::Button::selectable(current == o, instrument_override_label(o)),
                );
                if resp.clicked() {
                    picked = Some(o);
                }
            }
        });
        ui.add_space(SPACE_XS);
        ui.label(
            RichText::new(hint)
                .font(FontId::proportional(TEXT_CAPTION))
                .color(ui.visuals().weak_text_color()),
        );
    });
    let mut dirty = false;
    if let Some(o) = picked
        && apply_instrument_override(c.theme, o)
    {
        dirty = true;
    }
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_studio_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>) -> bool {
    let accent = c.accent;
    let mut dirty = false;
    let studio_id = egui::Id::unique("nexus_settings_studio_open");
    let mut studio_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(studio_id))
        .unwrap_or(false);
    let theme = &mut *c.theme;
    let color_wheel = &mut *c.color_wheel;
    let saved_custom_presets = &mut *c.saved_custom_presets;
    let preset_json_buf = &mut *c.preset_json_buf;
    let status_out = &mut *c.status_out;
    settings_expander_card(
        ui,
        SettingsIcon::ThemeStudio,
        "Custom Theme Studio (HSV Wheel & JSON)",
        "Fine-tune accent and surface hues or import/export preset JSON.",
        &mut studio_open,
        accent,
        |ui| {
            if draw_hsv_color_wheel(
                ui,
                theme,
                color_wheel,
                saved_custom_presets,
                preset_json_buf,
                status_out,
                accent,
            ) {
                dirty = true;
            }
            ui.add_space(6.0);
            draw_hairline(ui);
            ui.add_space(6.0);
            ui.label(
                RichText::new("Advanced JSON Import / Export")
                    .font(FontId::proportional(TEXT_BODY))
                    .strong(),
            );
            ui.add_space(SPACE_XS);
            ui.horizontal(|ui| {
                if ui.button("Export Preset JSON").clicked()
                    && let Ok(j) = theme.export_active_preset_json()
                {
                    *preset_json_buf = j;
                    *status_out = "Exported active theme preset to JSON box.".to_string();
                }
                if ui.button("Import Custom Preset JSON").clicked() {
                    match theme.import_custom_preset_json(preset_json_buf) {
                        Ok(m) => {
                            color_wheel.sync_from_meta(&m);
                            *status_out = format!("Imported custom preset '{}'", m.name);
                            dirty = true;
                        }
                        Err(e) => {
                            *status_out = format!("Invalid preset JSON: {e}");
                        }
                    }
                }
            });
            ui.add_space(SPACE_XS);
            ui.add(
                egui::TextEdit::multiline(preset_json_buf)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
        },
    );
    ui.ctx().data_mut(|d| d.insert_temp(studio_id, studio_open));
    dirty
}

fn draw_welcome_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>) {
    let accent = c.accent;
    let replay_welcome = &mut *c.replay_welcome;
    settings_group_card(ui, |ui| {
        row(
            ui,
            Some(SettingsIcon::Sparkles),
            "Welcome Tour",
            "Walk through telemetry honesty, NexusGlass, everyday tools, and power-user opt-ins.",
            accent,
            |ui| {
                if ui.button("Replay Welcome Tour").clicked() {
                    *replay_welcome = true;
                }
            },
        );
    });
}

// ---------------------------------------------------------------------------
// Glass & Effects cards
// ---------------------------------------------------------------------------

/// Exact Precedence Rule #4 helper copy for opaque styles in `Settings -> Glass & Effects`.
pub fn opaque_style_inactive_copy(style: UiStyle) -> String {
    format!(
        "Inactive in {} (opaque surface style)",
        style.display_name()
    )
}

/// Resolved interactivity state for `Settings -> Glass & Effects` and its frosted Live Preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlassPreviewState {
    pub opaque_style: bool,
    pub reduced_transparency: bool,
    pub toggle_enabled: bool,
    pub sliders_enabled: bool,
    pub badge_label: &'static str,
    pub helper_copy: String,
}

/// Computes the glass card control state using Precedence Rule #4 and OS Reduced Transparency.
pub fn compute_glass_preview_state(
    style: UiStyle,
    nexusglass_enabled: bool,
    os_reduced_transparency: bool,
    backend_label: &'static str,
) -> GlassPreviewState {
    if style.is_opaque_style() {
        GlassPreviewState {
            opaque_style: true,
            reduced_transparency: os_reduced_transparency,
            toggle_enabled: false,
            sliders_enabled: false,
            badge_label: "Opaque (Style)",
            helper_copy: opaque_style_inactive_copy(style),
        }
    } else if os_reduced_transparency {
        GlassPreviewState {
            opaque_style: false,
            reduced_transparency: true,
            toggle_enabled: false,
            sliders_enabled: false,
            badge_label: "Reduced Transparency (Solid)",
            helper_copy: "Disabled because OS Reduce Transparency is active.".to_string(),
        }
    } else if nexusglass_enabled {
        GlassPreviewState {
            opaque_style: false,
            reduced_transparency: false,
            toggle_enabled: true,
            sliders_enabled: true,
            badge_label: backend_label,
            helper_copy:
                "Opt-in translucent window glass with live edge refraction and surface tint."
                    .to_string(),
        }
    } else {
        GlassPreviewState {
            opaque_style: false,
            reduced_transparency: false,
            toggle_enabled: true,
            sliders_enabled: false,
            badge_label: "Standard (Solid)",
            helper_copy:
                "Opt-in translucent window glass with live edge refraction and surface tint."
                    .to_string(),
        }
    }
}

/// Optical parameters consumed by the static frosted `Live Preview` card (all `0..=100`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlassOpticalPreviewParams {
    pub frost: u8,
    pub tint: u8,
    pub refraction: u8,
    pub saturation: u8,
    pub surface_wash: u8,
}

impl GlassOpticalPreviewParams {
    pub fn from_theme(theme: &ThemeEngine) -> Self {
        Self {
            frost: theme.nexusglass_frost,
            tint: theme.nexusglass_tint,
            refraction: theme.nexusglass_refraction,
            saturation: theme.nexusglass_saturation,
            surface_wash: theme.nexusglass_surface_wash,
        }
    }
}

fn adjust_color_saturation(color: Color32, sat_mult: f32) -> Color32 {
    let r = f32::from(color.r()) / 255.0;
    let g = f32::from(color.g()) / 255.0;
    let b = f32::from(color.b()) / 255.0;
    let (h, s, v) = crate::theme::rgb_to_hsv(r, g, b);
    let out = crate::theme::hsv_to_rgb(h, (s * sat_mult).clamp(0.0, 1.0), v);
    Color32::from_rgba_unmultiplied(
        (out[0] * 255.0).round().clamp(0.0, 255.0) as u8,
        (out[1] * 255.0).round().clamp(0.0, 255.0) as u8,
        (out[2] * 255.0).round().clamp(0.0, 255.0) as u8,
        color.a(),
    )
}

fn with_alpha_f32(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn clamp_to_rounded_rect(p: Pos2, rect: Rect, r: f32) -> Pos2 {
    let r = r.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    let inner = rect.shrink(r);
    let cx = p.x.clamp(inner.left(), inner.right());
    let cy = p.y.clamp(inner.top(), inner.bottom());
    let dx = p.x - cx;
    let dy = p.y - cy;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist <= r || dist <= f32::EPSILON {
        p
    } else {
        let s = r / dist;
        Pos2::new(cx + dx * s, cy + dy * s)
    }
}

fn inside_rounded_rect(p: Pos2, rect: Rect, r: f32) -> bool {
    if !rect.contains(p) {
        return false;
    }
    let r = r.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    let inner = rect.shrink(r);
    let cx = p.x.clamp(inner.left(), inner.right());
    let cy = p.y.clamp(inner.top(), inner.bottom());
    let dx = p.x - cx;
    let dy = p.y - cy;
    dx * dx + dy * dy <= r * r + 0.25
}

fn paint_rounded_corner_masks(painter: &egui::Painter, rect: Rect, r: f32, fill: Color32) {
    let r = r.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    if r <= 0.5 {
        return;
    }
    let segs = 12_usize;
    let corners = [
        (
            rect.left_top(),
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            1.5 * std::f32::consts::PI,
        ),
        (
            rect.right_top(),
            Pos2::new(rect.right() - r, rect.top() + r),
            1.5 * std::f32::consts::PI,
            2.0 * std::f32::consts::PI,
        ),
        (
            rect.right_bottom(),
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            0.5 * std::f32::consts::PI,
        ),
        (
            rect.left_bottom(),
            Pos2::new(rect.left() + r, rect.bottom() - r),
            0.5 * std::f32::consts::PI,
            std::f32::consts::PI,
        ),
    ];
    for (corner, center, a0, a1) in corners {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner, fill);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let a = a0 + (a1 - a0) * t;
            mesh.colored_vertex(
                Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r),
                fill,
            );
        }
        for i in 0..segs as u32 {
            mesh.add_triangle(0, i + 1, i + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn paint_rounded_gradient_mesh(
    painter: &egui::Painter,
    rect: Rect,
    r: f32,
    c_tl: Color32,
    c_tr: Color32,
    c_bl: Color32,
    c_br: Color32,
) {
    let sample = |u: f32, v: f32| -> Color32 {
        let ch = |tl: u8, tr: u8, bl: u8, br: u8| -> u8 {
            let top = f32::from(tl) + (f32::from(tr) - f32::from(tl)) * u;
            let bot = f32::from(bl) + (f32::from(br) - f32::from(bl)) * u;
            (top + (bot - top) * v).round().clamp(0.0, 255.0) as u8
        };
        Color32::from_rgba_unmultiplied(
            ch(c_tl.r(), c_tr.r(), c_bl.r(), c_br.r()),
            ch(c_tl.g(), c_tr.g(), c_bl.g(), c_br.g()),
            ch(c_tl.b(), c_tr.b(), c_bl.b(), c_br.b()),
            ch(c_tl.a(), c_tr.a(), c_bl.a(), c_br.a()),
        )
    };
    let r = r.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), sample(0.5, 0.5));
    let perimeter_segs = 12_usize;
    let corners = [
        (
            Pos2::new(rect.right() - r, rect.top() + r),
            1.5 * std::f32::consts::PI,
            2.0 * std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.right() - r, rect.bottom() - r),
            0.0,
            0.5 * std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.left() + r, rect.bottom() - r),
            0.5 * std::f32::consts::PI,
            std::f32::consts::PI,
        ),
        (
            Pos2::new(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            1.5 * std::f32::consts::PI,
        ),
    ];
    let mut ring = Vec::with_capacity((perimeter_segs + 1) * 4);
    for (c, a0, a1) in corners {
        for i in 0..=perimeter_segs {
            let t = i as f32 / perimeter_segs as f32;
            let a = a0 + (a1 - a0) * t;
            ring.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
        }
    }
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    for &pt in &ring {
        let u = ((pt.x - rect.left()) / w).clamp(0.0, 1.0);
        let v = ((pt.y - rect.top()) / h).clamp(0.0, 1.0);
        mesh.colored_vertex(pt, sample(u, v));
    }
    let n = ring.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        mesh.add_triangle(0, i + 1, next + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[allow(clippy::too_many_arguments)]
fn paint_clamped_orb(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    color: Color32,
    base_a: f32,
    clip_rect: Rect,
    clip_r: f32,
    blurred: bool,
    frost_t: f32,
) {
    let steps = 10_usize;
    let segs = 28_usize;
    for step in (1..=steps).rev() {
        let frac = step as f32 / steps as f32;
        let ring_r = radius * frac;
        let falloff = (1.0 - frac).powi(2) * 0.85 + 0.08;
        let alpha = base_a * falloff * 0.28 * if blurred { 1.0 - frost_t * 0.22 } else { 1.0 };
        let fill = with_alpha_f32(color, alpha);
        if clip_r <= 0.5 {
            painter.circle_filled(center, ring_r, fill);
        } else {
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(clamp_to_rounded_rect(center, clip_rect, clip_r), fill);
            for i in 0..segs {
                let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
                let p = Pos2::new(center.x + a.cos() * ring_r, center.y + a.sin() * ring_r);
                mesh.colored_vertex(clamp_to_rounded_rect(p, clip_rect, clip_r), fill);
            }
            for i in 0..segs as u32 {
                let next = (i + 1) % (segs as u32);
                mesh.add_triangle(0, i + 1, next + 1);
            }
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}

fn paint_rounded_wave_stroke(
    painter: &egui::Painter,
    pts: &[Pos2],
    stroke: Stroke,
    clip_rect: Rect,
    clip_r: f32,
) {
    if clip_r <= 0.5 {
        painter.add(egui::Shape::line(pts.to_vec(), stroke));
        return;
    }
    let inset = (stroke.width * 0.45).min(clip_rect.width().min(clip_rect.height()) * 0.25);
    let safe_rect = clip_rect.shrink(inset);
    let safe_r = (clip_r - inset).max(0.0);
    let mut run = Vec::new();
    for &p in pts {
        if inside_rounded_rect(p, safe_rect, safe_r) {
            run.push(p);
        } else if run.len() >= 2 {
            painter.add(egui::Shape::line(std::mem::take(&mut run), stroke));
        } else {
            run.clear();
        }
    }
    if run.len() >= 2 {
        painter.add(egui::Shape::line(run, stroke));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_preview_backdrop(
    painter: &egui::Painter,
    rect: Rect,
    mesh_rect: Rect,
    mesh_r: f32,
    is_dark: bool,
    sat_mult: f32,
    frost_t: f32,
    warp_y: f32,
    blurred: bool,
) {
    let c_tl = adjust_color_saturation(
        if is_dark {
            Color32::from_rgb(10, 22, 52)
        } else {
            Color32::from_rgb(206, 228, 252)
        },
        sat_mult,
    );
    let c_tr = adjust_color_saturation(
        if is_dark {
            Color32::from_rgb(22, 52, 108)
        } else {
            Color32::from_rgb(174, 212, 250)
        },
        sat_mult,
    );
    let c_bl = adjust_color_saturation(
        if is_dark {
            Color32::from_rgb(14, 18, 42)
        } else {
            Color32::from_rgb(224, 232, 252)
        },
        sat_mult,
    );
    let c_br = adjust_color_saturation(
        if is_dark {
            Color32::from_rgb(38, 28, 86)
        } else {
            Color32::from_rgb(198, 206, 248)
        },
        sat_mult,
    );

    if mesh_r > 0.5 {
        paint_rounded_gradient_mesh(painter, mesh_rect, mesh_r, c_tl, c_tr, c_bl, c_br);
    } else {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(mesh_rect.left_top(), c_tl);
        mesh.colored_vertex(mesh_rect.right_top(), c_tr);
        mesh.colored_vertex(mesh_rect.left_bottom(), c_bl);
        mesh.colored_vertex(mesh_rect.right_bottom(), c_br);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        painter.add(egui::Shape::mesh(mesh));
    }

    // Three static soft glowing orbs rendered with smooth 10-step radial falloff (0 textures).
    let blur_spread = if blurred { 1.0 + frost_t * 0.65 } else { 1.0 };
    let orbs = [
        (
            Pos2::new(
                rect.left() + rect.width() * 0.24,
                rect.top() + rect.height() * 0.34,
            ),
            rect.height() * 0.60 * blur_spread,
            adjust_color_saturation(Color32::from_rgb(56, 189, 248), sat_mult),
            if is_dark { 0.42 } else { 0.46 },
        ),
        (
            Pos2::new(
                rect.left() + rect.width() * 0.54,
                rect.top() + rect.height() * 0.70,
            ),
            rect.height() * 0.66 * blur_spread,
            adjust_color_saturation(Color32::from_rgb(37, 99, 235), sat_mult),
            if is_dark { 0.48 } else { 0.40 },
        ),
        (
            Pos2::new(
                rect.left() + rect.width() * 0.80,
                rect.top() + rect.height() * 0.30,
            ),
            rect.height() * 0.56 * blur_spread,
            adjust_color_saturation(Color32::from_rgb(139, 92, 246), sat_mult),
            if is_dark { 0.36 } else { 0.34 },
        ),
    ];
    for (center, radius, color, base_a) in orbs {
        paint_clamped_orb(
            painter, center, radius, color, base_a, mesh_rect, mesh_r, blurred, frost_t,
        );
    }

    // Three static layered sinusoidal silk ribbons.
    let samples = 64_usize;
    let waves: [(f32, f32, f32, Color32, f32); 3] = [
        (
            0.34,
            0.18,
            0.0,
            adjust_color_saturation(Color32::from_rgb(56, 189, 248), sat_mult),
            12.0,
        ),
        (
            0.56,
            0.22,
            1.4,
            adjust_color_saturation(Color32::from_rgb(96, 165, 250), sat_mult),
            10.0,
        ),
        (
            0.70,
            0.16,
            2.9,
            adjust_color_saturation(Color32::from_rgb(167, 139, 250), sat_mult),
            9.0,
        ),
    ];
    let width_boost = if blurred { frost_t * 20.0 } else { 0.0 };
    for (y_frac, amp_frac, phase, col, base_w) in waves {
        let mut pts = Vec::with_capacity(samples + 1);
        for i in 0..=samples {
            let t = i as f32 / samples as f32;
            let x = rect.left() + rect.width() * t;
            let edge_weight = (t * 2.0 - 1.0).powi(2);
            let lens_shift = if blurred {
                warp_y * edge_weight * if phase < 1.5 { -1.0 } else { 1.0 }
            } else {
                0.0
            };
            let y = rect.top()
                + rect.height() * (y_frac + amp_frac * (t * std::f32::consts::TAU + phase).sin())
                + lens_shift;
            pts.push(Pos2::new(x, y));
        }
        let glow_alpha = if blurred { 0.18 - frost_t * 0.04 } else { 0.18 };
        let core_alpha = if blurred { 0.68 - frost_t * 0.36 } else { 0.72 };
        paint_rounded_wave_stroke(
            painter,
            &pts,
            Stroke::new(base_w + 10.0 + width_boost, with_alpha_f32(col, glow_alpha)),
            mesh_rect,
            mesh_r,
        );
        paint_rounded_wave_stroke(
            painter,
            &pts,
            Stroke::new(
                base_w * 0.42 + width_boost * 0.45,
                with_alpha_f32(col, core_alpha),
            ),
            mesh_rect,
            mesh_r,
        );
    }
}

/// Paints the static frosted `Live Preview` glass card over layered waves/orbs.
/// Uses pure `egui::Shape` primitives with zero texture allocation and zero repaint requests.
pub fn paint_glass_live_preview(
    painter: &egui::Painter,
    canvas: Rect,
    state: &GlassPreviewState,
    params: GlassOpticalPreviewParams,
    tokens: &ResolvedStyleTokens,
    accent: Color32,
    is_dark: bool,
) {
    paint_glass_live_preview_on(
        painter,
        canvas,
        state,
        params,
        tokens,
        accent,
        is_dark,
        tokens.card_fill,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_glass_live_preview_on(
    painter: &egui::Painter,
    canvas: Rect,
    state: &GlassPreviewState,
    params: GlassOpticalPreviewParams,
    tokens: &ResolvedStyleTokens,
    accent: Color32,
    is_dark: bool,
    outer_mask_fill: Color32,
) {
    if !canvas.is_positive() {
        return;
    }
    let frost_t = f32::from(params.frost) / 100.0;
    let tint_t = f32::from(params.tint) / 100.0;
    let refraction_t = f32::from(params.refraction) / 100.0;
    let sat_mult = f32::from(params.saturation) / 50.0;
    let (_, wash_frac) = crate::theme::glass_washes(is_dark, params.surface_wash);
    let active_glass = state.sliders_enabled;

    let canvas_r = 12.0_f32;
    let canvas_cr = CornerRadius::same(canvas_r as u8);
    let clipped_canvas = painter.with_clip_rect(canvas);
    paint_preview_backdrop(
        &clipped_canvas,
        canvas,
        canvas,
        canvas_r,
        is_dark,
        1.0,
        0.0,
        0.0,
        false,
    );
    paint_rounded_corner_masks(&clipped_canvas, canvas, canvas_r, outer_mask_fill);
    painter.rect_stroke(
        canvas,
        canvas_cr,
        Stroke::new(1.0, with_alpha_f32(tokens.border, 0.72)),
        StrokeKind::Inside,
    );

    // Centered sample frosted card inside the wave backdrop.
    let card_w = (canvas.width() * 0.78).clamp(240.0_f32.min(canvas.width() - 24.0), 480.0);
    let card_h = (canvas.height() * 0.58).clamp(70.0, 86.0);
    let card_rect = Rect::from_center_size(canvas.center(), Vec2::new(card_w, card_h));
    let card_r = 18.0_f32.min(card_h * 0.5);
    let card_cr = CornerRadius::same(card_r.round() as u8);

    // Soft layered elevation shadow below the card.
    let shadow_alpha = if is_dark { 0.34 } else { 0.16 };
    painter.rect_filled(
        card_rect.translate(Vec2::new(0.0, 6.0)).expand(2.0),
        card_cr,
        with_alpha_f32(Color32::BLACK, shadow_alpha * 0.45),
    );
    painter.rect_filled(
        card_rect.translate(Vec2::new(0.0, 2.5)),
        card_cr,
        with_alpha_f32(Color32::BLACK, shadow_alpha * 0.55),
    );

    if active_glass {
        let card_painter = painter.with_clip_rect(card_rect);
        // Frosted, saturated, and edge-refracted copy strictly bounded to the rounded card.
        paint_preview_backdrop(
            &card_painter,
            canvas,
            card_rect,
            card_r,
            is_dark,
            sat_mult,
            frost_t,
            refraction_t * 14.0,
            true,
        );
        // Frost diffusion veil.
        let frost_veil = if is_dark {
            Color32::from_rgb(208, 224, 248)
        } else {
            Color32::WHITE
        };
        card_painter.rect_filled(
            card_rect,
            card_cr,
            with_alpha_f32(frost_veil, 0.06 + frost_t * 0.34),
        );
        // Theme tint veil.
        card_painter.rect_filled(card_rect, card_cr, with_alpha_f32(accent, tint_t * 0.40));
        // Panel surface wash veil matching `glass_washes`.
        let wash_base = if is_dark {
            tokens.shell_window_fill
        } else {
            Color32::from_rgb(246, 250, 255)
        };
        let wash_overlay = (wash_frac * 0.62).clamp(0.04, 0.64);
        card_painter.rect_filled(card_rect, card_cr, with_alpha_f32(wash_base, wash_overlay));
        // Dual chromatic edge-refraction highlights near top-left and bottom-right bevels.
        if refraction_t > 0.01 {
            card_painter.line_segment(
                [
                    Pos2::new(card_rect.left() + card_r, card_rect.top() + 2.0),
                    Pos2::new(card_rect.right() - card_r, card_rect.top() + 2.0),
                ],
                Stroke::new(
                    1.5 + refraction_t * 1.2,
                    with_alpha_f32(Color32::from_rgb(125, 211, 252), 0.14 + refraction_t * 0.44),
                ),
            );
            card_painter.line_segment(
                [
                    Pos2::new(card_rect.left() + card_r, card_rect.bottom() - 2.0),
                    Pos2::new(card_rect.right() - card_r, card_rect.bottom() - 2.0),
                ],
                Stroke::new(
                    1.2 + refraction_t * 1.0,
                    with_alpha_f32(Color32::from_rgb(196, 181, 253), 0.10 + refraction_t * 0.36),
                ),
            );
        }
        // Outer specular glass rim (-135 deg catchlight).
        painter.rect_stroke(
            card_rect,
            card_cr,
            Stroke::new(
                1.2,
                with_alpha_f32(Color32::WHITE, 0.24 + refraction_t * 0.42),
            ),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_filled(card_rect, card_cr, tokens.card_fill);
        painter.rect_stroke(
            card_rect,
            card_cr,
            Stroke::new(1.0, tokens.border),
            StrokeKind::Inside,
        );
    }

    // Crisp foreground contrast on the sample telemetry row.
    let fg_primary = if active_glass {
        if is_dark {
            Color32::from_rgb(245, 249, 255)
        } else {
            Color32::from_rgb(15, 23, 42)
        }
    } else {
        tokens.text_primary
    };
    let fg_secondary = if active_glass {
        if is_dark {
            Color32::from_rgb(214, 224, 238)
        } else {
            Color32::from_rgb(51, 65, 85)
        }
    } else {
        tokens.text_secondary
    };

    let inner = card_rect.shrink2(Vec2::new(18.0, 12.0));
    let cy = inner.center().y;

    // Pulse waveform icon on the left.
    let pulse_x = inner.left() + 4.0;
    let pulse_pts = [
        Pos2::new(pulse_x, cy),
        Pos2::new(pulse_x + 5.0, cy),
        Pos2::new(pulse_x + 8.0, cy - 8.0),
        Pos2::new(pulse_x + 12.0, cy + 7.0),
        Pos2::new(pulse_x + 15.0, cy - 4.0),
        Pos2::new(pulse_x + 18.0, cy),
        Pos2::new(pulse_x + 22.0, cy),
    ];
    painter.add(egui::Shape::line(
        pulse_pts.to_vec(),
        Stroke::new(1.8, fg_primary),
    ));

    // Toggle capsule indicator on the right.
    let cap_size = Vec2::new(36.0, 20.0);
    let cap_rect =
        Rect::from_center_size(Pos2::new(inner.right() - cap_size.x * 0.5, cy), cap_size);
    let cap_fill = if active_glass {
        accent
    } else {
        with_alpha_f32(tokens.border, 0.72)
    };
    painter.rect_filled(cap_rect, CornerRadius::same(10), cap_fill);
    let knob_x = if active_glass {
        cap_rect.right() - 10.0
    } else {
        cap_rect.left() + 10.0
    };
    let knob_fill = if active_glass {
        crate::liquid::toggle_thumb_fill(cap_fill)
    } else {
        Color32::WHITE
    };
    let knob_stroke = crate::liquid::toggle_thumb_stroke(knob_fill);
    painter.circle_filled(Pos2::new(knob_x, cy), 7.5, knob_fill);
    painter.circle_stroke(Pos2::new(knob_x, cy), 7.5, knob_stroke);

    // Two clean non-overlapping rows in the middle column:
    // top row: "CPU" + "24%" pill + progress meter bar
    // bottom row: "14.2 W · 48 °C · Live sample telemetry" (or Precedence Rule #4 helper copy)
    let title_x = pulse_x + 32.0;
    let mid_right = cap_rect.left() - 16.0;
    let top_y = inner.top() + inner.height() * 0.30;
    let bot_y = inner.top() + inner.height() * 0.76;

    let title_galley = painter.layout_no_wrap(
        "CPU".to_string(),
        crate::theme::spacing::font_semibold(16.0),
        fg_primary,
    );
    let title_w = title_galley.size().x;
    painter.galley(
        Pos2::new(title_x, top_y - title_galley.size().y * 0.5),
        title_galley,
        fg_primary,
    );

    let pill_left = title_x + title_w + 10.0;
    if mid_right - pill_left >= 44.0 {
        let pill_galley = painter.layout_no_wrap(
            "24%".to_string(),
            FontId::monospace(TEXT_CAPTION),
            tokens.pill_fg,
        );
        let pill_sz = pill_galley.size() + Vec2::new(14.0, 5.0);
        let pill_rect = Rect::from_min_size(Pos2::new(pill_left, top_y - pill_sz.y * 0.5), pill_sz);
        painter.rect_filled(pill_rect, CornerRadius::same(255), tokens.pill_bg);
        painter.galley(
            pill_rect.center() - pill_galley.size() * 0.5,
            pill_galley,
            tokens.pill_fg,
        );
        let meter_left = pill_rect.right() + 10.0;
        let meter_w = mid_right - meter_left;
        if meter_w >= 40.0 {
            let meter_rect =
                Rect::from_min_size(Pos2::new(meter_left, top_y - 3.5), Vec2::new(meter_w, 7.0));
            painter.rect_filled(
                meter_rect,
                CornerRadius::same(4),
                with_alpha_f32(fg_secondary, 0.24),
            );
            let fill_rect = Rect::from_min_size(
                meter_rect.min,
                Vec2::new(meter_w * 0.24, meter_rect.height()),
            );
            painter.rect_filled(fill_rect, CornerRadius::same(4), accent);
        }
    }

    if mid_right - title_x >= 120.0 {
        let sub_text = if state.opaque_style || state.reduced_transparency {
            state.helper_copy.clone()
        } else {
            "14.2 W · 48 °C · Live sample telemetry".to_string()
        };
        let sub_galley =
            painter.layout_no_wrap(sub_text, FontId::monospace(TEXT_CAPTION), fg_secondary);
        let max_sub_rect = Rect::from_min_max(
            Pos2::new(title_x, bot_y - 10.0),
            Pos2::new(mid_right, inner.bottom() + 2.0),
        );
        painter.with_clip_rect(max_sub_rect).galley(
            Pos2::new(title_x, bot_y - sub_galley.size().y * 0.5),
            sub_galley,
            fg_secondary,
        );
    }
}

fn draw_glass_preview_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) {
    let accent = c.accent;
    let theme = &*c.theme;
    let tokens = resolve_tokens_for(theme, theme.ui_style);
    let state = compute_glass_preview_state(
        theme.ui_style,
        theme.nexusglass_enabled,
        theme.os_reduced_transparency,
        theme.glass_backend.label(),
    );
    let params = GlassOpticalPreviewParams::from_theme(theme);
    let is_dark =
        theme.active_preset_metadata().is_dark || theme.display_mode.forces_dark_appearance();
    let outer_mask_fill = ui.visuals().extreme_bg_color;
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Sparkles,
            card.title,
            "Static optical preview rendered without continuous redraws. Tune sliders below to update live.",
            accent,
            |ui| {
                let badge_col = if state.sliders_enabled {
                    hig_blue(ui)
                } else {
                    hig_gray(ui)
                };
                hig_status_pill(ui, state.badge_label, badge_col);
            },
        );
        ui.add_space(SPACE_XS);
        let canvas_w = ui.available_width().max(240.0);
        let (canvas_rect, _) = ui.allocate_exact_size(Vec2::new(canvas_w, 148.0), Sense::hover());
        if ui.is_rect_visible(canvas_rect) {
            paint_glass_live_preview_on(
                ui.painter(),
                canvas_rect,
                &state,
                params,
                &tokens,
                accent,
                is_dark,
                outer_mask_fill,
            );
        }
    });
}

fn draw_nexusglass_card(
    ui: &mut egui::Ui,
    c: &mut SettingsViewCtx<'_>,
    card: &SettingsCard,
) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let state = compute_glass_preview_state(
        c.theme.ui_style,
        c.theme.nexusglass_enabled,
        c.theme.os_reduced_transparency,
        c.theme.glass_backend.label(),
    );
    let mut reset = false;
    let mut dirty = false;
    let theme = &mut *c.theme;
    settings_group_card(ui, |ui| {
        let header_sub = if state.opaque_style {
            state.helper_copy.as_str()
        } else {
            "Live optical window backdrop. Changes apply immediately."
        };
        settings_group_header(
            ui,
            SettingsIcon::Sparkles,
            card.title,
            header_sub,
            accent,
            |ui| {
                reset = card_reset_button(ui, accent);
                ui.add_space(SPACE_XS);
                let badge_col = if state.sliders_enabled {
                    hig_blue(ui)
                } else {
                    hig_gray(ui)
                };
                hig_status_pill(ui, state.badge_label, badge_col);
            },
        );

        row(
            ui,
            Some(SettingsIcon::Sparkles),
            "NexusGlass Backdrop",
            &state.helper_copy,
            accent,
            |ui| {
                ui.add_enabled_ui(state.toggle_enabled, |ui| {
                    if kit_toggle(
                        ui,
                        &mut theme.nexusglass_enabled,
                        "NexusGlass Backdrop",
                        spec,
                        &tokens,
                        reduced,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                });
            },
        );

        ui.add_enabled_ui(state.sliders_enabled, |ui| {
            for (title, sub, value) in [
                (
                    "Frost",
                    "How much the backdrop behind the window blurs.",
                    &mut theme.nexusglass_frost,
                ),
                (
                    "Tint",
                    "Theme tint strength and dark dimming over the glass.",
                    &mut theme.nexusglass_tint,
                ),
                (
                    "Edge refraction",
                    "How strongly the curved window edges bend the backdrop.",
                    &mut theme.nexusglass_refraction,
                ),
                (
                    "Color saturation",
                    "Richness of colors seen through the glass.",
                    &mut theme.nexusglass_saturation,
                ),
                (
                    "Surface wash",
                    "Veil opacity of Nexus panels and cards over the glass.",
                    &mut theme.nexusglass_surface_wash,
                ),
            ] {
                draw_hairline(ui);
                row(ui, None, title, sub, accent, |ui| {
                    if kit_slider(ui, value, 0..=100, "%", spec, &tokens, reduced).changed() {
                        dirty = true;
                    }
                });
            }

            draw_hairline(ui);
            row(
                ui,
                Some(SettingsIcon::Clock),
                "Freeze glass while not in front",
                "Hold the last backdrop frame when the window is in the background.",
                accent,
                |ui| {
                    if kit_toggle(
                        ui,
                        &mut theme.nexusglass_freeze_behind,
                        "Freeze glass while not in front",
                        spec,
                        &tokens,
                        reduced,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                },
            );
        });
    });
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_effects_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let mut reset = false;
    let mut dirty = false;
    let theme = &mut *c.theme;
    settings_group_card(ui, |ui| {
        let lum = theme.luminance_analyzer.current_luminance;
        let floor = theme.luminance_analyzer.current_opacity_floor;
        settings_group_header(
            ui,
            SettingsIcon::Bloom,
            card.title,
            &format!("Wallpaper luminance {lum:.3} · Adaptive glass floor {floor:.2}"),
            accent,
            |ui| reset = card_reset_button(ui, accent),
        );

        row(
            ui,
            Some(SettingsIcon::Bloom),
            "Visual Bloom (VFD Phosphor & Trace Glow)",
            "Phosphor glow on VFD meters and trace highlights.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    &mut theme.visual_bloom,
                    "Visual Bloom (VFD Phosphor & Trace Glow)",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );

        if theme.visual_bloom {
            draw_hairline(ui);
            row(
                ui,
                Some(SettingsIcon::Sliders),
                "Bloom Level",
                "Intensity of phosphor and trace bloom (1 to 11).",
                accent,
                |ui| {
                    if kit_slider(
                        ui,
                        &mut theme.visual_bloom_level,
                        1..=11,
                        "",
                        spec,
                        &tokens,
                        reduced,
                    )
                    .changed()
                    {
                        dirty = true;
                    }
                },
            );
        }

        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Saturation),
            "Display Saturation",
            "Global color saturation multiplier across the interface.",
            accent,
            |ui| {
                if kit_slider(
                    ui,
                    &mut theme.display_saturation,
                    0.0..=1.5,
                    "",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );

        for (icon, title, sub, value) in [
            (
                SettingsIcon::Curve,
                "Smooth Graph Curves (Cubic Bezier)",
                "Render telemetry charts with cubic Bezier curves.",
                &mut theme.smooth_graph_curves,
            ),
            (
                SettingsIcon::Speed,
                "High-Frequency Visuals (60 Hz Frame Pacing)",
                "Smooth 60 Hz meter ballistics and animations.",
                &mut theme.high_frequency_visuals,
            ),
            (
                SettingsIcon::Curve,
                "Smooth 60 Hz graph scrolling",
                "Continuously animates time-series graphs between 1 Hz updates (off by default to save CPU).",
                &mut theme.smooth_graph_scrolling,
            ),
        ] {
            draw_hairline(ui);
            row(ui, Some(icon), title, sub, accent, |ui| {
                if kit_toggle(ui, value, title, spec, &tokens, reduced).changed() {
                    dirty = true;
                }
            });
        }

        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Density),
            "Density",
            "Spacing of cards, tables and page margins. Text sizes do not change.",
            accent,
            |ui| {
                for d in Density::ALL {
                    if ui.selectable_label(theme.density == d, d.label()).clicked()
                        && theme.density != d
                    {
                        theme.density = d;
                        dirty = true;
                    }
                }
            },
        );
    });
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

// ---------------------------------------------------------------------------
// Automation & Alerts cards
// ---------------------------------------------------------------------------

fn draw_quiet_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let mut reset = false;
    let mut dirty = false;
    let quiet_hours = &mut *c.quiet_hours;
    let autobalance = &mut *c.autobalance;
    let idle_throttle = &mut *c.idle_throttle;
    let automation_auto_execute = &mut *c.automation_auto_execute;
    let runtime_state = c.runtime_state;
    settings_group_card(ui, |ui| {
        let quiet_active = quiet_hours.is_active();
        settings_group_header(
            ui,
            SettingsIcon::Clock,
            card.title,
            "Control automatic background throttling and notification suppression windows.",
            accent,
            |ui| {
                reset = card_reset_button(ui, accent);
                ui.add_space(SPACE_XS);
                if quiet_active {
                    hig_status_pill(ui, "Quiet Active", hig_blue(ui));
                } else {
                    hig_status_pill(ui, "Inactive", hig_gray(ui));
                }
            },
        );
        row(
            ui,
            Some(SettingsIcon::Clock),
            "Quiet Hours Window",
            "Suppress non-critical alerts during configured hours.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    &mut quiet_hours.enabled,
                    "Quiet Hours Window",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );
        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Clock),
            "Window (Start / End HH:MM)",
            "24-hour local time window for Quiet Hours.",
            accent,
            |ui| {
                let mut s = quiet_hours.start_hhmm.to_string();
                if ui
                    .add(egui::TextEdit::singleline(&mut s).desired_width(58.0))
                    .changed()
                {
                    quiet_hours.start_hhmm = CompactString::from(s);
                    dirty = true;
                }
                ui.label("to");
                let mut e = quiet_hours.end_hhmm.to_string();
                if ui
                    .add(egui::TextEdit::singleline(&mut e).desired_width(58.0))
                    .changed()
                {
                    quiet_hours.end_hhmm = CompactString::from(e);
                    dirty = true;
                }
            },
        );
        for (title, sub, value) in [
            (
                "Auto-Balance High-CPU (>80% CPU to nice +10)",
                "Automatically lower priority of sustained high-CPU processes.",
                &mut autobalance.enabled,
            ),
            (
                "Throttle Idle Background (nice +19)",
                "Lower scheduling priority for idle background tasks.",
                &mut idle_throttle.enabled,
            ),
            (
                "Execute automation actions automatically",
                "Applies priority and Efficiency Mode (EcoQoS) changes to matching processes when enabled. Off by default.",
                &mut *automation_auto_execute,
            ),
        ] {
            draw_hairline(ui);
            row(
                ui,
                Some(SettingsIcon::Automation),
                title,
                sub,
                accent,
                |ui| {
                    if kit_toggle(ui, value, title, spec, &tokens, reduced).changed() {
                        dirty = true;
                    }
                },
            );
        }
        if !runtime_state.recent_automation_actions.is_empty() {
            draw_hairline(ui);
            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new("Recent Automated Executions")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .strong(),
            );
            for rec in runtime_state.recent_automation_actions.iter().rev().take(5) {
                let color = if rec.succeeded {
                    hig_green(ui)
                } else {
                    hig_amber(ui)
                };
                ui.colored_label(
                    color,
                    RichText::new(format!(
                        "• {} (PID {}): {} - {}",
                        rec.process_name, rec.pid, rec.action, rec.detail
                    ))
                    .font(FontId::proportional(TEXT_CAPTION)),
                );
            }
        } else {
            ui.add_space(SPACE_XS);
            let note = if *automation_auto_execute {
                "Automatic execution is enabled; matching rules and throttles will apply live changes."
            } else {
                "Dry-run evaluation only: rules and throttles are evaluated without modifying live processes."
            };
            ui.label(
                RichText::new(note)
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
        }
    });
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_alerts_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let mut reset = false;
    let mut dirty = false;
    let runtime_state = c.runtime_state;
    let alerts_webhook_buf = &mut *c.alerts_webhook_buf;
    let thresholds = [
        (
            "CPU Alert %",
            "Trigger alert when system CPU exceeds threshold.",
            &mut *c.alerts_cpu_thresh,
            20.0..=100.0,
            "%",
        ),
        (
            "Memory Alert %",
            "Trigger alert when physical memory exceeds threshold.",
            &mut *c.alerts_mem_thresh,
            20.0..=100.0,
            "%",
        ),
        (
            "Thermal Alert C",
            "Trigger alert when sensor temperature exceeds threshold.",
            &mut *c.alerts_temp_thresh,
            40.0..=115.0,
            "°C",
        ),
        (
            "Disk Alert %",
            "Trigger alert when disk usage exceeds threshold.",
            &mut *c.alerts_disk_thresh,
            50.0..=99.0,
            "%",
        ),
    ];
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Alert,
            card.title,
            "Configure resource warning thresholds and optional outbound alert delivery.",
            accent,
            |ui| reset = card_reset_button(ui, accent),
        );
        for (idx, (title, sub, value, range, suffix)) in thresholds.into_iter().enumerate() {
            if idx > 0 {
                draw_hairline(ui);
            }
            row(ui, Some(SettingsIcon::Alert), title, sub, accent, |ui| {
                if kit_slider(ui, value, range, suffix, spec, &tokens, reduced).changed() {
                    dirty = true;
                }
            });
        }
        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Remote),
            "Webhook URL",
            "Optional HTTP endpoint for alert delivery.",
            accent,
            |ui| {
                let w = (ui.available_width() - 8.0).clamp(120.0, 260.0);
                if ui
                    .add(
                        egui::TextEdit::singleline(alerts_webhook_buf)
                            .desired_width(w)
                            .hint_text("https://hooks.example.com/nexus"),
                    )
                    .changed()
                {
                    dirty = true;
                }
            },
        );
        ui.add_space(SPACE_XS);
        draw_hairline(ui);
        ui.add_space(SPACE_XS);
        ui.horizontal_wrapped(|ui| {
            hig_status_pill(
                ui,
                &format!("Recent Alerts: {}", runtime_state.recent_alerts.len()),
                if runtime_state.recent_alerts.is_empty() {
                    hig_green(ui)
                } else {
                    hig_amber(ui)
                },
            );
            hig_status_pill(
                ui,
                &format!("Active Rules: {}", runtime_state.active_rule_triggers.len()),
                hig_blue(ui),
            );
            hig_status_pill(
                ui,
                &format!(
                    "Stored History Rows: {}",
                    runtime_state.storage_rows_written
                ),
                hig_gray(ui),
            );
        });
        if runtime_state.recent_alerts.is_empty() {
            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new("No recent threshold alerts recorded.")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            ui.add_space(SPACE_XS);
            for al in runtime_state.recent_alerts.iter().rev().take(4) {
                ui.label(format!(
                    "• {}: {:.1} >= {:.1}{}",
                    al.metric_name,
                    al.measured_value,
                    al.threshold,
                    if al.suppressed_by_quiet_hours {
                        " (suppressed by Quiet Hours)"
                    } else {
                        ""
                    }
                ));
            }
        }
    });
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

// ---------------------------------------------------------------------------
// Remote & Updates cards
// ---------------------------------------------------------------------------

fn draw_remote_server_card(
    ui: &mut egui::Ui,
    c: &mut SettingsViewCtx<'_>,
    card: &SettingsCard,
) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let mut reset = false;
    let remote_server = &mut *c.remote_server;
    let remote_allow_cgnat = &mut *c.remote_allow_cgnat;
    let remote_advertise_bonjour = &mut *c.remote_advertise_bonjour;
    let status_out = &mut *c.status_out;
    let tokio_handle = c.tokio_handle;
    settings_group_card(ui, |ui| {
        let (srv_lbl, srv_col) = if remote_server.is_some() {
            ("Active", hig_green(ui))
        } else {
            ("Stopped", hig_gray(ui))
        };
        settings_group_header(
            ui,
            SettingsIcon::Remote,
            card.title,
            &format!(
                "Bonjour ({BONJOUR_SERVICE_TYPE}, Port {DEFAULT_REMOTE_PORT}) · ChaCha20-Poly1305 encrypted telemetry"
            ),
            accent,
            |ui| {
                reset = card_reset_button(ui, accent);
                ui.add_space(SPACE_XS);
                hig_status_pill(ui, srv_lbl, srv_col);
            },
        );
        row(
            ui,
            Some(SettingsIcon::Remote),
            "Encrypted Telemetry Server",
            "Start or stop the encrypted companion endpoint.",
            accent,
            |ui| {
                if remote_server.is_none() {
                    if ui.button("Start Remote Server").clicked() {
                        match RemoteServerHandle::start(
                            tokio_handle,
                            RemoteServerConfig {
                                port: DEFAULT_REMOTE_PORT,
                                allow_cgnat: *remote_allow_cgnat,
                                advertise_bonjour: *remote_advertise_bonjour,
                            },
                        ) {
                            Ok(handle) => {
                                *remote_server = Some(handle);
                                *status_out = "Companion remote server started.".to_string();
                            }
                            Err(err) => {
                                *status_out = format!("Remote server start failed: {err}");
                            }
                        }
                    }
                } else if ui.button("Stop Remote Server").clicked() {
                    if let Some(mut srv) = remote_server.take() {
                        srv.stop();
                    }
                    *status_out = "Companion remote server stopped.".to_string();
                }
            },
        );
        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Shield),
            "Allow Tailscale / CGNAT peers (100.64.0.0/10)",
            "Permit connections from Tailscale CGNAT addresses.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    remote_allow_cgnat,
                    "Allow Tailscale / CGNAT peers (100.64.0.0/10)",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                    && let Some(srv) = remote_server.as_ref()
                    && let Ok(mut st) = srv.status.lock()
                {
                    st.allow_cgnat = *remote_allow_cgnat;
                }
            },
        );
        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Remote),
            "Advertise via Bonjour (dns-sd -R)",
            "Broadcast companion server availability on local network.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    remote_advertise_bonjour,
                    "Advertise via Bonjour (dns-sd -R)",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                    && let Some(srv) = remote_server.as_mut()
                {
                    match srv.set_bonjour_advertising(*remote_advertise_bonjour) {
                        Ok(active) => {
                            *status_out = if active {
                                "Bonjour dns-sd advertising started.".to_string()
                            } else {
                                "Bonjour dns-sd advertising stopped.".to_string()
                            };
                        }
                        Err(err) => {
                            *status_out = format!("Bonjour toggle failed: {err}");
                        }
                    }
                }
            },
        );
        ui.add_space(4.0);
        if let Some(srv) = remote_server.as_ref()
            && let Ok(st) = srv.status.lock()
        {
            ui.label(format!(
                "Status: {} · Pairing Code: {} · Last SAS: {}",
                st.status_message,
                st.pairing_code,
                st.last_sas_code.as_deref().unwrap_or("None")
            ));
            if st.connected_peers.is_empty() {
                ui.label(
                    RichText::new("Connected Peers: None").color(ui.visuals().weak_text_color()),
                );
            } else {
                for peer in &st.connected_peers {
                    ui.label(format!(
                        "• {} ({}) @ {} [SAS {}]",
                        peer.device_name, peer.device_id, peer.peer_addr, peer.sas_code
                    ));
                }
            }
        } else {
            ui.label(
                RichText::new(
                    "Server stopped. Private RFC1918/link-local policy active with ChaCha20-Poly1305 sealed frames.",
                )
                .font(FontId::proportional(TEXT_CAPTION))
                .color(ui.visuals().weak_text_color()),
            );
        }
    });
    // The remote toggles were never prefs-dirty; keep that, but a reset is.
    if reset {
        return c.reset_and_apply(ui, card.id);
    }
    false
}

fn draw_sensors_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let mut reset = false;
    let mut dirty = false;
    let sensor_ai = &mut *c.sensor_ai;
    settings_group_card(ui, |ui| {
        let bridge_status = sensor_bridge_status();
        let (bridge_pill, bridge_col) = if let Some(ref src) = bridge_status.active_source {
            (src.as_str(), hig_green(ui))
        } else if sensor_ai.hwinfo_bridge_enabled || sensor_ai.lhm_bridge_enabled {
            ("Configured", hig_amber(ui))
        } else {
            ("Off", hig_gray(ui))
        };
        settings_group_header(
            ui,
            SettingsIcon::Sliders,
            card.title,
            "Layer 2 Opt-In Hardware Sensor Bridge (Windows)",
            accent,
            |ui| {
                reset = card_reset_button(ui, accent);
                ui.add_space(SPACE_XS);
                hig_status_pill(ui, bridge_pill, bridge_col);
            },
        );
        let mut bridge_changed = false;
        row(
            ui,
            Some(SettingsIcon::Sliders),
            "HWiNFO Shared Memory (Windows)",
            "Read temperatures, power, fans, and voltages from HWiNFO64 SM2 shared memory.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    &mut sensor_ai.hwinfo_bridge_enabled,
                    "HWiNFO Shared Memory (Windows)",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    bridge_changed = true;
                }
            },
        );
        draw_hairline(ui);
        row(
            ui,
            Some(SettingsIcon::Sliders),
            "LibreHardwareMonitor Local HTTP",
            "Poll LibreHardwareMonitor JSON web server on loopback.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    &mut sensor_ai.lhm_bridge_enabled,
                    "LibreHardwareMonitor Local HTTP",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    bridge_changed = true;
                }
            },
        );
        ui.add_space(SPACE_XS);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Localhost URL")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
            let url_w = (ui.available_width() - 90.0).clamp(160.0, 320.0);
            if ui
                .add(
                    egui::TextEdit::singleline(&mut sensor_ai.lhm_bridge_url)
                        .desired_width(url_w)
                        .hint_text("http://127.0.0.1:8085/data.json"),
                )
                .changed()
            {
                bridge_changed = true;
            }
            if ui.button("Reset").clicked() {
                sensor_ai.lhm_bridge_url = SensorAndAiSettings::with_defaults().lhm_bridge_url;
                bridge_changed = true;
            }
        });
        if bridge_changed {
            dirty = true;
            apply_sensor_bridge(sensor_ai);
        }
        let live_bridge = if bridge_changed {
            sensor_bridge_status()
        } else {
            bridge_status
        };
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Active Source: {} · Sensors: {} · {}",
                live_bridge.active_source.as_deref().unwrap_or("None"),
                live_bridge.sensor_count,
                live_bridge.status_message
            ))
            .font(FontId::proportional(TEXT_CAPTION))
            .color(ui.visuals().weak_text_color()),
        );
    });
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_ai_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>, card: &SettingsCard) -> bool {
    let accent = c.accent;
    let spec = c.theme.ui_style.spec();
    let tokens = resolve_tokens_for(c.theme, c.theme.ui_style);
    let reduced = crate::theme::os_prefers_reduced_motion();
    let mut reset = false;
    let mut dirty = false;
    let sensor_ai = &mut *c.sensor_ai;
    let status_out = &mut *c.status_out;
    settings_group_card(ui, |ui| {
        let (ai_lbl, ai_col) = if sensor_ai.ai_mcp_enabled {
            ("Enabled", hig_green(ui))
        } else {
            ("Off", hig_gray(ui))
        };
        settings_group_header(
            ui,
            SettingsIcon::Sparkles,
            card.title,
            "Local stdio Model Context Protocol server (nexus --mcp)",
            accent,
            |ui| {
                reset = card_reset_button(ui, accent);
                ui.add_space(SPACE_XS);
                hig_status_pill(ui, ai_lbl, ai_col);
            },
        );
        row(
            ui,
            Some(SettingsIcon::Sparkles),
            "Enable Local AI Access (MCP)",
            "Expose read-only telemetry tools over local stdio MCP without network listeners.",
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    &mut sensor_ai.ai_mcp_enabled,
                    "Enable Local AI Access (MCP)",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );
        if sensor_ai.ai_mcp_enabled {
            draw_hairline(ui);
            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new(
                    "Privacy Summary (Read-Only): strips startup commands, service binary paths/accounts, remote endpoints, and hostname.",
                )
                .font(FontId::proportional(TEXT_CAPTION))
                .color(ui.visuals().weak_text_color()),
            );
            let exe_path = resolve_nexus_mcp_executable_for(sensor_ai.screenshot_redact);
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Resolved Binary: {exe_path}"))
                    .font(FontId::monospace(TEXT_CAPTION)),
            );
            let mut json_cfg = build_mcp_json_config(&exe_path);
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut json_cfg)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(ui.available_width())
                    .desired_rows(6)
                    .interactive(false),
            );
            ui.add_space(4.0);
            if ui.button("Copy MCP JSON Config").clicked() {
                ui.ctx().copy_text(json_cfg);
                *status_out = "Copied MCP JSON config to clipboard.".to_string();
            }
        }
    });
    if reset {
        dirty |= c.reset_and_apply(ui, card.id);
    }
    dirty
}

fn draw_updates_card(ui: &mut egui::Ui, c: &mut SettingsViewCtx<'_>) {
    let accent = c.accent;
    let updates = &mut *c.updates;
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Update,
            "Updates",
            "Manage automatic release checks and manually check for updates.",
            accent,
            |_| {},
        );
        updates(ui);
    });
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn settings_tab_defaults_to_style_and_theme_with_five_categories() {
        assert_eq!(SettingsTab::default(), SettingsTab::StyleAndTheme);
        assert_eq!(
            SettingsTab::ALL.map(SettingsTab::label),
            [
                "Style & Theme",
                "Glass & Effects",
                "Popout & Display",
                "Automation & Alerts",
                "Remote & Updates"
            ]
        );
    }

    #[test]
    fn settings_registry_ids_unique_and_every_category_has_cards() {
        let mut ids = HashSet::new();
        for card in SETTINGS_CARDS {
            assert!(ids.insert(card.id), "duplicate card id {}", card.id);
            assert!(
                !card.controls.is_empty(),
                "{} has no control labels",
                card.id
            );
        }
        for tab in SettingsTab::ALL {
            assert!(SETTINGS_CARDS.iter().any(|c| c.category == tab));
        }
    }

    #[test]
    fn settings_search_filters_by_title_control_and_category_case_insensitive() {
        let ids = |q: &str| -> Vec<&str> { matching_cards(q).iter().map(|c| c.id).collect() };
        assert!(ids("frost").contains(&"glass.nexusglass"));
        assert!(ids("FROST").contains(&"glass.nexusglass"));
        assert!(ids("popout opacity").contains(&"pop.popout"));
        assert!(ids("quiet").contains(&"auto.quiet"));
        assert!(ids("bonjour").contains(&"rem.server"));
        assert!(ids("hwinfo").contains(&"rem.sensors"));
        assert!(ids("mcp").contains(&"rem.ai"));
        assert!(ids("welcome").contains(&"style.welcome"));
        assert!(ids("windows 7").contains(&"style.ui_style"));
        assert!(ids("steampunk").contains(&"style.ui_style"));
        assert!(!ids("bento").contains(&"style.layout"));
        assert!(ids("retro vfd").contains(&"style.instrument"));
        // Category label matches every card in that category.
        let glass = ids("glass & effects");
        assert!(glass.contains(&"glass.nexusglass") && glass.contains(&"glass.effects"));
        assert!(matching_cards("   ").is_empty());
        assert!(matching_cards("nonexistent-xyzzy-setting").is_empty());
    }

    #[test]
    fn settings_style_groups_cover_all_thirteen_styles_exactly_once() {
        let mut seen = Vec::new();
        for (_, styles) in STYLE_GROUPS {
            seen.extend_from_slice(styles);
        }
        assert_eq!(seen.len(), UiStyle::ALL.len());
        assert_eq!(seen.len(), 13);
        for style in UiStyle::ALL {
            assert_eq!(seen.iter().filter(|s| **s == style).count(), 1, "{style:?}");
        }
        assert_eq!(STYLE_GROUPS[0].0, "Modern / Native OS");
        assert_eq!(STYLE_GROUPS[1].0, "Classic / Heritage OS");
        assert_eq!(STYLE_GROUPS[2].0, "Custom / Aesthetic");
    }

    #[test]
    fn settings_style_choice_applies_and_resyncs_instrument_style() {
        let mut theme = ThemeEngine::new();
        let unchanged = theme.ui_style;
        assert!(!apply_style_choice(&mut theme, unchanged));
        assert!(apply_style_choice(&mut theme, UiStyle::Retro));
        assert_eq!(theme.ui_style, UiStyle::Retro);
        assert_eq!(
            theme.instrument_style,
            nexus_core::InstrumentStyle::RetroVfd
        );
        assert!(apply_style_choice(&mut theme, UiStyle::MacOs27));
        assert_eq!(theme.instrument_style, nexus_core::InstrumentStyle::Modern);
        assert_eq!(
            instrument_auto_hint(UiStyle::Retro),
            format!(
                "Auto: Retro -> {}",
                nexus_core::InstrumentStyle::RetroVfd.label()
            )
        );
    }

    #[test]
    fn settings_retired_workspace_layout_card_removed() {
        assert!(SETTINGS_CARDS.iter().all(|c| c.id != "style.layout"));
        assert!(!SETTINGS_CARDS.iter().any(|c| c.title == "Workspace Layout"));
    }

    struct ResetFixture {
        theme: ThemeEngine,
        wheel: ColorWheelState,
        quiet: QuietHoursService,
        autobalance: AutoBalanceService,
        idle: IdleThrottleService,
        auto_exec: bool,
        cpu: f64,
        mem: f64,
        temp: f64,
        disk: f64,
        webhook: String,
        cgnat: bool,
        bonjour: bool,
        sensor_ai: SensorAndAiSettings,
    }

    impl ResetFixture {
        fn perturbed() -> Self {
            let mut theme = ThemeEngine::new();
            theme.ui_style = UiStyle::Retro;
            theme.instrument_style_override = InstrumentStyleOverride::RetroVfd;
            theme.glass_preset = CrystalGlassPreset::Neon;
            theme.custom_preset = Some(CrystalGlassPreset::Nord.metadata());
            theme.nexusglass_frost = 3;
            theme.nexusglass_tint = 4;
            theme.nexusglass_refraction = 5;
            theme.nexusglass_saturation = 6;
            theme.nexusglass_surface_wash = 7;
            theme.nexusglass_freeze_behind = !theme.nexusglass_freeze_behind;
            theme.visual_bloom = false;
            theme.visual_bloom_level = 2;
            theme.display_saturation = 0.3;
            theme.smooth_graph_curves = false;
            theme.high_frequency_visuals = false;
            theme.smooth_graph_scrolling = true;
            theme.density = *Density::ALL
                .iter()
                .find(|d| **d != Density::default())
                .expect("non-default density");
            theme.display_mode = DisplayMode::Amber;
            theme.vfd_text_color = VfdTextColor::Green;
            theme.active_skin_id = CompactString::const_new("winamp");
            theme.popout_opacity = 0.4;
            theme.popout_opaque_on_hover = false;
            let mut quiet = QuietHoursService::default();
            quiet.enabled = true;
            quiet.start_hhmm = CompactString::const_new("01:00");
            quiet.end_hhmm = CompactString::const_new("02:00");
            let mut autobalance = AutoBalanceService::default();
            autobalance.enabled = !autobalance.enabled;
            let mut idle = IdleThrottleService::default();
            idle.enabled = !idle.enabled;
            Self {
                theme,
                wheel: ColorWheelState::new(),
                quiet,
                autobalance,
                idle,
                auto_exec: true,
                cpu: 21.0,
                mem: 22.0,
                temp: 41.0,
                disk: 51.0,
                webhook: "https://example.invalid/hook".to_string(),
                cgnat: !DEFAULT_REMOTE_ALLOW_CGNAT,
                bonjour: !DEFAULT_REMOTE_ADVERTISE_BONJOUR,
                sensor_ai: SensorAndAiSettings {
                    hwinfo_bridge_enabled: true,
                    lhm_bridge_enabled: true,
                    lhm_bridge_url: "http://127.0.0.1:1/x".to_string(),
                    ai_mcp_enabled: true,
                    screenshot_redact: true,
                },
            }
        }

        fn target(&mut self) -> SettingsResetTarget<'_> {
            SettingsResetTarget {
                theme: &mut self.theme,
                color_wheel: &mut self.wheel,
                quiet_hours: &mut self.quiet,
                autobalance: &mut self.autobalance,
                idle_throttle: &mut self.idle,
                automation_auto_execute: &mut self.auto_exec,
                alerts_cpu_thresh: &mut self.cpu,
                alerts_mem_thresh: &mut self.mem,
                alerts_temp_thresh: &mut self.temp,
                alerts_disk_thresh: &mut self.disk,
                alerts_webhook_buf: &mut self.webhook,
                remote_allow_cgnat: &mut self.cgnat,
                remote_advertise_bonjour: &mut self.bonjour,
                sensor_ai: &mut self.sensor_ai,
            }
        }

        /// True when every field owned by `card_id` equals its default.
        fn card_is_default(&self, card_id: &str) -> bool {
            let d = ThemeEngine::new();
            let t = &self.theme;
            let prefs = crate::prefs::UserPreferences::default();
            let sd = SensorAndAiSettings::with_defaults();
            match card_id {
                "style.ui_style" => t.ui_style == d.ui_style,
                "style.color_theme" => {
                    t.glass_preset == d.glass_preset && t.custom_preset.is_none()
                }
                "style.instrument" => t.instrument_style_override == d.instrument_style_override,
                "glass.nexusglass" => {
                    t.nexusglass_frost == d.nexusglass_frost
                        && t.nexusglass_tint == d.nexusglass_tint
                        && t.nexusglass_refraction == d.nexusglass_refraction
                        && t.nexusglass_saturation == d.nexusglass_saturation
                        && t.nexusglass_surface_wash == d.nexusglass_surface_wash
                        && t.nexusglass_freeze_behind == d.nexusglass_freeze_behind
                }
                "glass.effects" => {
                    t.visual_bloom == d.visual_bloom
                        && t.visual_bloom_level == d.visual_bloom_level
                        && t.display_saturation == d.display_saturation
                        && t.smooth_graph_curves == d.smooth_graph_curves
                        && t.high_frequency_visuals == d.high_frequency_visuals
                        && t.smooth_graph_scrolling == d.smooth_graph_scrolling
                        && t.density == d.density
                }
                "pop.display" => {
                    t.display_mode == d.display_mode && t.vfd_text_color == d.vfd_text_color
                }
                "pop.popout" => {
                    t.active_skin_id == d.active_skin_id
                        && t.popout_opacity == d.popout_opacity
                        && t.popout_opaque_on_hover == d.popout_opaque_on_hover
                }
                "auto.quiet" => {
                    let q = QuietHoursService::default();
                    self.quiet.enabled == q.enabled
                        && self.quiet.start_hhmm == q.start_hhmm
                        && self.quiet.end_hhmm == q.end_hhmm
                        && self.autobalance.enabled == AutoBalanceService::default().enabled
                        && self.idle.enabled == IdleThrottleService::default().enabled
                        && self.auto_exec == prefs.automation_auto_execute
                }
                "auto.alerts" => {
                    self.cpu == prefs.alerts_cpu_threshold
                        && self.mem == prefs.alerts_mem_threshold
                        && self.temp == prefs.alerts_temp_threshold
                        && self.disk == prefs.alerts_disk_threshold
                        && self.webhook.is_empty()
                }
                "rem.server" => {
                    self.cgnat == DEFAULT_REMOTE_ALLOW_CGNAT
                        && self.bonjour == DEFAULT_REMOTE_ADVERTISE_BONJOUR
                }
                "rem.sensors" => {
                    self.sensor_ai.hwinfo_bridge_enabled == sd.hwinfo_bridge_enabled
                        && self.sensor_ai.lhm_bridge_enabled == sd.lhm_bridge_enabled
                        && self.sensor_ai.lhm_bridge_url == sd.lhm_bridge_url
                }
                "rem.ai" => self.sensor_ai.ai_mcp_enabled == sd.ai_mcp_enabled,
                other => panic!("no default check for tunable card {other}"),
            }
        }
    }

    #[test]
    fn settings_reset_card_restores_defaults_for_every_tunable_card() {
        for card in SETTINGS_CARDS {
            let mut f = ResetFixture::perturbed();
            if !card.tunable {
                assert!(
                    !reset_card(card.id, &mut f.target()),
                    "{} not tunable",
                    card.id
                );
                continue;
            }
            assert!(
                !f.card_is_default(card.id),
                "{} fixture not perturbed",
                card.id
            );
            assert!(
                reset_card(card.id, &mut f.target()),
                "{} has no reset",
                card.id
            );
            assert!(f.card_is_default(card.id), "{} not reset", card.id);
        }
    }

    #[test]
    fn settings_reset_card_only_touches_its_own_fields() {
        let mut f = ResetFixture::perturbed();
        assert!(reset_card("glass.effects", &mut f.target()));
        // Other cards keep their perturbed values.
        assert_eq!(f.theme.nexusglass_frost, 3);
        assert_eq!(f.theme.ui_style, UiStyle::Retro);
        assert_eq!(f.cpu, 21.0);
        assert!(f.sensor_ai.screenshot_redact);
        let mut f = ResetFixture::perturbed();
        assert!(reset_card("rem.sensors", &mut f.target()));
        assert!(f.sensor_ai.ai_mcp_enabled);
        assert!(f.sensor_ai.screenshot_redact);
    }

    #[test]
    fn draw_settings_view_renders_two_column_layout_wide_and_narrow() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let mut active_tab;
        let mut theme = ThemeEngine::new();
        let mut wheel = ColorWheelState::new();
        let mut custom_presets = Vec::new();
        let mut preset_json = String::new();
        let mut quiet_hours = QuietHoursService::default();
        let mut autobalance = AutoBalanceService::default();
        let mut idle_throttle = IdleThrottleService::default();
        let mut automation_auto_execute = false;
        let mut cpu_t = 95.0;
        let mut mem_t = 90.0;
        let mut temp_t = 105.0;
        let mut disk_t = 95.0;
        let mut webhook = String::new();
        let runtime_state = AutomationRuntimeState::default();
        let mut remote_srv = None;
        let mut allow_cgnat = false;
        let mut adv_bonjour = false;
        let mut sensor_ai = SensorAndAiSettings::default();
        let mut status = String::new();
        let mut replay_welcome = false;
        let search_id = egui::Id::unique("nexus_settings_search_query");

        let queries = ["", "frost", "nonexistent-xyzzy-setting"];
        for width in [960.0_f32, 600.0_f32] {
            for tab in SettingsTab::ALL {
                for q in queries {
                    active_tab = tab;
                    ctx.data_mut(|d| d.insert_temp(search_id, q.to_string()));
                    let mut popout_cards = Vec::new();
                    let mut extra_cards = Vec::new();
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            time: Some(0.1),
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::Vec2::new(width, 720.0),
                            )),
                            ..Default::default()
                        },
                        |ui| {
                            let mut c = SettingsViewCtx {
                                active_tab: &mut active_tab,
                                theme: &mut theme,
                                color_wheel: &mut wheel,
                                saved_custom_presets: &mut custom_presets,
                                preset_json_buf: &mut preset_json,
                                quiet_hours: &mut quiet_hours,
                                autobalance: &mut autobalance,
                                idle_throttle: &mut idle_throttle,
                                automation_auto_execute: &mut automation_auto_execute,
                                alerts_cpu_thresh: &mut cpu_t,
                                alerts_mem_thresh: &mut mem_t,
                                alerts_temp_thresh: &mut temp_t,
                                alerts_disk_thresh: &mut disk_t,
                                alerts_webhook_buf: &mut webhook,
                                runtime_state: &runtime_state,
                                remote_server: &mut remote_srv,
                                remote_allow_cgnat: &mut allow_cgnat,
                                remote_advertise_bonjour: &mut adv_bonjour,
                                sensor_ai: &mut sensor_ai,
                                tokio_handle: rt.handle(),
                                status_out: &mut status,
                                replay_welcome: &mut replay_welcome,
                                accent: Color32::from_rgb(10, 132, 255),
                                popout_display: &mut |_, _, id| popout_cards.push(id),
                                automation_extra: &mut |_, id| extra_cards.push(id),
                                updates: &mut |_| {},
                            };
                            let dirty = draw_settings_view(ui, &mut c);
                            assert!(!dirty, "rendering alone must not mark prefs dirty");
                        },
                    );
                    out.textures_delta.clear();
                    if q.is_empty() && tab == SettingsTab::PopoutAndDisplay {
                        assert_eq!(popout_cards, vec!["pop.display", "pop.popout"]);
                    }
                    if q.is_empty() && tab == SettingsTab::AutomationAndAlerts {
                        assert_eq!(extra_cards, vec!["auto.rules", "auto.confirm"]);
                    }
                    if q == "nonexistent-xyzzy-setting" {
                        assert!(popout_cards.is_empty() && extra_cards.is_empty());
                    }
                }
            }
        }
    }

    #[test]
    fn settings_glass_and_effects_opaque_vs_glass_styles_and_live_preview() {
        assert_eq!(
            SettingsTab::from_slug("glass"),
            Some(SettingsTab::GlassAndEffects)
        );
        assert_eq!(
            SettingsTab::from_slug("glass-and-effects"),
            Some(SettingsTab::GlassAndEffects)
        );
        assert_eq!(
            SettingsTab::from_slug("style"),
            Some(SettingsTab::StyleAndTheme)
        );
        assert_eq!(SettingsTab::from_slug("bogus"), None);

        let opaque_styles = [
            UiStyle::Minimalist,
            UiStyle::SteamPunk,
            UiStyle::Retro,
            UiStyle::SteamOs,
            UiStyle::Anime,
        ];
        for style in opaque_styles {
            let st = compute_glass_preview_state(style, true, false, "macOS Glass");
            let expected_copy = format!(
                "Inactive in {} (opaque surface style)",
                style.display_name()
            );
            assert!(st.opaque_style, "{style:?} must be opaque");
            assert!(!st.toggle_enabled, "{style:?} must disable glass toggle");
            assert!(!st.sliders_enabled, "{style:?} must disable glass sliders");
            assert_eq!(st.badge_label, "Opaque (Style)");
            assert_eq!(st.helper_copy, expected_copy);
            assert_eq!(
                crate::shell::glass_config_for_state(style.spec(), true, false).material_hint,
                nexus_glass::GlassMaterialHint::Opaque
            );
        }

        let glass_styles: Vec<UiStyle> = UiStyle::ALL
            .into_iter()
            .filter(|s| !opaque_styles.contains(s))
            .collect();
        assert_eq!(glass_styles.len(), 8);
        for style in glass_styles {
            let st_on = compute_glass_preview_state(style, true, false, "macOS Glass");
            assert!(!st_on.opaque_style, "{style:?} must allow glass");
            assert!(st_on.toggle_enabled);
            assert!(st_on.sliders_enabled);

            let st_off = compute_glass_preview_state(style, false, false, "macOS Glass");
            assert!(st_off.toggle_enabled);
            assert!(!st_off.sliders_enabled);

            let st_rt = compute_glass_preview_state(style, true, true, "macOS Glass");
            assert!(!st_rt.toggle_enabled);
            assert!(!st_rt.sliders_enabled);
        }

        // Verify live preview paints non-empty shapes and reacts immediately to optical params.
        let render_shape_count_and_hash =
            |style: UiStyle, enabled: bool, params: GlassOpticalPreviewParams| -> (usize, usize) {
                let ctx = egui::Context::default();
                ctx.set_visuals(egui::Visuals::dark());
                let mut theme = ThemeEngine::new();
                theme.ui_style = style;
                theme.nexusglass_enabled = enabled;
                let tokens = resolve_tokens_for(&theme, style);
                let st = compute_glass_preview_state(style, enabled, false, "macOS Glass");
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(0.5),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 220.0))),
                        ..Default::default()
                    },
                    |ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(560.0, 138.0), Sense::hover());
                        paint_glass_live_preview(
                            ui.painter(),
                            rect,
                            &st,
                            params,
                            &tokens,
                            Color32::from_rgb(59, 130, 246),
                            true,
                        );
                    },
                );
                out.textures_delta.clear();
                let count = out.shapes.len();
                let dbg_len = format!("{:?}", out.shapes).len();
                (count, dbg_len)
            };
        let p_low = GlassOpticalPreviewParams {
            frost: 5,
            tint: 10,
            refraction: 0,
            saturation: 0,
            surface_wash: 10,
        };
        let p_high = GlassOpticalPreviewParams {
            frost: 90,
            tint: 80,
            refraction: 95,
            saturation: 95,
            surface_wash: 85,
        };
        let (c_low, h_low) = render_shape_count_and_hash(UiStyle::NexusModern, true, p_low);
        let (c_high, h_high) = render_shape_count_and_hash(UiStyle::NexusModern, true, p_high);
        let (c_opaque, _) = render_shape_count_and_hash(UiStyle::Minimalist, true, p_high);
        assert!(
            c_low > 20 && c_high > c_low,
            "refraction adds inner edge lines"
        );
        assert_ne!(
            h_low, h_high,
            "slider changes must update live preview shapes"
        );
        assert!(
            c_opaque > 0 && c_opaque < c_low,
            "opaque preview skips glass layers"
        );
    }

    #[test]
    fn tier1_styles_and_glass_settings_settle_to_zero_hz_idle() {
        use std::time::Duration;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let tier1 = [
            UiStyle::MacOs27,
            UiStyle::Windows11,
            UiStyle::KdePlasma68,
            UiStyle::NexusModern,
        ];
        for style in tier1 {
            let ctx = egui::Context::default();
            ctx.set_visuals(egui::Visuals::dark());
            let mut active_tab = SettingsTab::GlassAndEffects;
            let mut theme = ThemeEngine::new();
            theme.ui_style = style;
            theme.sync_instrument_style();
            theme.nexusglass_enabled = true;
            let mut wheel = ColorWheelState::new();
            let mut custom_presets = Vec::new();
            let mut preset_json = String::new();
            let mut quiet_hours = QuietHoursService::default();
            let mut autobalance = AutoBalanceService::default();
            let mut idle_throttle = IdleThrottleService::default();
            let mut automation_auto_execute = false;
            let mut cpu_t = 95.0;
            let mut mem_t = 90.0;
            let mut temp_t = 105.0;
            let mut disk_t = 95.0;
            let mut webhook = String::new();
            let runtime_state = AutomationRuntimeState::default();
            let mut remote_srv = None;
            let mut allow_cgnat = false;
            let mut adv_bonjour = false;
            let mut sensor_ai = SensorAndAiSettings::default();
            let mut status = String::new();
            let mut replay_welcome = false;
            let mut final_delay = Duration::ZERO;
            let spec = style.spec();
            let tokens = resolve_tokens_for(&theme, style);
            for frame in 0..12 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1280.0, 820.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        // Exercise sidebar chrome + floating rim + Settings Glass & Effects live preview.
                        let row_style = crate::shell::SidebarRowStyle {
                            spec,
                            tokens: &tokens,
                            radius: spec.geometry.control_radius,
                            rail: false,
                        };
                        egui::Panel::left("idle_test_sidebar")
                            .exact_size(220.0)
                            .show(ui, |ui| {
                                let _ = crate::shell::sidebar_nav_row(
                                    ui,
                                    "Dashboard",
                                    crate::rail_icons::RailIcon::Dashboard,
                                    true,
                                    tokens.chrome_accent,
                                    row_style,
                                );
                                let _ = crate::shell::sidebar_nav_row(
                                    ui,
                                    "Processes",
                                    crate::rail_icons::RailIcon::Processes,
                                    false,
                                    tokens.chrome_accent,
                                    row_style,
                                );
                                let _ = crate::shell::archetypes::render_settings_entry_button(
                                    ui,
                                    false,
                                    false,
                                    tokens.chrome_accent,
                                    spec,
                                    &tokens,
                                );
                            });
                        egui::CentralPanel::default().show(ui, |ui| {
                            let mut c = SettingsViewCtx {
                                active_tab: &mut active_tab,
                                theme: &mut theme,
                                color_wheel: &mut wheel,
                                saved_custom_presets: &mut custom_presets,
                                preset_json_buf: &mut preset_json,
                                quiet_hours: &mut quiet_hours,
                                autobalance: &mut autobalance,
                                idle_throttle: &mut idle_throttle,
                                automation_auto_execute: &mut automation_auto_execute,
                                alerts_cpu_thresh: &mut cpu_t,
                                alerts_mem_thresh: &mut mem_t,
                                alerts_temp_thresh: &mut temp_t,
                                alerts_disk_thresh: &mut disk_t,
                                alerts_webhook_buf: &mut webhook,
                                runtime_state: &runtime_state,
                                remote_server: &mut remote_srv,
                                remote_allow_cgnat: &mut allow_cgnat,
                                remote_advertise_bonjour: &mut adv_bonjour,
                                sensor_ai: &mut sensor_ai,
                                tokio_handle: rt.handle(),
                                status_out: &mut status,
                                replay_welcome: &mut replay_welcome,
                                accent: tokens.chrome_accent,
                                popout_display: &mut |_, _, _| {},
                                automation_extra: &mut |_, _| {},
                                updates: &mut |_| {},
                            };
                            let _ = draw_settings_view(ui, &mut c);
                        });
                    },
                );
                out.textures_delta.clear();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Settings -> Glass & Effects Live Preview must idle at 0 Hz (repaint_delay={final_delay:?})"
            );
        }
    }

    #[test]
    fn batch_a_styles_settle_to_zero_hz_idle() {
        use std::time::Duration;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let batch_a = [
            UiStyle::Windows7,
            UiStyle::WindowsVista,
            UiStyle::Minimalist,
        ];
        for style in batch_a {
            let ctx = egui::Context::default();
            let mut active_tab = SettingsTab::GlassAndEffects;
            let mut theme = ThemeEngine::new();
            theme.ui_style = style;
            theme.glass_preset = style.manifest().paired_preset;
            theme.sync_instrument_style();
            theme.nexusglass_enabled = true;
            let meta = theme.active_preset_metadata();
            ctx.set_visuals(if meta.is_dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut wheel = ColorWheelState::new();
            let mut custom_presets = Vec::new();
            let mut preset_json = String::new();
            let mut quiet_hours = QuietHoursService::default();
            let mut autobalance = AutoBalanceService::default();
            let mut idle_throttle = IdleThrottleService::default();
            let mut automation_auto_execute = false;
            let mut cpu_t = 95.0;
            let mut mem_t = 90.0;
            let mut temp_t = 105.0;
            let mut disk_t = 95.0;
            let mut webhook = String::new();
            let runtime_state = AutomationRuntimeState::default();
            let mut remote_srv = None;
            let mut allow_cgnat = false;
            let mut adv_bonjour = false;
            let mut sensor_ai = SensorAndAiSettings::default();
            let mut status = String::new();
            let mut replay_welcome = false;
            let mut final_delay = Duration::ZERO;
            let spec = style.spec();
            let tokens = resolve_tokens_for(&theme, style);
            for frame in 0..12 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1280.0, 820.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        let row_style = crate::shell::SidebarRowStyle {
                            spec,
                            tokens: &tokens,
                            radius: spec.geometry.control_radius,
                            rail: false,
                        };
                        egui::Panel::left("batch_a_idle_sidebar")
                            .exact_size(spec.geometry.sidebar_width)
                            .show(ui, |ui| {
                                crate::shell::archetypes::paint_sidebar_archetype_chrome(
                                    ui.painter(),
                                    ui.max_rect(),
                                    spec,
                                    &tokens,
                                );
                                let _ = crate::shell::sidebar_nav_row(
                                    ui,
                                    "Dashboard",
                                    crate::rail_icons::RailIcon::Dashboard,
                                    true,
                                    tokens.chrome_accent,
                                    row_style,
                                );
                                let _ = crate::shell::sidebar_nav_row(
                                    ui,
                                    "Processes",
                                    crate::rail_icons::RailIcon::Processes,
                                    false,
                                    tokens.chrome_accent,
                                    row_style,
                                );
                                let _ = crate::shell::archetypes::render_settings_entry_button(
                                    ui,
                                    false,
                                    false,
                                    tokens.chrome_accent,
                                    spec,
                                    &tokens,
                                );
                            });
                        egui::CentralPanel::default().show(ui, |ui| {
                            let mut c = SettingsViewCtx {
                                active_tab: &mut active_tab,
                                theme: &mut theme,
                                color_wheel: &mut wheel,
                                saved_custom_presets: &mut custom_presets,
                                preset_json_buf: &mut preset_json,
                                quiet_hours: &mut quiet_hours,
                                autobalance: &mut autobalance,
                                idle_throttle: &mut idle_throttle,
                                automation_auto_execute: &mut automation_auto_execute,
                                alerts_cpu_thresh: &mut cpu_t,
                                alerts_mem_thresh: &mut mem_t,
                                alerts_temp_thresh: &mut temp_t,
                                alerts_disk_thresh: &mut disk_t,
                                alerts_webhook_buf: &mut webhook,
                                runtime_state: &runtime_state,
                                remote_server: &mut remote_srv,
                                remote_allow_cgnat: &mut allow_cgnat,
                                remote_advertise_bonjour: &mut adv_bonjour,
                                sensor_ai: &mut sensor_ai,
                                tokio_handle: rt.handle(),
                                status_out: &mut status,
                                replay_welcome: &mut replay_welcome,
                                accent: tokens.chrome_accent,
                                popout_display: &mut |_, _, _| {},
                                automation_extra: &mut |_, _| {},
                                updates: &mut |_| {},
                            };
                            let _ = draw_settings_view(ui, &mut c);
                        });
                    },
                );
                out.textures_delta.clear();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Settings -> Glass & Effects + Aero/Swiss chrome must idle at 0 Hz (repaint_delay={final_delay:?})"
            );
        }
    }

    #[test]
    fn batch_b_styles_settle_to_zero_hz_idle() {
        use std::time::Duration;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let batch_b = [UiStyle::Retro, UiStyle::SteamOs, UiStyle::Jarvis];
        for style in batch_b {
            let ctx = egui::Context::default();
            let mut active_tab = SettingsTab::GlassAndEffects;
            let mut theme = ThemeEngine::new();
            theme.ui_style = style;
            theme.glass_preset = style.manifest().paired_preset;
            theme.sync_instrument_style();
            theme.nexusglass_enabled = true;
            let meta = theme.active_preset_metadata();
            ctx.set_visuals(if meta.is_dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut wheel = ColorWheelState::new();
            let mut custom_presets = Vec::new();
            let mut preset_json = String::new();
            let mut quiet_hours = QuietHoursService::default();
            let mut autobalance = AutoBalanceService::default();
            let mut idle_throttle = IdleThrottleService::default();
            let mut automation_auto_execute = false;
            let mut cpu_t = 95.0;
            let mut mem_t = 90.0;
            let mut temp_t = 105.0;
            let mut disk_t = 95.0;
            let mut webhook = String::new();
            let runtime_state = AutomationRuntimeState::default();
            let mut remote_srv = None;
            let mut allow_cgnat = false;
            let mut adv_bonjour = false;
            let mut sensor_ai = SensorAndAiSettings::default();
            let mut status = String::new();
            let mut replay_welcome = false;
            let mut final_delay = Duration::ZERO;
            let spec = style.spec();
            let tokens = resolve_tokens_for(&theme, style);
            for frame in 0..12 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1280.0, 820.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        if spec.manifest.shell_archetype
                            == crate::style::ShellArchetype::TopConsoleNav
                        {
                            egui::Panel::top("batch_b_idle_top").show(ui, |ui| {
                                let _ = crate::shell::archetypes::render_top_console_nav(
                                    ui,
                                    crate::views::GuiView::Dest(
                                        crate::views::Destination::Settings,
                                    ),
                                    spec,
                                    &tokens,
                                    false,
                                );
                            });
                        } else {
                            let row_style = crate::shell::SidebarRowStyle {
                                spec,
                                tokens: &tokens,
                                radius: spec.geometry.control_radius,
                                rail: false,
                            };
                            egui::Panel::left("batch_b_idle_sidebar")
                                .exact_size(spec.geometry.sidebar_width)
                                .show(ui, |ui| {
                                    crate::shell::archetypes::paint_sidebar_archetype_chrome(
                                        ui.painter(),
                                        ui.max_rect(),
                                        spec,
                                        &tokens,
                                    );
                                    let _ = crate::shell::sidebar_nav_row(
                                        ui,
                                        "Dashboard",
                                        crate::rail_icons::RailIcon::Dashboard,
                                        true,
                                        tokens.chrome_accent,
                                        row_style,
                                    );
                                    let _ = crate::shell::archetypes::render_settings_entry_button(
                                        ui,
                                        false,
                                        false,
                                        tokens.chrome_accent,
                                        spec,
                                        &tokens,
                                    );
                                });
                        }
                        egui::CentralPanel::default().show(ui, |ui| {
                            let mut c = SettingsViewCtx {
                                active_tab: &mut active_tab,
                                theme: &mut theme,
                                color_wheel: &mut wheel,
                                saved_custom_presets: &mut custom_presets,
                                preset_json_buf: &mut preset_json,
                                quiet_hours: &mut quiet_hours,
                                autobalance: &mut autobalance,
                                idle_throttle: &mut idle_throttle,
                                automation_auto_execute: &mut automation_auto_execute,
                                alerts_cpu_thresh: &mut cpu_t,
                                alerts_mem_thresh: &mut mem_t,
                                alerts_temp_thresh: &mut temp_t,
                                alerts_disk_thresh: &mut disk_t,
                                alerts_webhook_buf: &mut webhook,
                                runtime_state: &runtime_state,
                                remote_server: &mut remote_srv,
                                remote_allow_cgnat: &mut allow_cgnat,
                                remote_advertise_bonjour: &mut adv_bonjour,
                                sensor_ai: &mut sensor_ai,
                                tokio_handle: rt.handle(),
                                status_out: &mut status,
                                replay_welcome: &mut replay_welcome,
                                accent: tokens.chrome_accent,
                                popout_display: &mut |_, _, _| {},
                                automation_extra: &mut |_, _| {},
                                updates: &mut |_| {},
                            };
                            let _ = draw_settings_view(ui, &mut c);
                        });
                    },
                );
                out.textures_delta.clear();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Settings -> Glass & Effects + Batch B chrome must idle at 0 Hz (repaint_delay={final_delay:?})"
            );
        }
    }

    #[test]
    fn all_13_styles_settings_and_chrome_settle_to_zero_hz_idle() {
        use std::time::Duration;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        for style in UiStyle::ALL {
            let ctx = egui::Context::default();
            let mut active_tab = SettingsTab::GlassAndEffects;
            let mut theme = ThemeEngine::new();
            theme.ui_style = style;
            theme.glass_preset = style.manifest().paired_preset;
            theme.sync_instrument_style();
            theme.nexusglass_enabled = true;
            let meta = theme.active_preset_metadata();
            ctx.set_visuals(if meta.is_dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut wheel = ColorWheelState::new();
            let mut custom_presets = Vec::new();
            let mut preset_json = String::new();
            let mut quiet_hours = QuietHoursService::default();
            let mut autobalance = AutoBalanceService::default();
            let mut idle_throttle = IdleThrottleService::default();
            let mut automation_auto_execute = false;
            let mut cpu_t = 95.0;
            let mut mem_t = 90.0;
            let mut temp_t = 105.0;
            let mut disk_t = 95.0;
            let mut webhook = String::new();
            let runtime_state = AutomationRuntimeState::default();
            let mut remote_srv = None;
            let mut allow_cgnat = false;
            let mut adv_bonjour = false;
            let mut sensor_ai = SensorAndAiSettings::default();
            let mut status = String::new();
            let mut replay_welcome = false;
            let mut final_delay = Duration::ZERO;
            let spec = style.spec();
            let tokens = resolve_tokens_for(&theme, style);
            for frame in 0..12 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1280.0, 820.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        if spec.manifest.shell_archetype
                            == crate::style::ShellArchetype::TopConsoleNav
                        {
                            egui::Panel::top("all13_idle_top").show(ui, |ui| {
                                let _ = crate::shell::archetypes::render_top_console_nav(
                                    ui,
                                    crate::views::GuiView::Dest(
                                        crate::views::Destination::Settings,
                                    ),
                                    spec,
                                    &tokens,
                                    false,
                                );
                            });
                        } else {
                            let row_style = crate::shell::SidebarRowStyle {
                                spec,
                                tokens: &tokens,
                                radius: spec.geometry.control_radius,
                                rail: false,
                            };
                            egui::Panel::left("all13_idle_sidebar")
                                .exact_size(spec.geometry.sidebar_width)
                                .show(ui, |ui| {
                                    crate::shell::archetypes::paint_sidebar_archetype_chrome(
                                        ui.painter(),
                                        ui.max_rect(),
                                        spec,
                                        &tokens,
                                    );
                                    let _ = crate::shell::sidebar_nav_row(
                                        ui,
                                        "Dashboard",
                                        crate::rail_icons::RailIcon::Dashboard,
                                        true,
                                        tokens.chrome_accent,
                                        row_style,
                                    );
                                    let _ = crate::shell::archetypes::render_settings_entry_button(
                                        ui,
                                        false,
                                        false,
                                        tokens.chrome_accent,
                                        spec,
                                        &tokens,
                                    );
                                });
                        }
                        egui::CentralPanel::default().show(ui, |ui| {
                            let mut c = SettingsViewCtx {
                                active_tab: &mut active_tab,
                                theme: &mut theme,
                                color_wheel: &mut wheel,
                                saved_custom_presets: &mut custom_presets,
                                preset_json_buf: &mut preset_json,
                                quiet_hours: &mut quiet_hours,
                                autobalance: &mut autobalance,
                                idle_throttle: &mut idle_throttle,
                                automation_auto_execute: &mut automation_auto_execute,
                                alerts_cpu_thresh: &mut cpu_t,
                                alerts_mem_thresh: &mut mem_t,
                                alerts_temp_thresh: &mut temp_t,
                                alerts_disk_thresh: &mut disk_t,
                                alerts_webhook_buf: &mut webhook,
                                runtime_state: &runtime_state,
                                remote_server: &mut remote_srv,
                                remote_allow_cgnat: &mut allow_cgnat,
                                remote_advertise_bonjour: &mut adv_bonjour,
                                sensor_ai: &mut sensor_ai,
                                tokio_handle: rt.handle(),
                                status_out: &mut status,
                                replay_welcome: &mut replay_welcome,
                                accent: tokens.chrome_accent,
                                popout_display: &mut |_, _, _| {},
                                automation_extra: &mut |_, _| {},
                                updates: &mut |_| {},
                            };
                            let _ = draw_settings_view(ui, &mut c);
                        });
                    },
                );
                out.textures_delta.clear();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Settings -> Glass & Effects + chrome must idle at 0 Hz (repaint_delay={final_delay:?})"
            );
        }
    }
}
