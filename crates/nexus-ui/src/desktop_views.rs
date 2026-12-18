use crate::faces::{
    AgeToXMapper, ColumnDisplayStyle, CompressedHistoryGraph, TableColumnConfig,
    VfdSegmentedMeterState, default_app_columns, default_process_columns,
};
use crate::liquid::{
    CONTENT_MAX_W, NAV_RAIL_W, NAV_ROW_H, NAV_STRIP_W, SettingsIcon, consume_row_highlight,
    draw_hairline, draw_settings_icon, liquid_slider, liquid_toggle, nav_is_strip,
    set_row_highlight, settings_expander_card, settings_group_card, settings_group_header,
    settings_item_row,
};
use crate::prefs::default_telemetry_db_path;
use crate::theme::spacing::{
    SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, TEXT_TITLE,
};
use crate::theme::{
    CrystalGlassPreset, ThemeEngine, ThemePresetMetadata, VfdLitAppearance, hsv_to_rgb,
    parse_hex_rgba, rgb_to_hex, rgb_to_hsv, vfd_dark_unlit_segment_srgb, vfd_positional_lit_srgb,
    vfd_positional_unlit_srgb,
};
use crate::views::Destination;
use compact_str::CompactString;
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};
use nexus_automation::{
    ActionError, ActionReceipt, AlertNotification, AutoBalanceService, IdleThrottleService,
    PerformanceProfileService, QuietHoursService, RuleTriggerEvent,
};
use nexus_collectors_macos::system_ops::{
    SensorBridgeConfig, StorageInspectorEntry, collect_drivers, collect_installed_apps,
    collect_mounted_volumes, collect_system_hardware, collect_users, detect_local_subnet,
    detect_primary_ip, driver_unload_refusal, list_network_connections, list_services,
    list_startup_items, measure_path_size_bytes, resolve_related_files, scan_lan_radar, scan_wifi,
    sensor_bridge_status, set_sensor_bridge_config, set_startup_item_enabled,
    uninstall_app_to_trash,
};
use nexus_core::{
    BONJOUR_SERVICE_TYPE, BottleneckSeverity, DEFAULT_REMOTE_PORT, DisplayMode, DriverEntry,
    DriverKind, DriverScope, DriverState, FileLockReport, HealthLevel, HealthScoring, HostPlatform,
    InstalledAppEntry, LanRadarReport, Metric, MetricReading, NetworkConnectionEntry, ProcessKey,
    RelatedFileEntry, RemoteServerConfig, RemoteServerHandle, ServiceEntry, ServiceStartType,
    ServiceState, StartupItem, StartupItemType, SystemHardwareSummary, SystemHealthTracker,
    SystemSnapshot, TcpState, TrendDirection, UserSessionEntry, VfdTextColor, VolumeSpaceSummary,
    WifiBand, WirelessScanReport, constants, format_perf_levels,
};
use nexus_disk::{
    DiskScanReport, DiskSnapshotDiff, DiskSnapshotInfo, DiskSnapshotStore, DuplicateGroup,
    MetricsHistoryStore, ProcessRangeSummary, ProcessRollupRow, RectBounds, TreemapRect,
    compute_squarified_treemap, find_duplicates,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
            "OVERVIEW",
            &[
                Self::Dest(Destination::Summary),
                Self::Dest(Destination::Performance),
                Self::Dest(Destination::SystemInfo),
            ],
        ),
        (
            "APPS & PROCESSES",
            &[
                Self::Dest(Destination::Processes),
                Self::Dest(Destination::InstalledApps),
                Self::Dest(Destination::Services),
                Self::Dest(Destination::Startup),
                Self::Dest(Destination::Users),
            ],
        ),
        (
            "STORAGE & NETWORK",
            &[
                Self::Dest(Destination::DiskSpace),
                Self::Dest(Destination::Connections),
                Self::WirelessRadar,
            ],
        ),
        (
            "HARDWARE & PRO TOOLS",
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
            Self::WirelessRadar => "Wireless & LAN Radar",
            Self::Honesty => "Honesty & Provenance",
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
        match s {
            "dashboard" | "summary" => Self::Dest(Destination::Summary),
            "performance" => Self::Dest(Destination::Performance),
            "processes" => Self::Dest(Destination::Processes),
            "system-info" => Self::Dest(Destination::SystemInfo),
            "startup" => Self::Dest(Destination::Startup),
            "users" => Self::Dest(Destination::Users),
            "services" => Self::Dest(Destination::Services),
            "power-and-freq" => Self::Dest(Destination::PowerAndFreq),
            "apple-silicon" => Self::Dest(Destination::AppleSilicon),
            "flight-recorder" => Self::Dest(Destination::FlightRecorder),
            "connections" => Self::Dest(Destination::Connections),
            "installed-apps" => Self::Dest(Destination::InstalledApps),
            "drivers" => Self::Dest(Destination::Drivers),
            "disk-space" => Self::Dest(Destination::DiskSpace),
            "benchmarks" => Self::Dest(Destination::Benchmarks),
            "settings" => Self::Dest(Destination::Settings),
            "wireless" | "radar" => Self::WirelessRadar,
            "honesty" => Self::Honesty,
            _ => Self::Dest(Destination::Summary),
        }
    }
}

#[derive(Clone, Copy)]
struct EqualColsState {
    width_q: i32,
    left_nat_h: f32,
    right_nat_h: f32,
}

#[derive(Clone, Copy)]
struct ActiveColScope {
    target_outer_h: Option<f32>,
    measured_outer_h: Option<f32>,
    card_count: usize,
}

fn active_col_scope_id() -> egui::Id {
    egui::Id::NULL.with("nexus_active_col_height_scope")
}

/// Renders two equal-width columns whose top-level cards equalize to the taller column's
/// natural height without ratcheting upward when content shrinks.
pub fn hig_columns_2_equal(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    left_fn: impl FnOnce(&mut egui::Ui),
    right_fn: impl FnOnce(&mut egui::Ui),
) {
    let mut left_fn = Some(left_fn);
    let mut right_fn = Some(right_fn);
    hig_columns_2_equal_idx(ui, id_salt, |col_ui, idx| {
        if idx == 0 {
            if let Some(f) = left_fn.take() {
                f(col_ui);
            }
        } else if let Some(f) = right_fn.take() {
            f(col_ui);
        }
    });
}

/// Index-dispatched variant of [`hig_columns_2_equal`] so callers with a single `&mut self`
/// borrow can render both columns without creating two conflicting closures.
pub fn hig_columns_2_equal_idx(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    mut draw_col: impl FnMut(&mut egui::Ui, usize),
) {
    let state_id = ui.make_persistent_id(id_salt);
    let cur_w_q = (ui.available_width() * 0.5).round() as i32;
    let prev = ui.ctx().data(|d| d.get_temp::<EqualColsState>(state_id));
    let target_h = prev
        .filter(|s| (s.width_q - cur_w_q).abs() <= 2)
        .map(|s| s.left_nat_h.max(s.right_nat_h));

    let scope_id = active_col_scope_id();
    let mut left_nat = 0.0_f32;
    let mut right_nat = 0.0_f32;
    ui.columns(2, |cols| {
        cols[0].ctx().data_mut(|d| {
            d.insert_temp(
                scope_id,
                ActiveColScope {
                    target_outer_h: target_h,
                    measured_outer_h: None,
                    card_count: 0,
                },
            );
        });
        let l_start = cols[0].cursor().min.y;
        draw_col(&mut cols[0], 0);
        let l_fallback = (cols[0].min_rect().max.y - l_start).max(0.0);
        let l_scope = cols[0].ctx().data_mut(|d| {
            let s = d.get_temp::<ActiveColScope>(scope_id);
            d.remove::<ActiveColScope>(scope_id);
            s
        });
        left_nat = l_scope
            .and_then(|s| (s.card_count == 1).then_some(s.measured_outer_h).flatten())
            .unwrap_or(l_fallback);

        let right_target_h = prev
            .filter(|s| (s.width_q - cur_w_q).abs() <= 2)
            .map(|s| s.right_nat_h.max(left_nat))
            .or(Some(left_nat));
        cols[1].ctx().data_mut(|d| {
            d.insert_temp(
                scope_id,
                ActiveColScope {
                    target_outer_h: right_target_h,
                    measured_outer_h: None,
                    card_count: 0,
                },
            );
        });
        let r_start = cols[1].cursor().min.y;
        draw_col(&mut cols[1], 1);
        let r_fallback = (cols[1].min_rect().max.y - r_start).max(0.0);
        let r_scope = cols[1].ctx().data_mut(|d| {
            let s = d.get_temp::<ActiveColScope>(scope_id);
            d.remove::<ActiveColScope>(scope_id);
            s
        });
        right_nat = r_scope
            .and_then(|s| (s.card_count == 1).then_some(s.measured_outer_h).flatten())
            .unwrap_or(r_fallback);
    });

    let next = EqualColsState {
        width_q: cur_w_q,
        left_nat_h: left_nat,
        right_nat_h: right_nat,
    };
    let changed = prev.is_none_or(|p| {
        (p.width_q - next.width_q).abs() > 2
            || (p.left_nat_h - next.left_nat_h).abs() > 1.0
            || (p.right_nat_h - next.right_nat_h).abs() > 1.0
    });
    ui.ctx().data_mut(|d| d.insert_temp(state_id, next));
    if changed {
        ui.ctx().request_repaint();
    }
}

/// Apple HIG inset grouped card container (`NSBox` / SwiftUI `GroupBox`).
pub fn hig_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let fill = ui.visuals().extreme_bg_color;
    let stroke = if ui.visuals().dark_mode {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 13))
    } else {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 18))
    };
    let margin = ui.style().spacing.window_margin;
    let pad_y = f32::from(margin.top) + f32::from(margin.bottom) + 2.0;
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(12))
        // Density card padding (spacing::apply_to_style puts it in window_margin).
        .inner_margin(margin)
        .show(ui, |ui| {
            let start_y = ui.cursor().min.y;
            let res = add_contents(ui);
            let nat_outer_h = (ui.min_rect().max.y - start_y).max(0.0) + pad_y;
            let scope_id = active_col_scope_id();
            let target_h = ui.ctx().data_mut(|d| {
                let mut scope = d.get_temp::<ActiveColScope>(scope_id)?;
                scope.card_count += 1;
                if scope.card_count == 1 {
                    scope.measured_outer_h = Some(nat_outer_h);
                }
                let target = (scope.card_count == 1)
                    .then_some(scope.target_outer_h)
                    .flatten();
                d.insert_temp(scope_id, scope);
                target
            });
            if let Some(th) = target_h
                && th > nat_outer_h + 0.5
            {
                ui.expand_to_include_y(start_y + (th - pad_y).max(0.0));
            }
            res
        })
}

/// Apple HIG card title + plain-English 1-line subtitle.
pub fn hig_card_header(ui: &mut egui::Ui, title: &str, subtitle: &str, _accent: Color32) {
    ui.label(
        RichText::new(title)
            .font(crate::theme::spacing::font_semibold(TEXT_SECTION))
            .color(ui.visuals().strong_text_color()),
    );
    if !subtitle.is_empty() {
        ui.label(
            RichText::new(subtitle)
                .font(FontId::proportional(TEXT_BODY))
                .color(ui.visuals().weak_text_color()),
        );
    }
    ui.add_space(6.0);
}

/// Apple HIG card header with title + right-aligned status pill above a wrapped subtitle.
pub fn hig_card_header_with_pill(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    pill_text: &str,
    pill_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(FontId::proportional(TEXT_SECTION))
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            hig_status_pill(ui, pill_text, pill_color);
        });
    });
    if !subtitle.is_empty() {
        ui.add(
            egui::Label::new(
                RichText::new(subtitle)
                    .font(FontId::proportional(TEXT_BODY))
                    .color(ui.visuals().weak_text_color()),
            )
            .wrap(),
        );
    }
    ui.add_space(6.0);
}

/// Apple HIG view title + calm 1-line plain-English explanation.
pub fn hig_view_header(ui: &mut egui::Ui, title: &str, subtitle: &str, _accent: Color32) {
    ui.label(
        RichText::new(title)
            .font(FontId::proportional(TEXT_TITLE))
            .strong()
            .color(ui.visuals().strong_text_color()),
    );
    if !subtitle.is_empty() {
        ui.label(
            RichText::new(subtitle)
                .font(FontId::proportional(TEXT_BODY))
                .color(ui.visuals().weak_text_color()),
        );
    }
    ui.add_space(8.0);
}

/// Apple HIG rounded semantic status pill badge.
pub fn hig_status_pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    let fill_alpha = if ui.visuals().dark_mode { 44 } else { 30 };
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), fill_alpha);
    let border = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 135);
    let rt = RichText::new(text)
        .font(FontId::proportional(TEXT_CAPTION))
        .strong()
        .color(color);
    let galley = egui::WidgetText::from(rt).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Small,
    );
    let pad = egui::vec2(8.0, 3.0);
    let size = galley.size() + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            fill,
            Stroke::new(1.0, border),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(rect.min + pad, galley, color);
    }
}

// ---- KDE scheme roles (UX plan step 6) ------------------------------------------------
// The active KDE scheme is published to the egui context once per frame, so charts and
// the HIG colour helpers read roles from the theme engine, never from per-view literals.

fn kde_scheme_id() -> egui::Id {
    egui::Id::NULL.with("nexus_kde_scheme")
}

pub fn publish_kde_scheme(ctx: &egui::Context, scheme: Option<crate::theme::kde::KdeScheme>) {
    ctx.data_mut(|d| {
        if let Some(s) = scheme {
            d.insert_temp(kde_scheme_id(), s);
        } else {
            d.remove::<crate::theme::kde::KdeScheme>(kde_scheme_id());
        }
    });
}

pub fn kde_scheme_of(ctx: &egui::Context) -> Option<crate::theme::kde::KdeScheme> {
    ctx.data(|d| d.get_temp(kde_scheme_id()))
}

pub fn rgb8(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Bar-chart canvas fill: View background under a KDE scheme, the Nexus ink otherwise.
pub fn chart_bar_canvas_bg(ui: &egui::Ui) -> Color32 {
    kde_scheme_of(ui.ctx())
        .map(|s| rgb8(s.view.background_normal))
        .unwrap_or(Color32::from_rgb(7, 10, 14))
}

/// Bar-chart grid line colour.
pub fn chart_bar_grid(ui: &egui::Ui) -> Color32 {
    kde_scheme_of(ui.ctx())
        .map(|s| rgb8(s.separator(0.2)))
        .unwrap_or(Color32::from_rgba_unmultiplied(120, 140, 160, 32))
}

/// Maps KDE roles onto egui `Visuals`: selection, links, widget states, striping, separators.
pub fn apply_kde_scheme_to_visuals(
    visuals: &mut egui::Visuals,
    scheme: Option<&crate::theme::kde::KdeScheme>,
) {
    let Some(s) = scheme else { return };
    let w = &s.window;
    let ink = rgb8(w.foreground_normal);
    let sep = Stroke::new(1.0, rgb8(s.separator(0.2)));
    visuals.panel_fill = rgb8(w.background_normal);
    visuals.window_fill = rgb8(w.background_normal);
    visuals.window_stroke = Stroke::new(1.0, rgb8(s.separator(0.2)));
    visuals.extreme_bg_color = rgb8(s.view.background_normal);
    visuals.faint_bg_color = rgb8(s.view.background_alternate);
    visuals.code_bg_color = rgb8(s.view.background_alternate);
    visuals.selection.bg_fill = rgb8(s.selection.background_normal);
    visuals.selection.stroke = Stroke::new(1.0, rgb8(s.selection.foreground_normal));
    visuals.hyperlink_color = rgb8(w.foreground_link);
    visuals.warn_fg_color = rgb8(w.foreground_neutral);
    visuals.error_fg_color = rgb8(w.foreground_negative);
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(rgb8(w.foreground_inactive));
    visuals.widgets.noninteractive.bg_fill = rgb8(w.background_normal);
    visuals.widgets.noninteractive.bg_stroke = sep;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, ink);
    visuals.widgets.inactive.bg_fill = rgb8(s.button.background_normal);
    visuals.widgets.inactive.weak_bg_fill = rgb8(s.button.background_normal);
    visuals.widgets.inactive.bg_stroke = sep;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, rgb8(s.button.foreground_normal));
    visuals.widgets.hovered.bg_fill = rgb8(s.button.background_normal);
    visuals.widgets.hovered.weak_bg_fill = rgb8(s.button.background_normal);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, rgb8(s.button.decoration_hover));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, rgb8(s.button.foreground_normal));
    visuals.widgets.active.bg_fill = rgb8(s.button.background_normal);
    visuals.widgets.active.weak_bg_fill = rgb8(s.button.background_normal);
    visuals.widgets.active.bg_stroke = Stroke::new(1.5, rgb8(s.button.decoration_focus));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, rgb8(s.button.foreground_active));
    visuals.widgets.open.bg_fill = rgb8(s.tooltip.background_normal);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, rgb8(s.tooltip.foreground_normal));
}

pub fn hig_green(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.foreground_positive);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(48, 209, 88)
    } else {
        Color32::from_rgb(21, 128, 61)
    }
}

pub fn hig_blue(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.decoration_focus);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(56, 166, 255)
    } else {
        Color32::from_rgb(0, 92, 197)
    }
}

pub fn hig_amber(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.foreground_neutral);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(255, 204, 56)
    } else {
        Color32::from_rgb(161, 98, 7)
    }
}

pub fn hig_red(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.foreground_negative);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(255, 85, 74)
    } else {
        Color32::from_rgb(185, 28, 28)
    }
}

pub fn hig_purple(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.foreground_visited);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(203, 114, 255)
    } else {
        Color32::from_rgb(126, 34, 206)
    }
}

pub fn hig_gray(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.foreground_inactive);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(186, 198, 214)
    } else {
        Color32::from_rgb(71, 85, 105)
    }
}

pub fn hig_secondary_text(ui: &egui::Ui) -> Color32 {
    if let Some(s) = kde_scheme_of(ui.ctx()) {
        return rgb8(s.window.foreground_inactive);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(194, 206, 222)
    } else {
        Color32::from_rgb(51, 65, 85)
    }
}

/// Configuration for [`draw_slim_permission_banner`].
pub struct SlimBannerSpec<'a> {
    pub id_salt: &'a str,
    pub badge: &'a str,
    pub badge_color: Color32,
    pub message: &'a str,
    pub action_label: Option<&'a str>,
    pub copy_cmd: Option<&'a str>,
    pub accent: Color32,
}

/// Slim, dismissible 1-line permission or privilege banner shown only when access is missing.
/// Returns `true` if the action button was clicked.
pub fn draw_slim_permission_banner(
    ui: &mut egui::Ui,
    spec: SlimBannerSpec<'_>,
    dismissed: &mut bool,
) -> bool {
    if *dismissed {
        return false;
    }
    let SlimBannerSpec {
        id_salt,
        badge,
        badge_color,
        message,
        action_label,
        copy_cmd,
        accent,
    } = spec;
    let mut action_clicked = false;
    let frame_bg = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(badge_color.r(), badge_color.g(), badge_color.b(), 18)
    } else {
        Color32::from_rgba_unmultiplied(badge_color.r(), badge_color.g(), badge_color.b(), 14)
    };
    let frame_stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(badge_color.r(), badge_color.g(), badge_color.b(), 80),
    );
    egui::Frame::new()
        .fill(frame_bg)
        .stroke(frame_stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                hig_status_pill(ui, badge, badge_color);
                ui.add(
                    egui::Label::new(
                        RichText::new(message)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().text_color()),
                    )
                    .truncate(),
                );
                if let Some(cmd) = copy_cmd {
                    let copy_id = ui.make_persistent_id(("slim_banner_copy", id_salt, cmd));
                    let now = ui.input(|i| i.time);
                    let copied = ui
                        .ctx()
                        .data(|d| d.get_temp::<f64>(copy_id))
                        .is_some_and(|t| (now - t) >= 0.0 && (now - t) < 1.5);
                    if copied {
                        ui.ctx().request_repaint_after(Duration::from_millis(250));
                    }
                    if ui
                        .small_button(
                            RichText::new(if copied { "Copied" } else { cmd })
                                .monospace()
                                .color(accent),
                        )
                        .on_hover_text(format!("Copy {cmd} to clipboard"))
                        .clicked()
                    {
                        ui.ctx().copy_text(cmd.to_string());
                        ui.ctx().data_mut(|d| d.insert_temp(copy_id, now));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        *dismissed = true;
                    }
                    if let Some(lbl) = action_label
                        && ui.small_button(RichText::new(lbl).strong()).clicked()
                    {
                        action_clicked = true;
                    }
                });
            });
        });
    action_clicked
}

/// Renders a clean striped two-column key-value table for System Info detail panes.
fn draw_striped_kv_grid(ui: &mut egui::Ui, id_salt: &str, rows: &[(&str, String)]) {
    egui::Grid::new(id_salt)
        .num_columns(2)
        .striped(true)
        .spacing([18.0, 6.0])
        .min_col_width(150.0)
        .show(ui, |ui| {
            let weak = ui.visuals().weak_text_color();
            for (k, v) in rows {
                ui.label(RichText::new(*k).color(weak));
                ui.add(egui::Label::new(RichText::new(v.as_str()).strong()).wrap());
                ui.end_row();
            }
        });
}

fn draw_hig_progress_bar(ui: &mut egui::Ui, width: f32, height: f32, frac: f32, fill: Color32) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width.max(40.0), height), egui::Sense::hover());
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

/// Opens a system settings or privacy pane deep link on macOS, Linux, or Windows.
pub fn open_macos_privacy_pane(pane_url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(pane_url)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(pane_url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", pane_url])
            .creation_flags(0x0800_0000)
            .spawn();
    }
}

/// Reveals the running application bundle or binary in Finder / File Explorer / file manager.
pub fn reveal_app_in_finder() {
    if let Ok(exe) = std::env::current_exe() {
        #[cfg(target_os = "macos")]
        {
            let target = exe
                .ancestors()
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
                .unwrap_or(exe.as_path());
            let _ = std::process::Command::new("/usr/bin/open")
                .args(["-R", &target.to_string_lossy()])
                .spawn();
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(parent) = exe.parent() {
                let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
            }
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", exe.display()))
                .creation_flags(0x0800_0000)
                .spawn();
        }
    }
}

/// Renders an inset monospace terminal command snippet with a 1-click `"Copy"` button and 2-second `"Copied!"` feedback.
pub fn draw_hig_command_box(ui: &mut egui::Ui, command: &str, id_salt: &str) {
    let copy_id = ui.make_persistent_id(("nexus_hig_cmd_copy", id_salt, command));
    let now = ui.input(|i| i.time);
    let copied_recently = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(copy_id))
        .is_some_and(|t| (now - t) >= 0.0 && (now - t) < 2.0);
    if copied_recently {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    let dark = ui.visuals().dark_mode;
    let box_bg = if dark {
        Color32::from_rgb(9, 13, 20)
    } else {
        Color32::from_rgb(238, 242, 248)
    };
    let box_border = if dark {
        Color32::from_rgba_unmultiplied(88, 166, 255, 96)
    } else {
        Color32::from_rgba_unmultiplied(0, 102, 214, 96)
    };
    let cmd_color = if dark {
        Color32::from_rgb(147, 197, 253)
    } else {
        Color32::from_rgb(15, 23, 42)
    };

    egui::Frame::new()
        .fill(box_bg)
        .stroke(Stroke::new(1.0, box_border))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("$")
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(hig_blue(ui)),
                );
                ui.label(
                    RichText::new(command)
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(cmd_color),
                );
                ui.add_space(6.0);
                let (btn_txt, btn_col) = if copied_recently {
                    ("Copied!", hig_green(ui))
                } else {
                    ("Copy", ui.visuals().strong_text_color())
                };
                let btn = egui::Button::new(
                    RichText::new(btn_txt)
                        .font(FontId::proportional(12.0))
                        .strong()
                        .color(btn_col),
                )
                .min_size(Vec2::new(64.0, 22.0));
                if ui
                    .add(btn)
                    .on_hover_text(format!("Copy {command} to clipboard"))
                    .clicked()
                {
                    ui.ctx().copy_text(command.to_string());
                    ui.ctx().data_mut(|d| d.insert_temp(copy_id, now));
                }
            });
        });
}

fn draw_numbered_step_row(ui: &mut egui::Ui, step_num: usize, step_text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(
            RichText::new(format!("{step_num}."))
                .font(FontId::proportional(13.0))
                .strong()
                .color(hig_blue(ui)),
        );
        let mut job = egui::text::LayoutJob::default();
        let strong_fmt = egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: ui.visuals().strong_text_color(),
            ..Default::default()
        };
        let body_fmt = egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: ui.visuals().text_color(),
            ..Default::default()
        };
        if let Some((first_word, rest)) = step_text.split_once(' ') {
            job.append(first_word, 0.0, strong_fmt);
            job.append(&format!(" {rest}"), 0.0, body_fmt);
        } else {
            job.append(step_text, 0.0, body_fmt);
        }
        ui.add(egui::Label::new(job).wrap());
    });
}

pub struct HigGuidanceCard<'a> {
    pub badge_text: &'a str,
    pub badge_color: Color32,
    pub headline: &'a str,
    pub summary: &'a str,
    pub steps: &'a [&'a str],
    pub command_snippet: Option<&'a str>,
    pub primary_button: Option<(&'a str, &'a str)>,
    pub show_reveal_app_button: bool,
    pub extra_action_button: Option<&'a str>,
}

impl<'a> HigGuidanceCard<'a> {
    pub fn draw(&self, ui: &mut egui::Ui) -> bool {
        let mut extra_clicked = false;
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                hig_status_pill(ui, self.badge_text, self.badge_color);
                ui.label(
                    RichText::new(self.headline)
                        .font(FontId::proportional(15.0))
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(extra_lbl) = self.extra_action_button
                        && ui
                            .button(
                                RichText::new(extra_lbl)
                                    .font(FontId::proportional(12.5))
                                    .strong(),
                            )
                            .clicked()
                    {
                        extra_clicked = true;
                    }
                    if self.show_reveal_app_button
                        && ui
                            .button(
                                RichText::new(
                                    HostPlatform::current().reveal_in_file_manager_label(),
                                )
                                .font(FontId::proportional(12.5))
                                .strong(),
                            )
                            .on_hover_text("Show Nexus System Monitor in your file manager")
                            .clicked()
                    {
                        reveal_app_in_finder();
                    }
                    if let Some((btn_label, pane_url)) = self.primary_button
                        && ui
                            .button(
                                RichText::new(btn_label)
                                    .font(FontId::proportional(12.5))
                                    .strong(),
                            )
                            .on_hover_text(format!("Open macOS System Settings ({pane_url})"))
                            .clicked()
                    {
                        open_macos_privacy_pane(pane_url);
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(self.summary)
                    .font(FontId::proportional(13.0))
                    .color(ui.visuals().text_color()),
            );
            if !self.steps.is_empty() {
                ui.add_space(6.0);
                for (idx, step) in self.steps.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(2.0);
                    }
                    draw_numbered_step_row(ui, idx + 1, step);
                }
            }
            if let Some(cmd) = self.command_snippet {
                ui.add_space(6.0);
                draw_hig_command_box(ui, cmd, self.headline);
            }
        });
        extra_clicked
    }
}

/// Renders a guided Apple HIG permission & scope notice card with 1-click System Settings action buttons,
/// numbered step instructions, and an optional interactive copyable terminal command box.
#[allow(clippy::too_many_arguments)]
pub fn draw_permission_guidance_card(
    ui: &mut egui::Ui,
    badge_text: &str,
    badge_color: Color32,
    headline: &str,
    summary: &str,
    steps: &[&str],
    command_snippet: Option<&str>,
    primary_button: Option<(&str, &str)>,
    show_reveal_app_button: bool,
    extra_action_button: Option<&str>,
) -> bool {
    HigGuidanceCard {
        badge_text,
        badge_color,
        headline,
        summary,
        steps,
        command_snippet,
        primary_button,
        show_reveal_app_button,
        extra_action_button,
    }
    .draw(ui)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorWheelTarget {
    Accent,
    TextAccent,
    WindowBg,
    SurfaceBg,
    SidebarBg,
}

impl ColorWheelTarget {
    pub const ALL: [Self; 5] = [
        Self::Accent,
        Self::TextAccent,
        Self::WindowBg,
        Self::SurfaceBg,
        Self::SidebarBg,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Accent => "Accent",
            Self::TextAccent => "Text Accent",
            Self::WindowBg => "Window Bg",
            Self::SurfaceBg => "Surface Bg",
            Self::SidebarBg => "Sidebar Bg",
        }
    }

    pub fn get_rgb(self, meta: &ThemePresetMetadata) -> [f32; 3] {
        match self {
            Self::Accent => meta.accent_srgb,
            Self::TextAccent => meta.text_accent_srgb,
            Self::WindowBg => meta.window_bg_srgb,
            Self::SurfaceBg => meta.surface_bg_srgb,
            Self::SidebarBg => meta.sidebar_bg_srgb,
        }
    }

    pub fn set_rgb(self, meta: &mut ThemePresetMetadata, rgb: [f32; 3]) {
        let hex = CompactString::from(rgb_to_hex(rgb));
        match self {
            Self::Accent => {
                meta.accent_srgb = rgb;
                meta.accent_hex = hex;
            }
            Self::TextAccent => {
                meta.text_accent_srgb = rgb;
                meta.text_accent_hex = hex;
            }
            Self::WindowBg => {
                meta.window_bg_srgb = rgb;
                meta.window_bg_hex = hex;
            }
            Self::SurfaceBg => {
                meta.surface_bg_srgb = rgb;
                meta.surface_bg_hex = hex;
            }
            Self::SidebarBg => {
                meta.sidebar_bg_srgb = rgb;
                meta.sidebar_bg_hex = hex;
            }
        }
    }
}

pub struct ColorWheelState {
    pub target: ColorWheelTarget,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub hex_buf: String,
    pub preset_name_buf: String,
    wheel_tex: Option<egui::TextureHandle>,
    last_v: f32,
}

impl Default for ColorWheelState {
    fn default() -> Self {
        Self::new()
    }
}

impl ColorWheelState {
    pub fn new() -> Self {
        let meta = CrystalGlassPreset::CrystalGlass.metadata();
        let (h, s, v) = rgb_to_hsv(
            meta.accent_srgb[0],
            meta.accent_srgb[1],
            meta.accent_srgb[2],
        );
        Self {
            target: ColorWheelTarget::Accent,
            h,
            s,
            v,
            hex_buf: rgb_to_hex(meta.accent_srgb),
            preset_name_buf: "My Custom Theme".to_string(),
            wheel_tex: None,
            last_v: -1.0,
        }
    }

    pub fn sync_from_meta(&mut self, meta: &ThemePresetMetadata) {
        let rgb = self.target.get_rgb(meta);
        let (h, s, v) = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
        self.h = h;
        self.s = s;
        self.v = v;
        self.hex_buf = rgb_to_hex(rgb);
    }

    fn ensure_wheel_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        if self.wheel_tex.is_none() || (self.v - self.last_v).abs() > 0.02 {
            const DIM: usize = 144;
            let radius = (DIM as f32) * 0.5;
            let mut pixels = vec![Color32::TRANSPARENT; DIM * DIM];
            for y in 0..DIM {
                for x in 0..DIM {
                    let dx = (x as f32 + 0.5) - radius;
                    let dy = (y as f32 + 0.5) - radius;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist <= radius {
                        let angle = dy.atan2(dx).to_degrees().rem_euclid(360.0);
                        let sat = (dist / radius).clamp(0.0, 1.0);
                        let rgb = hsv_to_rgb(angle, sat, self.v.clamp(0.05, 1.0));
                        let edge_aa = ((radius - dist).clamp(0.0, 1.2) / 1.2 * 255.0) as u8;
                        pixels[y * DIM + x] = Color32::from_rgba_unmultiplied(
                            (rgb[0] * 255.0) as u8,
                            (rgb[1] * 255.0) as u8,
                            (rgb[2] * 255.0) as u8,
                            edge_aa,
                        );
                    }
                }
            }
            let image = egui::ColorImage::new([DIM, DIM], pixels);
            let tex = ctx.load_texture("nexus_hsv_wheel", image, egui::TextureOptions::LINEAR);
            self.last_v = self.v;
            return self.wheel_tex.insert(tex);
        }
        if let Some(ref tex) = self.wheel_tex {
            return tex;
        }
        let image = egui::ColorImage::new([1, 1], vec![Color32::BLACK]);
        let tex = ctx.load_texture("nexus_hsv_wheel", image, egui::TextureOptions::LINEAR);
        self.wheel_tex.insert(tex)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_hsv_color_wheel(
    ui: &mut egui::Ui,
    theme: &mut ThemeEngine,
    state: &mut ColorWheelState,
    saved_custom_presets: &mut Vec<ThemePresetMetadata>,
    preset_json_buf: &mut String,
    status_out: &mut String,
    accent: Color32,
) -> bool {
    let mut dirty = false;
    hig_card_header(
        ui,
        "Interactive Color Wheel & Custom Preset Studio",
        "Customize accent, text, window, surface, and sidebar colors or save your own theme.",
        accent,
    );

    ui.horizontal_wrapped(|ui| {
        ui.label("Target:");
        for tgt in ColorWheelTarget::ALL {
            if ui
                .selectable_label(state.target == tgt, tgt.label())
                .clicked()
            {
                state.target = tgt;
                let meta = theme.active_preset_metadata();
                state.sync_from_meta(&meta);
            }
        }
    });

    ui.horizontal(|ui| {
        let tex_id = state.ensure_wheel_texture(ui.ctx()).id();
        let wheel_side = (ui.available_width() * 0.34).clamp(96.0, 144.0);
        let wheel_size = Vec2::splat(wheel_side);
        let (wheel_rect, wheel_resp) =
            ui.allocate_exact_size(wheel_size, egui::Sense::click_and_drag());
        if (wheel_resp.dragged() || wheel_resp.clicked())
            && let Some(pos) = wheel_resp.interact_pointer_pos()
        {
            let center = wheel_rect.center();
            let radius = wheel_rect.width() * 0.5;
            let dx = pos.x - center.x;
            let dy = pos.y - center.y;
            let dist = (dx * dx + dy * dy).sqrt().min(radius);
            state.h = dy.atan2(dx).to_degrees().rem_euclid(360.0);
            state.s = (dist / radius).clamp(0.0, 1.0);
            state.hex_buf = rgb_to_hex(hsv_to_rgb(state.h, state.s, state.v));
        }

        let painter = ui.painter_at(wheel_rect);
        painter.image(
            tex_id,
            wheel_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let rad = state.h.to_radians();
        let r_px = state.s * (wheel_rect.width() * 0.5);
        let cursor_pos = Pos2::new(
            wheel_rect.center().x + rad.cos() * r_px,
            wheel_rect.center().y + rad.sin() * r_px,
        );
        painter.circle_stroke(cursor_pos, 5.5, Stroke::new(2.0, Color32::WHITE));
        painter.circle_stroke(cursor_pos, 3.5, Stroke::new(1.5, Color32::BLACK));

        // Vertical Brightness (Value) strip
        let (val_rect, val_resp) =
            ui.allocate_exact_size(Vec2::new(18.0, wheel_side), egui::Sense::click_and_drag());
        if (val_resp.dragged() || val_resp.clicked())
            && let Some(pos) = val_resp.interact_pointer_pos()
        {
            state.v = (1.0 - ((pos.y - val_rect.min.y) / val_rect.height())).clamp(0.0, 1.0);
            state.hex_buf = rgb_to_hex(hsv_to_rgb(state.h, state.s, state.v));
        }
        let top_rgb = hsv_to_rgb(state.h, state.s, 1.0);
        let top_c = srgb_to_color32(top_rgb);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(val_rect.left_top(), top_c);
        mesh.colored_vertex(val_rect.right_top(), top_c);
        mesh.colored_vertex(val_rect.left_bottom(), Color32::BLACK);
        mesh.colored_vertex(val_rect.right_bottom(), Color32::BLACK);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.painter().rect_stroke(
            val_rect,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::from_gray(110)),
            StrokeKind::Inside,
        );
        let vy = val_rect.min.y + (1.0 - state.v) * val_rect.height();
        ui.painter().line_segment(
            [
                Pos2::new(val_rect.min.x - 2.0, vy),
                Pos2::new(val_rect.max.x + 2.0, vy),
            ],
            Stroke::new(2.0, Color32::WHITE),
        );

        ui.vertical(|ui| {
            let cur_rgb = hsv_to_rgb(state.h, state.s, state.v);
            let (sw_rect, _) = ui.allocate_exact_size(Vec2::new(48.0, 24.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(sw_rect, CornerRadius::same(4), srgb_to_color32(cur_rgb));
            ui.painter().rect_stroke(
                sw_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, Color32::WHITE),
                StrokeKind::Inside,
            );
            ui.label(format!(
                "H:{:.0} S:{:.0}% V:{:.0}%",
                state.h,
                state.s * 100.0,
                state.v * 100.0
            ));
            ui.horizontal(|ui| {
                ui.label("Hex:");
                if ui
                    .add(egui::TextEdit::singleline(&mut state.hex_buf).desired_width(76.0))
                    .changed()
                    && let Some(rgba) = parse_hex_rgba(&state.hex_buf)
                {
                    let (h, s, v) = rgb_to_hsv(rgba[0], rgba[1], rgba[2]);
                    state.h = h;
                    state.s = s;
                    state.v = v;
                }
            });
            if ui.button("Apply Color to Active Theme").clicked() {
                let mut meta = theme.active_preset_metadata();
                state.target.set_rgb(&mut meta, cur_rgb);
                if meta.id == theme.glass_preset.metadata().id {
                    meta.id = CompactString::from(format!("{}-custom", meta.id));
                    meta.name = CompactString::from(format!("{} (Custom)", meta.name));
                }
                theme.custom_preset = Some(meta);
                if let Ok(j) = theme.export_active_preset_json() {
                    *preset_json_buf = j;
                }
                *status_out = format!(
                    "Applied {} color {} to active theme.",
                    state.target.label(),
                    state.hex_buf
                );
                dirty = true;
            }
            if ui.button("Reset to Built-In Preset").clicked() {
                theme.custom_preset = None;
                let meta = theme.active_preset_metadata();
                state.sync_from_meta(&meta);
                if let Ok(j) = theme.export_active_preset_json() {
                    *preset_json_buf = j;
                }
                *status_out = format!("Reset to built-in preset '{}'.", meta.name);
                dirty = true;
            }
        });
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Preset Name:");
        let name_w = (ui.available_width() - 160.0).clamp(96.0, 150.0);
        ui.add(egui::TextEdit::singleline(&mut state.preset_name_buf).desired_width(name_w));
        if ui.button("Save as Named Preset").clicked() {
            let clean_name = state.preset_name_buf.trim();
            if !clean_name.is_empty() {
                let mut meta = theme.active_preset_metadata();
                let slug = clean_name
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect::<String>();
                meta.id = CompactString::from(format!("custom-{slug}"));
                meta.name = CompactString::from(clean_name);
                if let Some(existing) = saved_custom_presets.iter_mut().find(|p| p.id == meta.id) {
                    *existing = meta.clone();
                } else {
                    saved_custom_presets.push(meta.clone());
                }
                theme.custom_preset = Some(meta);
                if let Ok(j) = theme.export_active_preset_json() {
                    *preset_json_buf = j;
                }
                *status_out = format!("Saved custom preset '{}'.", clean_name);
                dirty = true;
            }
        }
    });

    if !saved_custom_presets.is_empty() {
        ui.label(RichText::new("Saved Custom Presets:").small().strong());
        let mut delete_idx: Option<usize> = None;
        for (idx, cp) in saved_custom_presets.iter().enumerate() {
            ui.horizontal(|ui| {
                let (sw, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    sw,
                    CornerRadius::same(2),
                    srgb_to_color32(cp.accent_srgb),
                );
                let active = theme.custom_preset.as_ref().is_some_and(|c| c.id == cp.id);
                if ui
                    .selectable_label(active, format!("{} ({})", cp.name, cp.accent_hex))
                    .clicked()
                {
                    theme.custom_preset = Some(cp.clone());
                    theme.nexusglass_enabled =
                        cp.is_glass_enabled && !theme.os_reduced_transparency;
                    state.sync_from_meta(cp);
                    dirty = true;
                }
                if ui.small_button("x").clicked() {
                    delete_idx = Some(idx);
                }
            });
        }
        if let Some(di) = delete_idx {
            saved_custom_presets.remove(di);
            dirty = true;
        }
    }

    dirty
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskSubTab {
    Visualizer,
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
    #[default]
    WifiSpectrum,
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

#[derive(Debug, Clone, Default)]
pub struct ProcessSparklineHistory {
    pub cpu: VecDeque<f32>,
    pub mem_mib: VecDeque<f32>,
}

impl ProcessSparklineHistory {
    pub fn push(&mut self, cpu_pct: f64, mem_mib: f64) {
        use crate::process_details::{HISTORY_SAMPLES, push_bounded_f32};
        push_bounded_f32(&mut self.cpu, cpu_pct, HISTORY_SAMPLES);
        push_bounded_f32(&mut self.mem_mib, mem_mib, HISTORY_SAMPLES);
    }
}

/// Scalar sample type supported by sparkline renderers (`f32` and `f64`).
pub trait SparklineScalar: Copy {
    fn as_f64(self) -> f64;
}

impl SparklineScalar for f32 {
    #[inline]
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl SparklineScalar for f64 {
    #[inline]
    fn as_f64(self) -> f64 {
        self
    }
}

/// History line in chart colours: View background for the track, the focus colour for the line.
/// Under a KDE scheme these are the scheme roles. `scale_100` pins the top to 100.
pub fn draw_history_line<T: SparklineScalar>(
    ui: &mut egui::Ui,
    values: &VecDeque<T>,
    size: Vec2,
    scale_100: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(3), chart_bar_canvas_bg(ui));
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, chart_bar_grid(ui)),
    );
    if values.len() >= 2 {
        let y_max = if scale_100 {
            100.0
        } else {
            values.iter().map(|v| v.as_f64()).fold(1.0_f64, f64::max)
        };
        let n = values.len();
        let pts: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let nx = (i as f32) / ((n - 1) as f32);
                let ny = (v.as_f64() / y_max).clamp(0.0, 1.0) as f32;
                Pos2::new(
                    rect.min.x + nx * rect.width(),
                    rect.max.y - ny * rect.height(),
                )
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.4, hig_blue(ui))));
    }
    resp
}

/// Compact Crystal Glass sparkline for `VecDeque<f32>` history buffers.
pub fn draw_mini_sparkline_f32(
    ui: &mut egui::Ui,
    values: &VecDeque<f32>,
    size: Vec2,
    scale_100: bool,
    color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let track = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 12)
    };
    painter.rect_filled(rect, CornerRadius::same(4), track);
    if values.len() >= 2 {
        let y_max = if scale_100 {
            100.0_f32
        } else {
            values
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(1.0_f32, f32::max)
                .max(1e-3)
        };
        let n = values.len();
        let pts: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let nx = (i as f32) / ((n - 1) as f32);
                let val = if v.is_finite() { v.max(0.0) } else { 0.0 };
                let ny = (val / y_max).clamp(0.0, 1.0);
                Pos2::new(
                    rect.min.x + nx * rect.width(),
                    rect.max.y - 1.5 - ny * (rect.height() - 3.0),
                )
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
    }
    resp
}

/// Formats a Unix epoch timestamp (seconds) as `YYYY-MM-DD HH:MM:SS UTC`.
pub fn format_unix_timestamp_utc(ts_secs: i64) -> String {
    let days = ts_secs.div_euclid(86_400);
    let secs_of_day = ts_secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02} UTC")
}

/// Maps a snapshot's interned provenance source id into a concise UI badge label.
pub fn provenance_badge_label(
    snap: &SystemSnapshot,
    source: nexus_core::SourceId,
    fallback: &str,
) -> &'static str {
    match snap.source_name(source) {
        "macos.cpu.host_processor_info" | "macos.cpu.sysctl" => "Mach + IOReport",
        "macos.memory.host_statistics64" | "macos.memory.sysctl" => "Mach vm_statistics64",
        "macos.disk.ioblockstoragedriver" | "macos.disk.statfs" => "IOKit BlockStorage",
        "macos.net.sysctl_iflist2" => "sysctl / if_data",
        "macos.gpu.ioaccelerator" => "IOReport GPU",
        "macos.power.ioreport.energy_model" | "macos.power.ioreg.power_telemetry" => {
            "IOReport Energy"
        }
        "macos.thermal.applesmc" => "AppleSMC",
        "macos.thermal.iopm" | "macos.thermal.darwin_notify" => "AppleSMC / IOPM",
        "windows.win32.system_times" => "Win32 GetSystemTimes",
        "windows.win32.global_memory_status" => "Win32 GlobalMemoryStatusEx",
        "windows.ioctl.disk_performance" | "windows.win32.disk_free_space" => {
            "Win32 IOCTL_DISK_PERFORMANCE"
        }
        "windows.iphlpapi.if_table2" => "Win32 GetIfTable2",
        "windows.nvml.gpu" => "NVML",
        "windows.d3dkmt.gpu" => "D3DKMT",
        "windows.win32.power_information" => "Win32 PowerInfo",
        "windows.wmi.thermal" => "WMI Thermal",
        "linux.proc.stat" | "linux.sysfs.cpufreq" => "procfs / cpufreq",
        "linux.proc.meminfo" | "linux.proc.pressure_memory" => "procfs / meminfo",
        "linux.proc.diskstats" | "linux.disk.statvfs" => "procfs / diskstats",
        "linux.proc.net_dev" => "procfs / net_dev",
        "linux.sysfs.drm" | "linux.nvidia-smi" => "DRM / NVML",
        "linux.sysfs.hwmon" | "linux.sysfs.thermal" => "sysfs hwmon",
        "linux.sysfs.power_supply" => "sysfs power_supply",
        _ => match fallback {
            "Mach + IOReport" => "Mach + IOReport",
            "Mach vm_statistics64" => "Mach vm_statistics64",
            "IOKit BlockStorage" => "IOKit BlockStorage",
            "sysctl / if_data" => "sysctl / if_data",
            "IOReport GPU" => "IOReport GPU",
            "IOReport ANE" => "IOReport ANE",
            "IOReport Energy" => "IOReport Energy",
            "AppleSMC" => "AppleSMC",
            _ => "System Collector",
        },
    }
}

pub fn draw_inline_sparkline<T: SparklineScalar>(
    ui: &mut egui::Ui,
    values: &VecDeque<T>,
    scale_100: bool,
    label: &str,
    accent: Color32,
) {
    draw_inline_sparkline_w(ui, 62.0, values, scale_100, label, accent);
}

pub fn draw_inline_sparkline_w<T: SparklineScalar>(
    ui: &mut egui::Ui,
    spark_w: f32,
    values: &VecDeque<T>,
    scale_100: bool,
    label: &str,
    accent: Color32,
) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(spark_w, 14.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let track = if ui.visuals().dark_mode {
            Color32::from_rgb(12, 16, 24)
        } else {
            Color32::from_rgb(232, 236, 242)
        };
        painter.rect_filled(rect, CornerRadius::same(3), track);
        if values.len() >= 2 {
            let y_max = if scale_100 {
                100.0
            } else {
                values
                    .iter()
                    .map(|v| v.as_f64())
                    .fold(1.0_f64, f64::max)
                    .max(1.0)
            };
            let n = values.len();
            let mut pts = Vec::with_capacity(n);
            for (i, &v) in values.iter().enumerate() {
                let nx = (i as f32) / ((n - 1) as f32);
                let ny = (v.as_f64() / y_max).clamp(0.0, 1.0) as f32;
                pts.push(Pos2::new(
                    rect.min.x + nx * rect.width(),
                    rect.max.y - ny * rect.height(),
                ));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(1.4, accent)));
        }
        ui.label(label);
    });
}

pub fn draw_inline_hbar(ui: &mut egui::Ui, frac: f32, label: &str, accent: Color32) {
    draw_inline_hbar_w(ui, 56.0, frac, label, accent);
}

pub fn draw_inline_hbar_w(ui: &mut egui::Ui, bar_w: f32, frac: f32, label: &str, accent: Color32) {
    ui.horizontal(|ui| {
        draw_hig_progress_bar(ui, bar_w, 8.0, frac, accent);
        ui.label(label);
    });
}

pub fn draw_configure_columns_panel(
    ui: &mut egui::Ui,
    salt: &str,
    columns: &mut Vec<TableColumnConfig>,
    defaults_fn: fn() -> Vec<TableColumnConfig>,
    accent: Color32,
) -> bool {
    let mut dirty = false;
    hig_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Configure Columns & Cell Display Styles")
                    .font(FontId::proportional(14.0))
                    .strong()
                    .color(ui.visuals().strong_text_color()),
            );
            let _ = accent;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Reset Defaults").clicked() {
                    *columns = defaults_fn();
                    dirty = true;
                }
            });
        });
        ui.add_space(4.0);
        let len = columns.len();
        let mut move_up: Option<usize> = None;
        let mut move_down: Option<usize> = None;
        for (i, col) in columns.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(i > 0, egui::Button::new("↑").small())
                    .clicked()
                {
                    move_up = Some(i);
                }
                if ui
                    .add_enabled(i + 1 < len, egui::Button::new("↓").small())
                    .clicked()
                {
                    move_down = Some(i);
                }
                let mut visible = col.style != ColumnDisplayStyle::Hidden;
                if ui.checkbox(&mut visible, col.label.as_str()).changed() {
                    col.style = if visible {
                        ColumnDisplayStyle::TextOnly
                    } else {
                        ColumnDisplayStyle::Hidden
                    };
                    dirty = true;
                }
                egui::ComboBox::from_id_salt(format!("{salt}_{}", col.id))
                    .selected_text(col.style.label())
                    .show_ui(ui, |ui| {
                        for &st in ColumnDisplayStyle::allowed_for(col.is_percentage) {
                            if ui
                                .selectable_value(&mut col.style, st, st.label())
                                .changed()
                            {
                                dirty = true;
                            }
                        }
                    });
            });
        }
        if let Some(i) = move_up {
            columns.swap(i, i - 1);
            dirty = true;
        }
        if let Some(i) = move_down {
            columns.swap(i, i + 1);
            dirty = true;
        }
    });
    dirty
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
            wireless_radar_tab: WirelessRadarTab::WifiSpectrum,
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
        if self.telemetry_req_tx.is_some() {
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
        if let Some(apps) = self
            .apps_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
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
        if let Some(drivers) = self
            .drivers_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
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

    pub fn ensure_loaded_sync_for_view(&mut self, view: GuiView) {
        self.poll_async_workers();
        match view {
            GuiView::Dest(Destination::Services) if self.services.is_empty() => {
                self.services = list_services();
            }
            GuiView::Dest(Destination::Startup) if self.startup_items.is_empty() => {
                self.startup_items = list_startup_items();
            }
            GuiView::Dest(Destination::Connections) if self.connections.is_empty() => {
                let conns = list_network_connections();
                self.record_traffic(&conns);
                self.connections = conns;
            }
            GuiView::Dest(Destination::DiskSpace) if self.volumes.is_empty() => {
                self.volumes = collect_mounted_volumes();
            }
            GuiView::Dest(Destination::SystemInfo) => {
                let _ = self.ensure_hardware();
                if self.volumes.is_empty() {
                    self.volumes = collect_mounted_volumes();
                }
                self.refresh_health_trends();
            }
            GuiView::Dest(Destination::Users) if self.users.is_empty() => {
                self.users = collect_users();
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

    /// Applies screenshot privacy redaction (`192.0.2.10`, `workstation-demo`) to cached metadata.
    pub fn apply_screenshot_redaction(&mut self) {
        self.screenshot_redact = true;
        self.primary_ip = Some("192.0.2.10".to_string());
        self.subnet_input = "192.0.2.0/24".to_string();
        if let Some(hw) = self.hardware.as_mut() {
            hw.to_mut().hostname = CompactString::const_new("workstation-demo");
        }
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

fn service_scope_label(svc: &ServiceEntry) -> &str {
    if !svc.user_account.is_empty() {
        return svc.user_account.as_str();
    }
    if svc.name.starts_with("com.apple.") {
        if HostPlatform::current().is_macos() {
            "Apple System"
        } else {
            "OS System"
        }
    } else if svc.binary_path.starts_with("/Library/") {
        "System Daemon"
    } else if svc.name.starts_with("application.") || svc.binary_path.contains("/Users/") {
        "User App / Agent"
    } else {
        "User Session"
    }
}

pub fn draw_services_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    status_out: &mut String,
    accent: Color32,
) {
    if cache.services.is_empty() {
        cache.services = list_services();
    }
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        match plat {
            HostPlatform::MacOs => "Background Services & Launch Daemons",
            HostPlatform::Windows => "Background Services & Windows SCM",
            HostPlatform::Linux => "Background Services & systemd Units",
        },
        match plat {
            HostPlatform::MacOs => {
                "Inspect active macOS launchd daemons and agents, and filter by runtime state. Read-only."
            }
            HostPlatform::Windows => {
                "Inspect registered Windows Service Control Manager (SCM) services, and filter by runtime state. Read-only."
            }
            HostPlatform::Linux => {
                "Inspect registered Linux systemd service units, and filter by runtime state. Read-only."
            }
        },
        accent,
    );

    let total_services = cache.services.len();
    let running_count = cache
        .services
        .iter()
        .filter(|s| s.state == ServiceState::Running)
        .count();
    let stopped_count = total_services.saturating_sub(running_count);

    let query = cache.service_filter.trim().to_ascii_lowercase();
    let mut chosen: Option<ServiceRowAction> = None;

    let visible: Vec<ServiceEntry> = cache
        .services
        .iter()
        .filter(|s| {
            (query.is_empty()
                || s.name.to_ascii_lowercase().contains(&query)
                || s.binary_path.to_ascii_lowercase().contains(&query))
                && cache.service_state_filter.is_none_or(|st| s.state == st)
        })
        .take(80)
        .cloned()
        .collect();
    let order: Vec<String> = visible.iter().map(|s| s.name.to_string()).collect();
    cache.service_selection.prune(&order);

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.service_filter)
                    .hint_text("Filter by service label or binary path...")
                    .desired_width(220.0),
            );
            ui.separator();
            for (filter_opt, label) in [
                (None, format!("All ({total_services})")),
                (
                    Some(ServiceState::Running),
                    format!("Running ({running_count})"),
                ),
                (
                    Some(ServiceState::Stopped),
                    format!("Stopped / On-Demand ({stopped_count})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.service_state_filter == filter_opt, label)
                    .clicked()
                {
                    cache.service_state_filter = filter_opt;
                }
            }
            ui.separator();
            if ui.button("Refresh").clicked() {
                cache.services = list_services();
            }
            if plat.is_macos()
                && ui
                    .small_button("Login Items...")
                    .on_hover_text(
                        "Open macOS System Settings › General › Login Items & Extensions",
                    )
                    .clicked()
            {
                open_macos_privacy_pane(
                    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                );
            }
        });
        ui.add_space(SPACE_SM);

        // Selection toolbar: read-only actions on the selected service.
        let selected_name = cache.service_selection.primary().cloned();
        let selected_svc = selected_name
            .as_ref()
            .and_then(|n| visible.iter().find(|s| s.name.as_str() == n.as_str()));
        ui.horizontal_wrapped(|ui| {
            let has_sel = selected_svc.is_some();
            let has_path = selected_svc.is_some_and(|s| !s.binary_path.is_empty());
            ui.label(
                RichText::new(if has_sel {
                    "1 selected"
                } else {
                    "No selection"
                })
                .font(FontId::proportional(TEXT_CAPTION))
                .color(ui.visuals().weak_text_color()),
            );
            for act in ServiceRowAction::ALL {
                let enabled = if act == ServiceRowAction::CopyName {
                    has_sel
                } else {
                    has_path
                };
                if ui
                    .add_enabled(enabled, egui::Button::new(act.label()))
                    .clicked()
                {
                    chosen = Some(act);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                hig_status_pill(
                    ui,
                    &format!("{} shown", visible.len()),
                    if visible.is_empty() {
                        hig_gray(ui)
                    } else {
                        accent
                    },
                );
            });
        });
        ui.add_space(SPACE_SM);

        if visible.is_empty() {
            ui.label(
                RichText::new("No services match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("services_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_LG).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("services_table")
                        .num_columns(5)
                        .striped(true)
                        .spacing([SPACE_MD, SPACE_XS])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Service Label").strong());
                            ui.label(RichText::new("Status").strong());
                            ui.label(RichText::new("Startup").strong());
                            ui.label(RichText::new("PID").strong());
                            ui.label(RichText::new("Scope").strong());
                            ui.end_row();

                            let mods = ui.input(|i| crate::selection::ClickMods {
                                range: i.modifiers.shift,
                                toggle: i.modifiers.command,
                            });
                            for svc in &visible {
                                let is_sel =
                                    cache.service_selection.contains(&svc.name.to_string());
                                let lbl_resp = ui.add(
                                    egui::Button::selectable(is_sel, svc.name.as_str())
                                        .frame_when_inactive(false),
                                );
                                let lbl_resp = if svc.binary_path.is_empty() {
                                    lbl_resp
                                } else {
                                    lbl_resp.on_hover_text(format!("Binary: {}", svc.binary_path))
                                };
                                if lbl_resp.clicked() {
                                    cache.service_selection.click(
                                        &svc.name.to_string(),
                                        mods,
                                        &order,
                                    );
                                }
                                if lbl_resp.secondary_clicked() {
                                    cache
                                        .service_selection
                                        .context_target(&svc.name.to_string(), &order);
                                }
                                lbl_resp.context_menu(|ui| {
                                    for act in ServiceRowAction::ALL {
                                        let enabled = act == ServiceRowAction::CopyName
                                            || !svc.binary_path.is_empty();
                                        if ui
                                            .add_enabled(enabled, egui::Button::new(act.label()))
                                            .clicked()
                                        {
                                            chosen = Some(act);
                                            ui.close();
                                        }
                                    }
                                });
                                let (badge_txt, badge_col) = match svc.state {
                                    ServiceState::Running => ("Running", hig_green(ui)),
                                    ServiceState::Stopped => match svc.start_type {
                                        ServiceStartType::Automatic
                                        | ServiceStartType::AutomaticDelayed
                                        | ServiceStartType::Manual => ("Loaded", hig_blue(ui)),
                                        _ => ("Stopped", hig_gray(ui)),
                                    },
                                    ServiceState::Paused
                                    | ServiceState::StartPending
                                    | ServiceState::StopPending => {
                                        (svc.state.as_str(), hig_amber(ui))
                                    }
                                    ServiceState::Unknown => ("Unknown", hig_gray(ui)),
                                };
                                hig_status_pill(ui, badge_txt, badge_col);
                                ui.label(svc.start_type.as_str());
                                ui.label(
                                    svc.pid.map_or_else(|| "—".to_string(), |p| p.to_string()),
                                );
                                ui.label(
                                    RichText::new(service_scope_label(svc))
                                        .color(ui.visuals().weak_text_color()),
                                );
                                ui.end_row();
                            }
                        });
                });
        }
    });

    if let Some(act) = chosen
        && let Some(name) = cache.service_selection.primary().cloned()
        && let Some(svc) = cache.services.iter().find(|s| s.name.as_str() == name)
    {
        match act {
            ServiceRowAction::CopyName => {
                ui.ctx().copy_text(svc.name.to_string());
                *status_out = format!("Copied service name {}", svc.name);
            }
            ServiceRowAction::CopyPath => {
                ui.ctx().copy_text(svc.binary_path.to_string());
                *status_out = format!("Copied binary path of {}", svc.name);
            }
            ServiceRowAction::Reveal => {
                reveal_path_in_file_manager(Path::new(svc.binary_path.as_str()));
                *status_out = format!("Revealed binary of {}", svc.name);
            }
        }
    }
}

/// Read-only actions for the Services selection toolbar and context menu.
/// Services stay read-only (plan decision 8): no start, stop or restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceRowAction {
    CopyName,
    CopyPath,
    Reveal,
}

impl ServiceRowAction {
    pub const ALL: [Self; 3] = [Self::CopyName, Self::CopyPath, Self::Reveal];

    pub fn label(self) -> &'static str {
        match self {
            Self::CopyName => "Copy Name",
            Self::CopyPath => "Copy Binary Path",
            Self::Reveal => "Reveal Binary",
        }
    }
}

/// Reveals a file in Finder / File Explorer / the file manager.
pub fn reveal_path_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .args(["-R", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let target = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .creation_flags(0x0800_0000)
            .spawn();
    }
}

fn startup_scope_label(item: &StartupItem) -> &'static str {
    let plat = HostPlatform::current();
    match item.item_type {
        StartupItemType::LaunchAgent if plat.is_macos() => {
            if item.user_writable {
                "User LaunchAgent"
            } else {
                "Global LaunchAgent"
            }
        }
        StartupItemType::LaunchDaemon if plat.is_macos() => "System LaunchDaemon",
        other => other.as_str_for(plat),
    }
}

pub fn draw_startup_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    status_out: &mut String,
    accent: Color32,
) {
    if cache.startup_items.is_empty() {
        cache.startup_items = list_startup_items();
    }
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "Login Items & Startup Agents",
        match plat {
            HostPlatform::MacOs => {
                "Review LaunchAgents and LaunchDaemons configured to run automatically at login or system boot."
            }
            HostPlatform::Windows => {
                "Review Registry Run keys and Startup Folder tasks configured to launch automatically at user sign-in."
            }
            HostPlatform::Linux => {
                "Review XDG Autostart entries and user units configured to run automatically at login."
            }
        },
        accent,
    );

    let total = cache.startup_items.len();
    let enabled = cache.startup_items.iter().filter(|i| i.is_enabled).count();
    let user_writable = cache
        .startup_items
        .iter()
        .filter(|i| i.user_writable)
        .count();

    let query = cache.startup_filter.trim().to_ascii_lowercase();
    let mut toggle_req: Option<(StartupItem, bool)> = None;

    let filtered_indices: Vec<usize> = cache
        .startup_items
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            let matches_query = query.is_empty()
                || i.name.to_ascii_lowercase().contains(&query)
                || i.command.to_ascii_lowercase().contains(&query);
            let matches_mode = match cache.startup_filter_mode {
                StartupFilterMode::All => true,
                StartupFilterMode::Enabled => i.is_enabled,
                StartupFilterMode::UserManageable => i.user_writable,
            };
            matches_query && matches_mode
        })
        .map(|(idx, _)| idx)
        .take(80)
        .collect();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.startup_filter)
                    .hint_text("Filter by label or executable command...")
                    .desired_width(220.0),
            );
            ui.separator();
            for (mode, label) in [
                (StartupFilterMode::All, format!("All ({total})")),
                (StartupFilterMode::Enabled, format!("Enabled ({enabled})")),
                (
                    StartupFilterMode::UserManageable,
                    format!("User-Manageable ({user_writable})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.startup_filter_mode == mode, label)
                    .clicked()
                {
                    cache.startup_filter_mode = mode;
                }
            }
            ui.separator();
            if ui
                .button(if plat.is_macos() {
                    "Rescan Plists"
                } else {
                    "Rescan Startup Items"
                })
                .clicked()
            {
                cache.startup_items = list_startup_items();
            }
            if plat.is_macos()
                && ui
                    .small_button("Login Items...")
                    .on_hover_text(
                        "Open macOS System Settings › General › Login Items & Extensions to manage system-wide background items",
                    )
                    .clicked()
            {
                open_macos_privacy_pane(
                    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                hig_status_pill(
                    ui,
                    &format!("{} shown", filtered_indices.len()),
                    if filtered_indices.is_empty() {
                        hig_gray(ui)
                    } else {
                        accent
                    },
                );
            });
        });
        ui.add_space(SPACE_SM);

        if filtered_indices.is_empty() {
            ui.label(
                RichText::new("No startup items match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("startup_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_MD).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("startup_grid")
                        .num_columns(6)
                        .striped(true)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Label").strong());
                            ui.label(RichText::new("Scope").strong());
                            ui.label(RichText::new("Status").strong());
                            ui.label(RichText::new("Executable / Command").strong());
                            ui.label(
                                RichText::new(if plat.is_macos() {
                                    "Plist Location"
                                } else {
                                    "Config Location"
                                })
                                .strong(),
                            );
                            ui.label(RichText::new("Action").strong());
                            ui.end_row();

                            for idx in filtered_indices {
                                let Some(item) = cache.startup_items.get(idx) else {
                                    continue;
                                };
                                ui.add(egui::Label::new(item.name.as_str()).truncate());
                                ui.label(
                                    RichText::new(startup_scope_label(item))
                                        .color(ui.visuals().weak_text_color()),
                                );
                                if item.is_enabled {
                                    hig_status_pill(ui, "Enabled", hig_green(ui));
                                } else {
                                    hig_status_pill(ui, "Disabled", hig_gray(ui));
                                }
                                ui.add_sized(
                                    [210.0, 18.0],
                                    egui::Label::new(item.command.as_str()).truncate(),
                                )
                                .on_hover_text(item.command.as_str());
                                ui.add_sized(
                                    [170.0, 18.0],
                                    egui::Label::new(
                                        RichText::new(item.location.as_str())
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(item.location.as_str());
                                if item.user_writable {
                                    let (label, tip) = if item.is_enabled {
                                        (
                                            "Disable (Dry)",
                                            "Simulate disabling this user LaunchAgent without modifying your plist.",
                                        )
                                    } else {
                                        (
                                            "Enable (Dry)",
                                            "Simulate enabling this user LaunchAgent without modifying your plist.",
                                        )
                                    };
                                    if ui.small_button(label).on_hover_text(tip).clicked() {
                                        toggle_req = Some((item.clone(), !item.is_enabled));
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("System Read-Only")
                                            .font(FontId::proportional(11.5))
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .on_hover_text(
                                        "Owned by macOS or root in /Library or /System/Library.",
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    });

    if let Some((item, en)) = toggle_req {
        let res = set_startup_item_enabled(&item, en, true);
        *status_out = format!("Startup toggle ({} to {en}): {res:?}", item.name);
    }
}

pub fn draw_connections_view(ui: &mut egui::Ui, cache: &mut PlatformDataCache, accent: Color32) {
    if cache.connections.is_empty() {
        let conns = list_network_connections();
        cache.record_traffic(&conns);
        cache.connections = conns;
    }
    hig_view_header(
        ui,
        "Network Connections & Active Sockets",
        "Monitor live TCP and UDP sockets, owning processes, and per-socket traffic rates.",
        accent,
    );

    let total_sockets = cache.connections.len();
    let active_app_count = cache
        .connections
        .iter()
        .map(|c| c.process_name.as_str())
        .filter(|name| !name.is_empty())
        .collect::<HashSet<_>>()
        .len();
    let established_count = cache
        .connections
        .iter()
        .filter(|c| c.state == TcpState::Established)
        .count();
    let listening_count = cache
        .connections
        .iter()
        .filter(|c| c.state == TcpState::Listen)
        .count();
    let missing_pid_attribution = cache.connections.iter().any(|c| c.pid.is_none());

    let query = cache.connection_filter.trim().to_ascii_lowercase();

    if missing_pid_attribution {
        let _ = draw_slim_permission_banner(
            ui,
            SlimBannerSpec {
                id_salt: "connections_priv",
                badge: "User-Session Scope",
                badge_color: hig_blue(ui),
                message: "Some root-daemon sockets lack PID attribution under standard privileges.",
                action_label: None,
                copy_cmd: if cfg!(any(target_os = "macos", target_os = "linux")) {
                    Some("sudo nexus-monitor")
                } else {
                    None
                },
                accent,
            },
            &mut cache.banner_dismissed_connections,
        );
        if !cache.banner_dismissed_connections {
            ui.add_space(SPACE_XS);
        }
    }

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.connection_filter)
                    .hint_text("Process, IP address, or socket state...")
                    .desired_width(210.0),
            );
            if ui.button("Refresh Sockets").clicked() {
                let conns = list_network_connections();
                cache.record_traffic(&conns);
                cache.connections = conns;
            }
            ui.separator();
            for (mode, label) in [
                (ConnectionsFilterMode::All, format!("All ({total_sockets})")),
                (
                    ConnectionsFilterMode::Established,
                    format!("Established ({established_count})"),
                ),
                (
                    ConnectionsFilterMode::Listening,
                    format!("Listening ({listening_count})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.connection_filter_mode == mode, label)
                    .clicked()
                {
                    cache.connection_filter_mode = mode;
                }
            }
            ui.separator();
            ui.selectable_value(
                &mut cache.connection_projection,
                ConnectionProjection::AllSockets,
                "All Sockets",
            );
            ui.selectable_value(
                &mut cache.connection_projection,
                ConnectionProjection::ByProcess,
                "By Process",
            );
            ui.selectable_value(
                &mut cache.connection_projection,
                ConnectionProjection::ByRemoteHost,
                "By Remote Host",
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                hig_status_pill(ui, &format!("{active_app_count} apps"), accent);
            });
        });
        ui.add_space(SPACE_SM);

        let filtered: Vec<&NetworkConnectionEntry> = cache
            .connections
            .iter()
            .filter(|c| {
                let matches_mode = match cache.connection_filter_mode {
                    ConnectionsFilterMode::All => true,
                    ConnectionsFilterMode::Established => c.state == TcpState::Established,
                    ConnectionsFilterMode::Listening => c.state == TcpState::Listen,
                };
                let matches_query = query.is_empty()
                    || c.process_name.to_ascii_lowercase().contains(&query)
                    || c.local_address.contains(&query)
                    || c.remote_address.contains(&query)
                    || c.state.as_str().to_ascii_lowercase().contains(&query);
                matches_mode && matches_query
            })
            .collect();

        if filtered.is_empty() {
            ui.label(
                RichText::new("No active network sockets match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            match cache.connection_projection {
                ConnectionProjection::AllSockets => {
                    egui::ScrollArea::both()
                        .id_salt("connections_all_scroll")
                        .auto_shrink([false, false])
                        .max_height((ui.available_height() - SPACE_MD).max(200.0))
                        .show(ui, |ui| {
                            egui::Grid::new("connections_grid")
                                .num_columns(8)
                                .striped(true)
                                .spacing([12.0, 5.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Proto").strong());
                                    ui.label(RichText::new("Local Address").strong());
                                    ui.label(RichText::new("Remote Address").strong());
                                    ui.label(RichText::new("State").strong());
                                    ui.label(RichText::new("PID").strong());
                                    ui.label(RichText::new("Process").strong());
                                    ui.label(RichText::new("RX / TX").strong());
                                    ui.label(RichText::new("Rate").strong());
                                    ui.end_row();

                                    for c in filtered.into_iter().take(120) {
                                        ui.label(c.protocol.as_str());
                                        ui.label(format!("{}:{}", c.local_address, c.local_port));
                                        ui.label(format!("{}:{}", c.remote_address, c.remote_port));
                                        let state_col = match c.state {
                                            TcpState::Established => hig_green(ui),
                                            TcpState::Listen => hig_blue(ui),
                                            TcpState::SynSent
                                            | TcpState::SynReceived
                                            | TcpState::CloseWait
                                            | TcpState::Closing
                                            | TcpState::FinWait1
                                            | TcpState::FinWait2
                                            | TcpState::LastAck => hig_amber(ui),
                                            TcpState::TimeWait
                                            | TcpState::Closed
                                            | TcpState::Unknown => hig_gray(ui),
                                        };
                                        hig_status_pill(ui, c.state.as_str(), state_col);
                                        ui.label(
                                            c.pid
                                                .map_or_else(|| "-".to_string(), |p| p.to_string()),
                                        );
                                        ui.label(c.process_name.as_str());
                                        let rx_tx = match (c.rx_bytes, c.tx_bytes) {
                                            (Some(r), Some(t)) => {
                                                format!("{}/{}", format_bytes(r), format_bytes(t))
                                            }
                                            _ => "-".to_string(),
                                        };
                                        ui.label(rx_tx);
                                        let key = format!(
                                            "{}:{}:{}->{}:{}",
                                            c.protocol.as_str(),
                                            c.local_address,
                                            c.local_port,
                                            c.remote_address,
                                            c.remote_port
                                        );
                                        let spark = cache
                                            .connection_traffic
                                            .get(&key)
                                            .map(|r| sparkline_text(&r.history_bps))
                                            .unwrap_or_else(|| "·".to_string());
                                        ui.label(RichText::new(spark).monospace().color(accent));
                                        ui.end_row();
                                    }
                                });
                        });
                }
                ConnectionProjection::ByProcess | ConnectionProjection::ByRemoteHost => {
                    let by_proc = cache.connection_projection == ConnectionProjection::ByProcess;
                    let mut grouped: HashMap<String, (usize, u64, u64)> = HashMap::new();
                    for c in filtered {
                        let gkey = if by_proc {
                            format!(
                                "{} (PID {})",
                                c.process_name,
                                c.pid.map_or_else(|| "-".to_string(), |p| p.to_string())
                            )
                        } else {
                            c.remote_address.to_string()
                        };
                        let e = grouped.entry(gkey).or_insert((0, 0, 0));
                        e.0 += 1;
                        e.1 = e.1.saturating_add(c.rx_bytes.unwrap_or(0));
                        e.2 = e.2.saturating_add(c.tx_bytes.unwrap_or(0));
                    }
                    let mut rows: Vec<(String, usize, u64, u64)> = grouped
                        .into_iter()
                        .map(|(k, (cnt, rx, tx))| (k, cnt, rx, tx))
                        .collect();
                    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| (b.2 + b.3).cmp(&(a.2 + a.3))));

                    egui::ScrollArea::both()
                        .id_salt("connections_grouped_scroll")
                        .auto_shrink([false, false])
                        .max_height((ui.available_height() - SPACE_MD).max(200.0))
                        .show(ui, |ui| {
                            egui::Grid::new("connections_grouped_grid")
                                .num_columns(4)
                                .striped(true)
                                .spacing([14.0, 5.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(if by_proc {
                                            "Process"
                                        } else {
                                            "Remote Host"
                                        })
                                        .strong(),
                                    );
                                    ui.label(RichText::new("Sockets").strong());
                                    ui.label(RichText::new("Total RX").strong());
                                    ui.label(RichText::new("Total TX").strong());
                                    ui.end_row();
                                    for (label, cnt, rx, tx) in rows.into_iter().take(120) {
                                        ui.label(label);
                                        ui.label(cnt.to_string());
                                        ui.label(format_bytes(rx));
                                        ui.label(format_bytes(tx));
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
        }
    });
}

fn sparkline_text(samples: &VecDeque<f64>) -> String {
    if samples.is_empty() {
        return "·".to_string();
    }
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max_v = samples.iter().copied().fold(0.0_f64, f64::max).max(1.0);
    samples
        .iter()
        .rev()
        .take(16)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|&v| {
            let idx = ((v / max_v).clamp(0.0, 1.0) * 7.0).round() as usize;
            BARS[idx.min(7)]
        })
        .collect()
}

fn wifi_signal_fraction(rssi: &Metric<f64>) -> Option<f32> {
    match rssi.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => {
            Some(((value + 95.0) / 55.0).clamp(0.05, 1.0) as f32)
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_wireless_radar_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    wifi_slot: &Arc<Mutex<Option<WirelessScanReport>>>,
    lan_slot: &Arc<Mutex<Option<LanRadarReport>>>,
    accent: Color32,
) {
    if cache.wifi_report.is_none() && cache.lan_report.is_none() && !cache.wifi_scanning {
        trigger_wireless_scans(Arc::clone(wifi_slot), Arc::clone(lan_slot), cache);
    }

    hig_view_header(
        ui,
        "Wireless Spectrum & LAN Radar",
        "Inspect nearby Wi-Fi networks, RF signal-to-noise quality, and active hosts on your local subnet.",
        accent,
    );

    let wifi_count = cache.wifi_report.as_ref().map_or(0, |r| r.networks.len());
    let lan_count = cache.lan_report.as_ref().map_or(0, |l| l.hosts.len());
    let conn_summary = if let Some(ref rep) = cache.wifi_report {
        if let Some(conn) = rep.networks.iter().find(|n| n.is_connected) {
            format!(
                "{} · {} / {}",
                rep.connected_ssid.as_deref().unwrap_or("Connected"),
                conn.rssi_dbm.format_with_unit(0, "dBm"),
                conn.noise_dbm.format_with_unit(0, "dBm")
            )
        } else {
            "Wi-Fi: Not Associated".to_string()
        }
    } else {
        "Wi-Fi: Scanning...".to_string()
    };

    let wifi_redacted = HostPlatform::current().is_macos()
        && cache.wifi_report.as_ref().is_some_and(|rep| {
            rep.connected_ssid
                .as_deref()
                .is_none_or(|s| s.contains("redacted") || s.contains("Redacted") || s.is_empty())
                || rep
                    .networks
                    .iter()
                    .any(|n| n.ssid.contains("redacted") || n.ssid.contains("Redacted"))
        });
    if wifi_redacted {
        if draw_slim_permission_banner(
            ui,
            SlimBannerSpec {
                id_salt: "wifi_location",
                badge: "Location Services",
                badge_color: hig_amber(ui),
                message: "macOS hides Wi-Fi SSID names until Location Services is enabled for Nexus.",
                action_label: Some("Open Location Services"),
                copy_cmd: None,
                accent,
            },
            &mut cache.banner_dismissed_wifi,
        ) {
            open_macos_privacy_pane(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices",
            );
        }
        if !cache.banner_dismissed_wifi {
            ui.add_space(SPACE_XS);
        }
    }

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(
                    cache.wireless_radar_tab == WirelessRadarTab::WifiSpectrum,
                    format!("Wi-Fi Spectrum ({wifi_count})"),
                )
                .clicked()
            {
                cache.wireless_radar_tab = WirelessRadarTab::WifiSpectrum;
            }
            if ui
                .selectable_label(
                    cache.wireless_radar_tab == WirelessRadarTab::LanRadar,
                    format!("LAN Radar ({lan_count})"),
                )
                .clicked()
            {
                cache.wireless_radar_tab = WirelessRadarTab::LanRadar;
            }
            ui.separator();
            ui.label(RichText::new("Subnet:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.subnet_input)
                    .hint_text("192.168.1.0/24")
                    .desired_width(150.0),
            );
            if ui.button("Rescan Wi-Fi + LAN").clicked() {
                trigger_wireless_scans(Arc::clone(wifi_slot), Arc::clone(lan_slot), cache);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if cache.wifi_scanning || cache.lan_scanning {
                    hig_status_pill(ui, "Scanning...", hig_blue(ui));
                } else {
                    hig_status_pill(ui, &conn_summary, accent);
                }
            });
        });
    });
    ui.add_space(SPACE_SM);

    let table_h = (ui.available_height() - 108.0).clamp(220.0, 520.0);
    match cache.wireless_radar_tab {
        WirelessRadarTab::WifiSpectrum => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Wi-Fi RF Spectrum",
                    "Nearby access points with band classification, signal quality, and privacy redaction status.",
                    accent,
                );
                if let Some(ref rep) = cache.wifi_report {
                    if !rep.notes.is_empty() {
                        ui.label(
                            RichText::new(rep.notes.as_str())
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.add_space(SPACE_XS);
                    }
                    if rep.networks.is_empty() {
                        ui.label(
                            RichText::new("No Wi-Fi networks detected in the latest scan.")
                                .color(ui.visuals().weak_text_color()),
                        );
                    } else {
                        egui::ScrollArea::both()
                            .id_salt("wifi_scroll")
                            .auto_shrink([false, false])
                            .max_height(table_h)
                            .show(ui, |ui| {
                                egui::Grid::new("wifi_net_grid")
                                    .num_columns(7)
                                    .striped(true)
                                    .spacing([12.0, 5.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("SSID").strong());
                                        ui.label(RichText::new("Band").strong());
                                        ui.label(RichText::new("Ch").strong());
                                        ui.label(RichText::new("Quality").strong());
                                        ui.label(RichText::new("RSSI").strong());
                                        ui.label(RichText::new("Noise").strong());
                                        ui.label(RichText::new("Security").strong());
                                        ui.end_row();
                                        for n in &rep.networks {
                                            ui.horizontal(|ui| {
                                                ui.add_sized(
                                                    [180.0, 20.0],
                                                    egui::Label::new(n.ssid.as_str()).truncate(),
                                                );
                                                if n.is_connected {
                                                    hig_status_pill(ui, "Connected", hig_green(ui));
                                                }
                                            });
                                            let band_col = match n.band {
                                                WifiBand::Band6GHz => hig_green(ui),
                                                WifiBand::Band5GHz => hig_blue(ui),
                                                WifiBand::Band2_4GHz => hig_amber(ui),
                                                WifiBand::Unknown => hig_gray(ui),
                                            };
                                            hig_status_pill(ui, n.band.as_str(), band_col);
                                            ui.label(n.channel.to_string());
                                            if let Some(frac) = wifi_signal_fraction(&n.rssi_dbm) {
                                                let q_col = if frac > 0.65 {
                                                    hig_green(ui)
                                                } else if frac > 0.35 {
                                                    hig_amber(ui)
                                                } else {
                                                    hig_red(ui)
                                                };
                                                draw_hig_progress_bar(ui, 56.0, 7.0, frac, q_col);
                                            } else {
                                                ui.label("-");
                                            }
                                            ui.label(n.rssi_dbm.format_with_unit(0, "dBm"));
                                            ui.label(n.noise_dbm.format_with_unit(0, "dBm"));
                                            ui.add_sized(
                                                [140.0, 20.0],
                                                egui::Label::new(n.security.as_str()).truncate(),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                } else {
                    ui.label(
                        RichText::new(
                            "Scanning Wi-Fi via system_profiler SPAirPortDataType in background...",
                        )
                        .color(ui.visuals().weak_text_color()),
                    );
                }
            });
        }
        WirelessRadarTab::LanRadar => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "LAN Subnet Discovery",
                    "Active hosts, MAC vendor hints, round-trip latency, and open TCP services.",
                    accent,
                );
                if let Some(ref lan) = cache.lan_report {
                    if !lan.notes.is_empty() {
                        ui.label(
                            RichText::new(lan.notes.as_str())
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.add_space(SPACE_XS);
                    }
                    if lan.hosts.is_empty() {
                        ui.label(
                            RichText::new("No active LAN hosts discovered on this subnet.")
                                .color(ui.visuals().weak_text_color()),
                        );
                    } else {
                        egui::ScrollArea::both()
                            .id_salt("lan_scroll")
                            .auto_shrink([false, false])
                            .max_height(table_h)
                            .show(ui, |ui| {
                                egui::Grid::new("lan_hosts_grid")
                                    .num_columns(5)
                                    .striped(true)
                                    .spacing([14.0, 5.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("IP Address").strong());
                                        ui.label(RichText::new("Hostname").strong());
                                        ui.label(RichText::new("MAC / Vendor").strong());
                                        ui.label(RichText::new("Latency").strong());
                                        ui.label(RichText::new("Open Ports").strong());
                                        ui.end_row();
                                        for h in &lan.hosts {
                                            ui.label(h.ip.as_str());
                                            ui.label(h.hostname.as_str());
                                            ui.label(format!(
                                                "{} {}",
                                                h.mac.as_deref().unwrap_or("-"),
                                                h.vendor.as_deref().unwrap_or("")
                                            ));
                                            ui.label(h.latency_ms.format_with_unit(1, "ms"));
                                            let ports: Vec<String> = h
                                                .open_ports
                                                .iter()
                                                .map(|p| format!("{}", p.port))
                                                .collect();
                                            ui.label(if ports.is_empty() {
                                                "-".to_string()
                                            } else {
                                                ports.join(", ")
                                            });
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                } else {
                    ui.label(
                        RichText::new("Probing local LAN subnet in background...")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
            });
        }
    }
}

pub fn health_level_hig_color(ui: &egui::Ui, level: HealthLevel) -> Color32 {
    match level {
        HealthLevel::Excellent | HealthLevel::Good => hig_green(ui),
        HealthLevel::Fair => hig_amber(ui),
        HealthLevel::Poor | HealthLevel::Critical => hig_red(ui),
    }
}

fn draw_health_ring_gauge(
    ui: &mut egui::Ui,
    score: f64,
    level: HealthLevel,
    trend: TrendDirection,
) {
    let size = Vec2::new(136.0, 136.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = 52.0_f32;
    let ring_col = health_level_hig_color(ui, level);

    painter.circle_stroke(
        center,
        radius,
        Stroke::new(10.0, Color32::from_rgba_unmultiplied(120, 140, 165, 42)),
    );

    let frac = (score / 100.0).clamp(0.0, 1.0) as f32;
    let steps = ((frac * 64.0).ceil() as usize).max(2);
    let start_angle = -std::f32::consts::FRAC_PI_2;
    let total_sweep = std::f32::consts::TAU * frac;
    let mut arc_pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let a = start_angle + total_sweep * t;
        arc_pts.push(Pos2::new(
            center.x + a.cos() * radius,
            center.y + a.sin() * radius,
        ));
    }
    if frac > 0.005 {
        painter.add(egui::Shape::line(
            arc_pts.clone(),
            Stroke::new(
                14.0,
                Color32::from_rgba_unmultiplied(ring_col.r(), ring_col.g(), ring_col.b(), 36),
            ),
        ));
        painter.add(egui::Shape::line(arc_pts, Stroke::new(9.0, ring_col)));
    }

    painter.text(
        center + Vec2::new(0.0, -8.0),
        egui::Align2::CENTER_CENTER,
        format!("{score:.0}"),
        crate::theme::spacing::font_semibold(28.0),
        ring_col,
    );
    painter.text(
        center + Vec2::new(0.0, 13.0),
        egui::Align2::CENTER_CENTER,
        level.as_str(),
        FontId::proportional(12.0),
        ui.visuals().text_color(),
    );
    let trend_col = match trend {
        TrendDirection::Improving => Color32::from_rgb(48, 209, 88),
        TrendDirection::Stable => Color32::from_rgb(130, 180, 240),
        TrendDirection::Degrading => Color32::from_rgb(255, 69, 58),
    };
    painter.text(
        center + Vec2::new(0.0, 27.0),
        egui::Align2::CENTER_CENTER,
        format!("Trend: {}", trend.as_str()),
        FontId::proportional(11.5),
        trend_col,
    );
}

fn bucket_composite_health(cpu: f64, mem: f64, temp: f64) -> f64 {
    let cpu_s = HealthScoring::score_cpu(cpu);
    let mem_s = HealthScoring::score_memory(mem);
    let mut weighted = cpu_s * HealthScoring::CPU_WEIGHT + mem_s * HealthScoring::MEM_WEIGHT;
    let mut total_w = HealthScoring::CPU_WEIGHT + HealthScoring::MEM_WEIGHT;
    if temp > 0.0 && temp.is_finite() {
        weighted += HealthScoring::score_thermal(temp) * HealthScoring::THERMAL_WEIGHT;
        total_w += HealthScoring::THERMAL_WEIGHT;
    }
    (weighted / total_w).clamp(0.0, 100.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HealthTrendAction {
    None,
    PinMoment(i64),
    SelectRange(i64, i64),
}

fn chart_pos_to_ts_sec(pos_x: f32, rect: Rect, points: &[(i64, f64, f64, f64)]) -> Option<i64> {
    if points.len() < 2 {
        return None;
    }
    let nx = ((pos_x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let idx = ((nx * ((points.len() - 1) as f32)).round() as usize).min(points.len() - 1);
    Some(points[idx].0 / 1000)
}

fn ts_sec_to_chart_x(ts_sec: i64, rect: Rect, points: &[(i64, f64, f64, f64)]) -> Option<f32> {
    let n = points.len();
    if n < 2 {
        return None;
    }
    let first_s = points[0].0 / 1000;
    let last_s = points[n - 1].0 / 1000;
    if ts_sec <= first_s {
        return Some(rect.min.x);
    }
    if ts_sec >= last_s {
        return Some(rect.max.x);
    }
    for i in 0..(n - 1) {
        let t0 = points[i].0 / 1000;
        let t1 = points[i + 1].0 / 1000;
        if ts_sec >= t0 && ts_sec <= t1 {
            let frac = if t1 > t0 {
                (ts_sec - t0) as f32 / (t1 - t0) as f32
            } else {
                0.0
            };
            let nx = ((i as f32) + frac.clamp(0.0, 1.0)) / ((n - 1) as f32);
            return Some(rect.min.x + nx * rect.width());
        }
    }
    Some(rect.max.x)
}

fn draw_health_trend_sparkline(
    ui: &mut egui::Ui,
    points: &[(i64, f64, f64, f64)],
    live_tracker: &SystemHealthTracker,
    time_travel: &mut HealthTimeTravelState,
    accent: Color32,
) -> HealthTrendAction {
    let health_col = Color32::from_rgb(48, 209, 88);
    let cpu_col = Color32::from_rgb(255, 214, 10);
    let mem_col = Color32::from_rgb(10, 132, 255);
    let label_col = if ui.visuals().dark_mode {
        Color32::from_gray(210)
    } else {
        Color32::from_gray(55)
    };

    // Dedicated legend row above the chart so high-value curves (e.g. 90-100%
    // Health) never collide with legend text.
    if points.len() >= 2 {
        let n = points.len();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (dot_col, name) in [(health_col, "Health"), (cpu_col, "CPU%"), (mem_col, "Mem%")] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 3.5, dot_col);
                    ui.label(
                        RichText::new(name)
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(label_col),
                    );
                });
            }
            ui.label(
                RichText::new(format!("SQLite Buckets: {n} · Click=Pin, Drag=Range"))
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
        });
        ui.add_space(4.0);
    } else if live_tracker.points().len() >= 2 {
        let n = live_tracker.points().len();
        ui.label(
            RichText::new(format!(
                "Live Session Health Trajectory ({n} samples · Ref: 70/90)"
            ))
            .font(FontId::proportional(TEXT_CAPTION))
            .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(4.0);
    }

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(160.0), 96.0),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    let kde = kde_scheme_of(ui.ctx());
    let canvas_bg =
        kde.map(|s| rgb8(s.view.background_normal))
            .unwrap_or(if ui.visuals().dark_mode {
                Color32::from_rgb(10, 14, 20)
            } else {
                Color32::from_rgb(244, 247, 252)
            });
    let canvas_border = kde
        .map(|s| rgb8(s.separator(0.2)))
        .unwrap_or(if ui.visuals().dark_mode {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 26)
        });
    painter.rect_filled(rect, CornerRadius::same(6), canvas_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, canvas_border),
        StrokeKind::Inside,
    );

    let plot_pad_y = 6.0_f32;
    let plot_top = rect.min.y + plot_pad_y;
    let plot_bottom = rect.max.y - plot_pad_y;
    let plot_h = (plot_bottom - plot_top).max(1.0);

    // 70 and 90 health threshold reference lines
    for (ref_val, col) in [
        (70.0_f32, Color32::from_rgba_unmultiplied(255, 214, 10, 65)),
        (90.0_f32, Color32::from_rgba_unmultiplied(48, 209, 88, 65)),
    ] {
        let ry = plot_bottom - (ref_val / 100.0) * plot_h;
        painter.line_segment(
            [Pos2::new(rect.min.x, ry), Pos2::new(rect.max.x, ry)],
            Stroke::new(1.0, col),
        );
    }

    let mut action = HealthTrendAction::None;

    if points.len() >= 2 {
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.drag_started()
            && let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(ts) = chart_pos_to_ts_sec(pos.x, rect, points)
        {
            time_travel.drag_anchor_ts = Some(ts);
            time_travel.drag_current_ts = Some(ts);
        }
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(ts) = chart_pos_to_ts_sec(pos.x, rect, points)
        {
            if time_travel.drag_anchor_ts.is_none() {
                time_travel.drag_anchor_ts = Some(ts);
            }
            time_travel.drag_current_ts = Some(ts);
        }
        if resp.drag_stopped() {
            let anchor = time_travel.drag_anchor_ts.take();
            let current = time_travel.drag_current_ts.take();
            if let (Some(a), Some(b)) = (anchor, current) {
                action = if a != b {
                    HealthTrendAction::SelectRange(a, b)
                } else {
                    HealthTrendAction::PinMoment(a)
                };
            }
        } else if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(ts) = chart_pos_to_ts_sec(pos.x, rect, points)
        {
            action = HealthTrendAction::PinMoment(ts);
        }

        let n = points.len();
        let mut health_pts = Vec::with_capacity(n);
        let mut cpu_pts = Vec::with_capacity(n);
        let mut mem_pts = Vec::with_capacity(n);
        for (idx, &(_ts, cpu, mem, temp)) in points.iter().enumerate() {
            let nx = (idx as f32) / ((n - 1) as f32);
            let x = rect.min.x + nx * rect.width();
            let hs = bucket_composite_health(cpu, mem, temp);
            health_pts.push(Pos2::new(x, plot_bottom - (hs as f32 / 100.0) * plot_h));
            cpu_pts.push(Pos2::new(
                x,
                plot_bottom - (cpu.clamp(0.0, 100.0) as f32 / 100.0) * plot_h,
            ));
            mem_pts.push(Pos2::new(
                x,
                plot_bottom - (mem.clamp(0.0, 100.0) as f32 / 100.0) * plot_h,
            ));
        }

        // Draw active drag preview band or committed historical range/pin overlay
        let active_band = match (time_travel.drag_anchor_ts, time_travel.drag_current_ts) {
            (Some(a), Some(b)) => Some((a.min(b), a.max(b))),
            _ => match time_travel.selection {
                HealthTimeTravelSelection::Range { from_ts, to_ts } => Some((from_ts, to_ts)),
                _ => None,
            },
        };
        if let Some((from_ts, to_ts)) = active_band
            && let (Some(x0), Some(x1)) = (
                ts_sec_to_chart_x(from_ts, rect, points),
                ts_sec_to_chart_x(to_ts, rect, points),
            )
        {
            let band_min = x0.min(x1);
            let band_max = x0.max(x1).max(band_min + 2.0);
            let band_rect = Rect::from_min_max(
                Pos2::new(band_min, rect.min.y),
                Pos2::new(band_max, rect.max.y),
            );
            painter.rect_filled(
                band_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44),
            );
            let edge_stroke = Stroke::new(1.5, accent);
            painter.line_segment(
                [
                    Pos2::new(band_min, rect.min.y),
                    Pos2::new(band_min, rect.max.y),
                ],
                edge_stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(band_max, rect.min.y),
                    Pos2::new(band_max, rect.max.y),
                ],
                edge_stroke,
            );
        } else if let HealthTimeTravelSelection::PinnedMoment {
            target_ts,
            resolved_bucket_ts,
        } = time_travel.selection
        {
            let pin_ts = resolved_bucket_ts.unwrap_or(target_ts);
            if let Some(px) = ts_sec_to_chart_x(pin_ts, rect, points) {
                painter.line_segment(
                    [Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)],
                    Stroke::new(2.0, accent),
                );
                painter.circle_filled(Pos2::new(px, rect.min.y + 5.0), 3.5, accent);
            }
        }

        painter.add(egui::Shape::line(mem_pts, Stroke::new(1.3, mem_col)));
        painter.add(egui::Shape::line(cpu_pts, Stroke::new(1.3, cpu_col)));
        painter.add(egui::Shape::line(health_pts, Stroke::new(2.0, health_col)));
        if let Some(hover) = resp.hover_pos()
            && rect.contains(hover)
        {
            let nx = ((hover.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
            let idx = ((nx * ((n - 1) as f32)).round() as usize).min(n - 1);
            let (ts_ms, cpu, mem, temp) = points[idx];
            let hs = bucket_composite_health(cpu, mem, temp);
            let hx = rect.min.x + (idx as f32 / (n - 1) as f32) * rect.width();
            painter.line_segment(
                [Pos2::new(hx, rect.min.y), Pos2::new(hx, rect.max.y)],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 240, 255, 110)),
            );
            let ts_label = format_unix_timestamp_utc(ts_ms / 1000);
            resp.on_hover_text(format!(
                "{ts_label} | Health {hs:.1}/100 | CPU {cpu:.1}% | Mem {mem:.1}% | Temp {temp:.1} C\nClick to pin moment or drag to inspect window"
            ));
        }
    } else if live_tracker.points().len() >= 2 {
        let live = live_tracker.points();
        let n = live.len();
        let mut pts = Vec::with_capacity(n);
        for (idx, &(_ts, score)) in live.iter().enumerate() {
            let nx = (idx as f32) / ((n - 1) as f32);
            pts.push(Pos2::new(
                rect.min.x + nx * rect.width(),
                plot_bottom - (score.clamp(0.0, 100.0) as f32 / 100.0) * plot_h,
            ));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(2.0, accent)));
    } else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Collecting telemetry trend samples...",
            FontId::proportional(12.0),
            label_col,
        );
    }

    action
}

fn format_uptime_hms(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "Unavailable".to_string();
    }
    let total = secs as u64;
    let days = total / 86_400;
    let hours = (total % 86_400) / 3600;
    let mins = (total % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours:02}h {mins:02}m")
    } else {
        format!("{hours:02}h {mins:02}m")
    }
}

fn measured_val_f64(m: &Metric<f64>) -> f64 {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => value.max(0.0),
        _ => 0.0,
    }
}

fn append_sysinfo_hardware_section(
    out: &mut String,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
) {
    use std::fmt::Write;
    let uptime_str = match snap.system.uptime_seconds.reading {
        MetricReading::Measured { value, .. } => format_uptime_hms(value),
        _ => snap.system.uptime_seconds.format_with_unit(0, "s"),
    };
    let tier_summary = if !hw.perf_levels.is_empty() {
        format_perf_levels(&hw.perf_levels)
    } else if !snap.system.perf_levels.is_empty() {
        format_perf_levels(&snap.system.perf_levels)
    } else if hw.p_cores > 0 || hw.e_cores > 0 {
        format!("{}P + {}E", hw.p_cores, hw.e_cores)
    } else {
        format!("{} logical", hw.logical_cores)
    };
    let l3_text = if hw.l3_cache_kb == 0 && hw.architecture.eq_ignore_ascii_case("arm64") {
        "System Level Cache (Unified)".to_string()
    } else {
        format!("{} KiB", hw.l3_cache_kb)
    };

    let _ = writeln!(out, "=== HOST & OS ===");
    let _ = writeln!(out, "Hostname: {}", hw.hostname);
    let _ = writeln!(
        out,
        "OS: {} {} ({})",
        hw.os_name, hw.os_version, hw.architecture
    );
    let _ = writeln!(
        out,
        "Firmware / Model: {}",
        if hw.firmware_version.is_empty() {
            "Unavailable"
        } else {
            hw.firmware_version.as_str()
        }
    );
    let _ = writeln!(out, "Uptime: {uptime_str}");
    let _ = writeln!(out);

    let _ = writeln!(out, "=== PROCESSOR & TOPOLOGY ===");
    let _ = writeln!(out, "Chip: {}", hw.chip_model);
    let _ = writeln!(
        out,
        "Cores: {} physical / {} logical ({tier_summary})",
        hw.physical_cores, hw.logical_cores
    );
    let _ = writeln!(out, "L2 Cache: {} KiB", hw.l2_cache_kb);
    let _ = writeln!(out, "L3 / SLC Cache: {l3_text}");
    let _ = writeln!(
        out,
        "CPU Load (Total / User / System): {} / {} / {}",
        snap.system.cpu_percent.format_with_unit(1, "%"),
        snap.system.cpu_user_percent.format_with_unit(1, "%"),
        snap.system.cpu_kernel_percent.format_with_unit(1, "%"),
    );
    let _ = writeln!(
        out,
        "Load Average (1m / 5m / 15m): {} / {} / {}",
        snap.system.load_avg_1m.format_with_unit(2, ""),
        snap.system.load_avg_5m.format_with_unit(2, ""),
        snap.system.load_avg_15m.format_with_unit(2, ""),
    );
    let _ = writeln!(out);
}

fn append_sysinfo_memory_section(
    out: &mut String,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== MEMORY ===");
    let _ = writeln!(out, "Installed RAM: {}", format_bytes(hw.total_ram_bytes));
    let _ = writeln!(
        out,
        "Used / Pressure: {} ({} used, {} pressure)",
        format_metric_bytes(&snap.system.mem_used_bytes),
        snap.system.mem_used_percent.format_with_unit(1, "%"),
        snap.system.system_pressure_percent.format_with_unit(1, "%"),
    );
    let _ = writeln!(
        out,
        "Active: {} | Wired: {} | Compressed: {} | Cached: {} | Free: {}",
        format_metric_bytes(&snap.system.mem_active_bytes),
        format_metric_bytes(&snap.system.mem_wired_bytes),
        format_metric_bytes(&snap.system.mem_compressed_bytes),
        format_metric_bytes(&snap.system.mem_cached_files_bytes),
        format_metric_bytes(&snap.system.mem_free_bytes),
    );
    let _ = writeln!(
        out,
        "Swap Used: {} / {} ({})",
        format_metric_bytes(&snap.system.swap_used_bytes),
        format_metric_bytes(&snap.system.swap_total_bytes),
        snap.system.swap_used_percent.format_with_unit(1, "%"),
    );
    let _ = writeln!(out);
}

fn append_sysinfo_graphics_section(
    out: &mut String,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== GRAPHICS & ANE ===");
    let gpu_label = if !snap.system.gpu_model.is_empty()
        && snap.system.gpu_model != "Windows Display Adapter"
    {
        snap.system.gpu_model.as_str()
    } else {
        hw.gpu_model.as_str()
    };
    let sp = &snap.hardware_telemetry.soc_power;
    let _ = writeln!(
        out,
        "GPU: {} ({})",
        gpu_label,
        hw.gpu_cores
            .map_or_else(|| "cores N/A".to_string(), |c| format!("{c} cores"))
    );
    let _ = writeln!(
        out,
        "GPU Utilization / Clock: {} @ {}",
        snap.system.gpu_utilization_percent.format_with_unit(1, "%"),
        sp.gpu_clock_mhz.format_with_unit(0, "MHz"),
    );
    let _ = writeln!(
        out,
        "GPU Memory (In-Use / Allocated): {} / {}",
        format_metric_bytes(&snap.system.gpu_in_use_memory_bytes),
        format_metric_bytes(&snap.system.gpu_alloc_memory_bytes),
    );
    let _ = writeln!(
        out,
        "ANE Residency / Power: {} / {}",
        sp.ane_active_residency_percent.format_with_unit(1, "%"),
        sp.ane_watts.format_with_unit(2, "W"),
    );
    let _ = writeln!(out);
}

fn append_sysinfo_storage_section(
    out: &mut String,
    storage_inspector: &[StorageInspectorEntry],
    volumes: &[VolumeSpaceSummary],
) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== STORAGE & SMART ===");
    if storage_inspector.is_empty() && volumes.is_empty() {
        let _ = writeln!(out, "No storage volumes reported.");
    } else {
        for dev in storage_inspector {
            let _ = writeln!(
                out,
                "Device {} [{}] ({}) | SMART: {} | Mount: {} | {} free / {}",
                dev.model_name,
                dev.bsd_name,
                dev.protocol,
                dev.smart_status,
                dev.mount_point.as_deref().unwrap_or("-"),
                format_bytes(dev.available_bytes),
                format_bytes(dev.total_bytes),
            );
        }
        for v in volumes {
            let _ = writeln!(
                out,
                "Volume {} ({}) | {} free / {}",
                v.mount_point,
                v.filesystem,
                format_metric_bytes(&v.available_bytes),
                format_metric_bytes(&v.total_bytes),
            );
        }
    }
    let _ = writeln!(out);
}

fn append_sysinfo_network_section(out: &mut String, snap: &SystemSnapshot) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== NETWORK ===");
    if snap.networks.is_empty() {
        let _ = writeln!(out, "No active network interfaces reported.");
    } else {
        for net in &snap.networks {
            let _ = writeln!(
                out,
                "{}: Rx {}/s | Tx {}/s | Total Rx {} / Tx {}",
                net.interface,
                format_metric_bytes(&net.rx_bytes_per_sec),
                format_metric_bytes(&net.tx_bytes_per_sec),
                format_metric_bytes(&net.rx_bytes_total),
                format_metric_bytes(&net.tx_bytes_total),
            );
        }
    }
    let _ = writeln!(out);
}

fn append_sysinfo_provenance_section(out: &mut String, snap: &SystemSnapshot) {
    use std::fmt::Write;
    let sp = &snap.hardware_telemetry.soc_power;
    let _ = writeln!(out, "=== SENSOR PROVENANCE ===");
    let _ = writeln!(
        out,
        "CPU: {} ({})",
        provenance_badge_label(
            snap,
            snap.system.cpu_percent.provenance.source,
            "Mach + IOReport"
        ),
        snap.source_name(snap.system.cpu_percent.provenance.source)
    );
    let _ = writeln!(
        out,
        "Memory: {} ({})",
        provenance_badge_label(
            snap,
            snap.system.mem_used_percent.provenance.source,
            "Mach vm_statistics64"
        ),
        snap.source_name(snap.system.mem_used_percent.provenance.source)
    );
    let _ = writeln!(
        out,
        "GPU: {} ({})",
        provenance_badge_label(
            snap,
            snap.system.gpu_utilization_percent.provenance.source,
            "IOReport GPU"
        ),
        snap.source_name(snap.system.gpu_utilization_percent.provenance.source)
    );
    let _ = writeln!(
        out,
        "Power / ANE: {} ({})",
        provenance_badge_label(snap, sp.package_watts.provenance.source, "IOReport Energy"),
        snap.source_name(sp.package_watts.provenance.source)
    );
    let _ = writeln!(
        out,
        "Thermals: {} ({})",
        provenance_badge_label(
            snap,
            snap.hardware_telemetry
                .thermals
                .max_die_celsius
                .provenance
                .source,
            "AppleSMC"
        ),
        snap.source_name(
            snap.hardware_telemetry
                .thermals
                .max_die_celsius
                .provenance
                .source
        )
    );
    if let Some(d) = snap.disks.first() {
        let _ = writeln!(
            out,
            "Disks: {} ({})",
            provenance_badge_label(
                snap,
                d.read_bytes_per_sec.provenance.source,
                "IOKit BlockStorage"
            ),
            snap.source_name(d.read_bytes_per_sec.provenance.source)
        );
    }
    if let Some(n) = snap.networks.first() {
        let _ = writeln!(
            out,
            "Network: {} ({})",
            provenance_badge_label(
                snap,
                n.rx_bytes_per_sec.provenance.source,
                "sysctl / if_data"
            ),
            snap.source_name(n.rx_bytes_per_sec.provenance.source)
        );
    }
}

/// Formats a structured plain-text system hardware, telemetry, and provenance report.
pub fn format_system_info_report(
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    volumes: &[VolumeSpaceSummary],
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(2048);
    let _ = writeln!(out, "Nexus System Information Report");
    let _ = writeln!(out, "Snapshot Generation: {}", snap.generation);
    let _ = writeln!(out);

    append_sysinfo_hardware_section(&mut out, snap, hw);
    append_sysinfo_memory_section(&mut out, snap, hw);
    append_sysinfo_graphics_section(&mut out, snap, hw);
    append_sysinfo_storage_section(&mut out, storage_inspector, volumes);
    append_sysinfo_network_section(&mut out, snap);
    append_sysinfo_provenance_section(&mut out, snap);
    out
}

/// Formats a single System Info category into a plain-text report.
pub fn format_system_info_category_report(
    category: SysInfoCategory,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    cache: &PlatformDataCache,
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "Nexus System Information — {}", category.label());
    let _ = writeln!(out, "Snapshot Generation: {}", snap.generation);
    let _ = writeln!(out);

    match category {
        SysInfoCategory::HardwareOverview => append_sysinfo_hardware_section(&mut out, snap, hw),
        SysInfoCategory::Memory => append_sysinfo_memory_section(&mut out, snap, hw),
        SysInfoCategory::GraphicsDisplays => append_sysinfo_graphics_section(&mut out, snap, hw),
        SysInfoCategory::Storage => {
            append_sysinfo_storage_section(&mut out, storage_inspector, &cache.volumes);
        }
        SysInfoCategory::PowerThermals => {
            let sp = &snap.hardware_telemetry.soc_power;
            let th = &snap.hardware_telemetry.thermals;
            let _ = writeln!(out, "=== POWER & THERMALS ===");
            let _ = writeln!(
                out,
                "Package Power: {} | System Input: {}",
                sp.package_watts.format_with_unit(2, "W"),
                sp.system_power_in_watts.format_with_unit(2, "W")
            );
            let _ = writeln!(
                out,
                "Rails (CPU / GPU / ANE / DRAM): {} / {} / {} / {}",
                sp.cpu_watts.format_with_unit(2, "W"),
                sp.gpu_watts.format_with_unit(2, "W"),
                sp.ane_watts.format_with_unit(2, "W"),
                sp.dram_watts.format_with_unit(2, "W"),
            );
            let _ = writeln!(
                out,
                "Max Die Temp: {} | Warning Level: {}",
                th.max_die_celsius.format_with_unit(1, "C"),
                th.warning_level.format_with_unit(0, "")
            );
            for s in &th.sensors {
                let _ = writeln!(
                    out,
                    "Sensor {}: {}",
                    s.name,
                    s.celsius.format_with_unit(1, "C")
                );
            }
        }
        SysInfoCategory::Wifi => {
            let _ = writeln!(out, "=== WI-FI ===");
            if let Some(ref rep) = cache.wifi_report {
                let _ = writeln!(
                    out,
                    "Interface: {} | Connected SSID: {}",
                    rep.interface,
                    rep.connected_ssid.as_deref().unwrap_or("None / Redacted")
                );
                for n in &rep.networks {
                    let _ = writeln!(
                        out,
                        "SSID {} | {} Ch {} | RSSI {} | Noise {} | {}",
                        n.ssid,
                        n.band.as_str(),
                        n.channel,
                        n.rssi_dbm.format_with_unit(0, "dBm"),
                        n.noise_dbm.format_with_unit(0, "dBm"),
                        n.security
                    );
                }
            } else {
                let _ = writeln!(out, "No Wi-Fi scan report cached yet.");
            }
        }
        SysInfoCategory::EthernetInterfaces => {
            let _ = writeln!(
                out,
                "Primary IP: {} | Subnet: {}",
                cache.primary_ip.as_deref().unwrap_or("Unavailable"),
                cache.subnet_input
            );
            append_sysinfo_network_section(&mut out, snap);
        }
        SysInfoCategory::OsHealthDiagnosis => {
            let health = HealthScoring::evaluate_snapshot(snap);
            let _ = writeln!(out, "=== OS & HEALTH DIAGNOSIS ===");
            let _ = writeln!(
                out,
                "Host: {} | OS: {} {} ({})",
                hw.hostname, hw.os_name, hw.os_version, hw.architecture
            );
            let _ = writeln!(
                out,
                "System Health: {:.0}/100 ({})",
                health.overall_score,
                health.overall_level.as_str()
            );
            let _ = writeln!(
                out,
                "Diagnosis: {} — {}",
                health.bottleneck.headline, health.bottleneck.explanation
            );
            for sub in [
                &health.cpu,
                &health.memory,
                &health.disk,
                &health.gpu,
                &health.thermal,
            ] {
                let _ = writeln!(
                    out,
                    "Subsystem {}: {} — {}",
                    sub.name,
                    sub.score
                        .map_or_else(|| "N/A".to_string(), |v| format!("{v:.0}/100")),
                    sub.summary
                );
            }
        }
        SysInfoCategory::StartupServices => {
            let _ = writeln!(out, "=== STARTUP & SERVICES ===");
            let _ = writeln!(
                out,
                "Startup Items: {} ({} enabled) | Services: {} ({} running)",
                cache.startup_items.len(),
                cache.startup_items.iter().filter(|i| i.is_enabled).count(),
                cache.services.len(),
                cache
                    .services
                    .iter()
                    .filter(|s| s.state == ServiceState::Running)
                    .count()
            );
            for i in cache.startup_items.iter().take(40) {
                let _ = writeln!(
                    out,
                    "[Startup] {} ({}) -> {}",
                    i.name,
                    if i.is_enabled { "Enabled" } else { "Disabled" },
                    i.command
                );
            }
            for s in cache.services.iter().take(40) {
                let _ = writeln!(
                    out,
                    "[Service] {} ({}) PID={}",
                    s.name,
                    s.state.as_str(),
                    s.pid.map_or_else(|| "-".to_string(), |p| p.to_string())
                );
            }
        }
        SysInfoCategory::Applications => {
            let _ = writeln!(out, "=== APPLICATIONS ===");
            let _ = writeln!(
                out,
                "Installed Applications: {}",
                cache.installed_apps.len()
            );
            for a in cache.installed_apps.iter().take(80) {
                let _ = writeln!(
                    out,
                    "{} (v{}) | {} | {}",
                    a.name,
                    a.version,
                    a.size_bytes
                        .map_or_else(|| "Unknown".to_string(), format_bytes),
                    a.bundle_id
                );
            }
        }
    }
    out
}

/// Formats a full Nexus diagnostics bundle combining System Info, Health Diagnosis, and Provider Provenance.
pub fn format_nexus_diagnostics_report(
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    cache: &PlatformDataCache,
) -> String {
    use std::fmt::Write;
    let mut out = format_system_info_report(snap, hw, storage_inspector, &cache.volumes);
    let health = HealthScoring::evaluate_snapshot(snap);
    let _ = writeln!(out);
    let _ = writeln!(out, "=== HEALTH & BOTTLENECK DIAGNOSTICS ===");
    let _ = writeln!(
        out,
        "Score: {:.0}/100 ({}) | Trend: {}",
        health.overall_score,
        health.overall_level.as_str(),
        cache.health_tracker.trend().as_str()
    );
    let _ = writeln!(
        out,
        "Bottleneck: {} — {}",
        health.bottleneck.headline, health.bottleneck.explanation
    );
    let _ = writeln!(
        out,
        "Coherence Contract: {} (clamped={}, unavailable={}, dedup={})",
        snap.first_coherence_fault().unwrap_or("Passed"),
        snap.coherence_repairs.percentages_clamped,
        snap.coherence_repairs.marked_unavailable,
        snap.coherence_repairs.duplicate_rows_dropped
    );
    let _ = writeln!(out, "=== PROVIDER HEALTH ===");
    for ph in &snap.provider_health {
        let _ = writeln!(
            out,
            "{}: {:?} (failures={}, err={})",
            ph.id,
            ph.state,
            ph.consecutive_failures,
            ph.last_error.as_deref().unwrap_or("none")
        );
    }
    out
}

/// Builds `(content, suggested_filename)` for the requested `SysInfoExportMode`.
pub fn format_system_info_export(
    mode: SysInfoExportMode,
    category: SysInfoCategory,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    cache: &PlatformDataCache,
) -> (String, String) {
    match mode {
        SysInfoExportMode::SelectedCategory => (
            format_system_info_category_report(category, snap, hw, storage_inspector, cache),
            format!("nexus-sysinfo-{}.txt", category.slug()),
        ),
        SysInfoExportMode::AllCategories => (
            format_system_info_report(snap, hw, storage_inspector, &cache.volumes),
            "nexus-system-info.txt".to_string(),
        ),
        SysInfoExportMode::NexusDiagnostics => (
            format_nexus_diagnostics_report(snap, hw, storage_inspector, cache),
            "nexus-diagnostics.txt".to_string(),
        ),
    }
}

/// Renders the System Information & Health view as a master-detail layout with a ~210px left
/// category rail (`Hardware`, `Network`, `Software`) and a clean right detail canvas.
/// Returns `Some((content, filename))` when the user triggers a `.txt` export.
#[allow(clippy::too_many_arguments)]
pub fn draw_system_info_and_health_view(
    ui: &mut egui::Ui,
    snap: &SystemSnapshot,
    cache: &mut PlatformDataCache,
    storage_inspector: &[StorageInspectorEntry],
    active_category: &mut SysInfoCategory,
    wifi_slot: &Arc<Mutex<Option<WirelessScanReport>>>,
    accent: Color32,
) -> Option<(String, String)> {
    cache.poll_async_workers();
    if cache.volumes.is_empty() {
        cache.volumes = collect_mounted_volumes();
    }
    cache.refresh_health_trends();
    let hw = cache.ensure_hardware().clone();
    let plat = HostPlatform::current();
    let mut export_request: Option<(String, String)> = None;

    if let Some((_, _, at)) = &cache.sysinfo_export_status
        && at.elapsed() > Duration::from_secs(6)
    {
        cache.sysinfo_export_status = None;
    }

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            hig_view_header(
                ui,
                "System Information",
                "Hardware profile, network interfaces, OS health diagnostics, and installed software inventory.",
                accent,
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            ui.menu_button("Export...", |ui| {
                for mode in [
                    SysInfoExportMode::SelectedCategory,
                    SysInfoExportMode::AllCategories,
                    SysInfoExportMode::NexusDiagnostics,
                ] {
                    if ui.button(mode.label()).clicked() {
                        export_request = Some(format_system_info_export(
                            mode,
                            *active_category,
                            snap,
                            &hw,
                            storage_inspector,
                            cache,
                        ));
                        ui.close();
                    }
                }
            });
            if ui.button("Copy Report").clicked() {
                let report = format_system_info_report(snap, &hw, storage_inspector, &cache.volumes);
                ui.ctx().copy_text(report);
                cache.sysinfo_export_status = Some((
                    "Copied report to clipboard.".to_string(),
                    false,
                    Instant::now(),
                ));
            }
            if let Some((msg, is_err, _)) = &cache.sysinfo_export_status {
                let col = if *is_err { hig_red(ui) } else { hig_green(ui) };
                hig_status_pill(ui, msg, col);
            }
        });
    });

    let host_prov = match plat {
        HostPlatform::MacOs => "sysctl + IOKit",
        HostPlatform::Windows => "Win32 / WMI",
        HostPlatform::Linux => "procfs / sysfs",
    };
    let cpu_prov = provenance_badge_label(
        snap,
        snap.system.cpu_percent.provenance.source,
        "Mach + IOReport",
    );
    let mem_prov = provenance_badge_label(
        snap,
        snap.system.mem_used_percent.provenance.source,
        "Mach vm_statistics64",
    );
    let gpu_prov = provenance_badge_label(
        snap,
        snap.system.gpu_utilization_percent.provenance.source,
        "IOReport GPU",
    );
    let disk_prov = snap.disks.first().map_or("IOKit BlockStorage", |d| {
        provenance_badge_label(
            snap,
            d.read_bytes_per_sec.provenance.source,
            "IOKit BlockStorage",
        )
    });
    let net_prov = snap.networks.first().map_or("sysctl / if_data", |n| {
        provenance_badge_label(
            snap,
            n.rx_bytes_per_sec.provenance.source,
            "sysctl / if_data",
        )
    });
    let power_prov = provenance_badge_label(
        snap,
        snap.hardware_telemetry
            .soc_power
            .package_watts
            .provenance
            .source,
        "IOReport Energy",
    );

    let content_h = (ui.available_height() - 4.0).max(240.0);
    let avail_w = ui.available_width().max(440.0);
    let rail_w = 210.0_f32.min((avail_w * 0.34).max(175.0));

    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, content_h),
        egui::Layout::left_to_right(egui::Align::TOP),
        |ui| {
            // Left ~210px Category Rail (matching Performance master-detail style)
            ui.allocate_ui_with_layout(
                Vec2::new(rail_w, content_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("sysinfo_category_rail_scroll")
                        .max_height(content_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_min_width(rail_w);
                            for group in SysInfoGroup::ALL {
                                ui.add_space(SPACE_XS);
                                ui.label(
                                    RichText::new(group.label().to_ascii_uppercase())
                                        .font(FontId::proportional(11.0))
                                        .strong()
                                        .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(3.0);
                                for &cat in group.categories() {
                                    let selected = *active_category == cat;
                                    let fill = if selected {
                                        Color32::from_rgba_unmultiplied(
                                            accent.r(),
                                            accent.g(),
                                            accent.b(),
                                            if ui.visuals().dark_mode { 38 } else { 26 },
                                        )
                                    } else {
                                        ui.visuals().extreme_bg_color
                                    };
                                    let stroke = if selected {
                                        Stroke::new(
                                            1.25,
                                            Color32::from_rgba_unmultiplied(
                                                accent.r(),
                                                accent.g(),
                                                accent.b(),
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
                                                        accent,
                                                    );
                                                } else {
                                                    ui.painter().circle_filled(
                                                        dot_rect.center(),
                                                        3.0,
                                                        ui.visuals().weak_text_color(),
                                                    );
                                                }
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(cat.label())
                                                            .font(FontId::proportional(TEXT_BODY))
                                                            .strong()
                                                            .color(if selected {
                                                                ui.visuals().strong_text_color()
                                                            } else {
                                                                ui.visuals().text_color()
                                                            }),
                                                    )
                                                    .truncate(),
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        *active_category = cat;
                                    }
                                    ui.add_space(SPACE_XS);
                                }
                            }
                        });
                },
            );

            ui.add_space(SPACE_SM);

            // Right Detail Canvas
            let detail_w = ui.available_width().max(260.0);
            ui.allocate_ui_with_layout(
                Vec2::new(detail_w, content_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("sysinfo_detail_canvas_scroll")
                        .max_height(content_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_min_width((detail_w - 6.0).max(240.0));
                            match *active_category {
                                SysInfoCategory::HardwareOverview => {
                                    let uptime_str = match snap.system.uptime_seconds.reading {
                                        MetricReading::Measured { value, .. } => {
                                            format_uptime_hms(value)
                                        }
                                        _ => snap.system.uptime_seconds.format_with_unit(0, "s"),
                                    };
                                    let tier_summary = if !hw.perf_levels.is_empty() {
                                        format_perf_levels(&hw.perf_levels)
                                    } else {
                                        format!("{}P + {}E", hw.p_cores, hw.e_cores)
                                    };
                                    let l3_text = if hw.l3_cache_kb == 0
                                        && hw.architecture.eq_ignore_ascii_case("arm64")
                                    {
                                        "System Level Cache (Unified)".to_string()
                                    } else {
                                        format!("{} KiB", hw.l3_cache_kb)
                                    };
                                    let startup_disk_summary = if let Some(dev) = storage_inspector
                                        .iter()
                                        .find(|s| s.mount_point.as_deref() == Some("/") || s.is_internal)
                                        .or_else(|| storage_inspector.first())
                                    {
                                        format!(
                                            "{} ({} free)",
                                            format_bytes(dev.total_bytes),
                                            format_bytes(dev.available_bytes)
                                        )
                                    } else if let Some(vol) = cache
                                        .volumes
                                        .iter()
                                        .find(|v| v.mount_point == "/")
                                        .or_else(|| cache.volumes.first())
                                    {
                                        format!(
                                            "{} ({} free)",
                                            format_metric_bytes(&vol.total_bytes),
                                            format_metric_bytes(&vol.available_bytes)
                                        )
                                    } else {
                                        "Measuring...".to_string()
                                    };
                                    let sp = &snap.hardware_telemetry.soc_power;

                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Hardware Overview",
                                            &format!("{} · {} {}", hw.hostname, hw.os_name, hw.os_version),
                                            host_prov,
                                            hig_gray(ui),
                                        );
                                        let proc_str = if plat.is_macos() {
                                            format!("{} ({} cores: {})", hw.chip_model, hw.physical_cores, tier_summary)
                                        } else {
                                            format!("{} ({} physical / {} logical threads)", hw.chip_model, hw.physical_cores, hw.logical_cores)
                                        };
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_hw_overview_grid",
                                            &[
                                                ("Model / Firmware", if hw.firmware_version.is_empty() { "Unavailable".into() } else { hw.firmware_version.to_string() }),
                                                ("Processor", proc_str),
                                                ("Memory", format!("{} {}", format_bytes(hw.total_ram_bytes), if plat.is_macos() { "Unified" } else { "Physical RAM" })),
                                                ("Startup Disk", startup_disk_summary),
                                                ("Architecture", hw.architecture.to_string()),
                                                ("L2 / L3 Cache", format!("{} KiB / {}", hw.l2_cache_kb, l3_text)),
                                                ("Uptime", uptime_str),
                                            ],
                                        );
                                    });
                                    ui.add_space(SPACE_SM);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Processor Activity & Clusters",
                                            "Live CPU load distribution and cluster operating clocks.",
                                            cpu_prov,
                                            hig_blue(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_hw_cpu_grid",
                                            &[
                                                ("Total / User / System", format!("{} / {} / {}", snap.system.cpu_percent.format_with_unit(1, "%"), snap.system.cpu_user_percent.format_with_unit(1, "%"), snap.system.cpu_kernel_percent.format_with_unit(1, "%"))),
                                                ("Load Average (1m / 5m / 15m)", format!("{} / {} / {}", snap.system.load_avg_1m.format_with_unit(2, ""), snap.system.load_avg_5m.format_with_unit(2, ""), snap.system.load_avg_15m.format_with_unit(2, ""))),
                                                ("P-Cluster Clock / Residency", format!("{} · {}", sp.p_cluster_mhz.format_with_unit(0, "MHz"), sp.p_cluster_active_residency_percent.format_with_unit(1, "%"))),
                                                ("E-Cluster Clock / Residency", format!("{} · {}", sp.e_cluster_mhz.format_with_unit(0, "MHz"), sp.e_cluster_active_residency_percent.format_with_unit(1, "%"))),
                                            ],
                                        );
                                    });
                                }
                                SysInfoCategory::Memory => {
                                    let total_b = measured_val_f64(&snap.system.mem_total_bytes)
                                        .max(hw.total_ram_bytes as f64)
                                        .max(1.0);
                                    let active_b = measured_val_f64(&snap.system.mem_active_bytes);
                                    let wired_b = measured_val_f64(&snap.system.mem_wired_bytes);
                                    let comp_b = measured_val_f64(&snap.system.mem_compressed_bytes);
                                    let cached_b = measured_val_f64(&snap.system.mem_cached_files_bytes);
                                    let free_b = measured_val_f64(&snap.system.mem_free_bytes);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            if plat.is_macos() { "Unified Memory" } else { "Physical Memory" },
                                            if plat.is_macos() {
                                                "Unified LPDDR pool shared across CPU, GPU, and Neural Engine."
                                            } else {
                                                "Physical RAM composition across active, wired, compressed, and cached pages."
                                            },
                                            mem_prov,
                                            hig_purple(ui),
                                        );
                                        let segs = [
                                            ("Active", active_b, Color32::from_rgb(10, 132, 255)),
                                            ("Wired", wired_b, Color32::from_rgb(255, 159, 10)),
                                            ("Compressed", comp_b, Color32::from_rgb(191, 90, 242)),
                                            ("Cached", cached_b, Color32::from_rgb(48, 209, 88)),
                                            ("Free", free_b, Color32::from_rgb(72, 82, 96)),
                                        ];
                                        let sum_b: f64 = segs.iter().map(|s| s.1).sum::<f64>().max(total_b);
                                        let (bar_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width().max(120.0), 16.0),
                                            egui::Sense::hover(),
                                        );
                                        let painter = ui.painter_at(bar_rect);
                                        let bar_bg = if ui.visuals().dark_mode {
                                            Color32::from_rgb(14, 18, 26)
                                        } else {
                                            Color32::from_rgb(230, 234, 240)
                                        };
                                        painter.rect_filled(bar_rect, CornerRadius::same(4), bar_bg);
                                        let mut x = bar_rect.min.x;
                                        for (_name, bytes, col) in segs {
                                            let w = ((bytes / sum_b) as f32) * bar_rect.width();
                                            if w > 0.5 {
                                                painter.rect_filled(
                                                    Rect::from_min_size(Pos2::new(x, bar_rect.min.y), Vec2::new(w, bar_rect.height())),
                                                    CornerRadius::ZERO,
                                                    col,
                                                );
                                                x += w;
                                            }
                                        }
                                        ui.add_space(SPACE_SM);
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_memory_grid",
                                            &[
                                                ("Installed RAM", format_bytes(total_b as u64)),
                                                ("Used / Pressure", format!("{} ({} used, {} pressure)", format_metric_bytes(&snap.system.mem_used_bytes), snap.system.mem_used_percent.format_with_unit(1, "%"), snap.system.system_pressure_percent.format_with_unit(1, "%"))),
                                                ("Active", format_bytes(active_b as u64)),
                                                ("Wired", format_bytes(wired_b as u64)),
                                                ("Compressed", format_bytes(comp_b as u64)),
                                                ("Cached Files", format_bytes(cached_b as u64)),
                                                ("Free", format_bytes(free_b as u64)),
                                                ("Swap Used / Total", format!("{} / {} ({})", format_metric_bytes(&snap.system.swap_used_bytes), format_metric_bytes(&snap.system.swap_total_bytes), snap.system.swap_used_percent.format_with_unit(1, "%"))),
                                            ],
                                        );
                                    });
                                }
                                SysInfoCategory::GraphicsDisplays => {
                                    let sp = &snap.hardware_telemetry.soc_power;
                                    let gpu_label = if !snap.system.gpu_model.is_empty()
                                        && snap.system.gpu_model != "Windows Display Adapter"
                                    {
                                        snap.system.gpu_model.as_str()
                                    } else {
                                        hw.gpu_model.as_str()
                                    };
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Graphics / Displays & Neural Engine",
                                            "GPU accelerator hardware, clock, memory allocation, and media/ANE engines.",
                                            gpu_prov,
                                            hig_green(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_gpu_grid",
                                            &[
                                                ("Graphics Adapter", gpu_label.to_string()),
                                                ("GPU Cores", hw.gpu_cores.map_or_else(|| "Unavailable".to_string(), |c| format!("{c} cores"))),
                                                ("GPU Utilization", snap.system.gpu_utilization_percent.format_with_unit(1, "%")),
                                                ("GPU Clock", sp.gpu_clock_mhz.format_with_unit(0, "MHz")),
                                                ("GPU Memory In-Use", format_metric_bytes(&snap.system.gpu_in_use_memory_bytes)),
                                                ("GPU Memory Allocated", format_metric_bytes(&snap.system.gpu_alloc_memory_bytes)),
                                                ("GPU Power", sp.gpu_watts.format_with_unit(2, "W")),
                                                ("ANE Active Residency", sp.ane_active_residency_percent.format_with_unit(1, "%")),
                                                ("ANE Power", sp.ane_watts.format_with_unit(2, "W")),
                                            ],
                                        );
                                        if !sp.media_blocks.is_empty() {
                                            ui.add_space(SPACE_SM);
                                            egui::CollapsingHeader::new("Media Engine Blocks")
                                                .default_open(false)
                                                .show(ui, |ui| {
                                                    let rows: Vec<(&str, String)> = sp
                                                        .media_blocks
                                                        .iter()
                                                        .map(|m| (m.label.as_str(), m.active_residency_percent.format_with_unit(1, "%")))
                                                        .collect();
                                                    draw_striped_kv_grid(ui, "sysinfo_media_blocks_grid", &rows);
                                                });
                                        }
                                    });
                                }
                                SysInfoCategory::Storage => {
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Storage Devices & SMART",
                                            "Physical block devices, bus protocols, SMART health, and mounted filesystems.",
                                            disk_prov,
                                            hig_amber(ui),
                                        );
                                        if storage_inspector.is_empty() {
                                            ui.label("Inspecting physical storage devices...");
                                        } else {
                                            for (idx, dev) in storage_inspector.iter().enumerate() {
                                                let title = format!(
                                                    "{} [{}] · {} · SMART: {}",
                                                    dev.model_name, dev.bsd_name, dev.protocol, dev.smart_status
                                                );
                                                egui::CollapsingHeader::new(RichText::new(title).strong())
                                                    .id_salt(("sysinfo_storage_dev", idx))
                                                    .default_open(idx == 0)
                                                    .show(ui, |ui| {
                                                        draw_striped_kv_grid(
                                                            ui,
                                                            &format!("sysinfo_storage_dev_grid_{idx}"),
                                                            &[
                                                                ("BSD Device", dev.bsd_name.to_string()),
                                                                ("Protocol / Bus", dev.protocol.to_string()),
                                                                ("SMART Status", dev.smart_status.to_string()),
                                                                ("File System", dev.file_system.as_deref().unwrap_or("Unknown").to_string()),
                                                                ("Mount Point", dev.mount_point.as_deref().unwrap_or("-").to_string()),
                                                                ("Capacity", format!("{} free / {}", format_bytes(dev.available_bytes), format_bytes(dev.total_bytes))),
                                                                ("Location", if dev.is_internal { "Internal" } else { "External" }.to_string()),
                                                            ],
                                                        );
                                                    });
                                            }
                                        }
                                    });
                                    ui.add_space(SPACE_SM);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Mounted Volumes",
                                            "Logical filesystems and free capacity across active mount points.",
                                            disk_prov,
                                            hig_blue(ui),
                                        );
                                        egui::Grid::new("sysinfo_volumes_grid")
                                            .num_columns(5)
                                            .striped(true)
                                            .spacing([14.0, 5.0])
                                            .show(ui, |ui| {
                                                ui.label(RichText::new("Mount").strong());
                                                ui.label(RichText::new("FS").strong());
                                                ui.label(RichText::new("Total").strong());
                                                ui.label(RichText::new("Available").strong());
                                                ui.label(RichText::new("Used %").strong());
                                                ui.end_row();
                                                for v in &cache.volumes {
                                                    ui.label(v.mount_point.as_str());
                                                    ui.label(v.filesystem.as_str());
                                                    ui.label(format_metric_bytes(&v.total_bytes));
                                                    ui.label(format_metric_bytes(&v.available_bytes));
                                                    ui.label(v.used_percent.format_with_unit(1, "%"));
                                                    ui.end_row();
                                                }
                                            });
                                    });
                                }
                                SysInfoCategory::PowerThermals => {
                                    let sp = &snap.hardware_telemetry.soc_power;
                                    let th = &snap.hardware_telemetry.thermals;
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Power & Thermals",
                                            "SoC package rails, system input power, cluster clocks, and SMC thermal sensors.",
                                            power_prov,
                                            hig_amber(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_power_grid",
                                            &[
                                                ("Package Power", sp.package_watts.format_with_unit(2, "W")),
                                                ("System Power Input", sp.system_power_in_watts.format_with_unit(2, "W")),
                                                ("CPU / GPU / ANE / DRAM", format!("{} / {} / {} / {}", sp.cpu_watts.format_with_unit(2, "W"), sp.gpu_watts.format_with_unit(2, "W"), sp.ane_watts.format_with_unit(2, "W"), sp.dram_watts.format_with_unit(2, "W"))),
                                                ("Max Die Temperature", th.max_die_celsius.format_with_unit(1, "°C")),
                                                ("Thermal Warning Level", th.warning_level.format_with_unit(0, "")),
                                                ("SoC Floor Residency", sp.soc_floor_residency_percent.format_with_unit(1, "%")),
                                            ],
                                        );
                                        if !th.sensors.is_empty() {
                                            ui.add_space(SPACE_SM);
                                            egui::CollapsingHeader::new(format!("Thermal Sensors ({})", th.sensors.len()))
                                                .default_open(true)
                                                .show(ui, |ui| {
                                                    let rows: Vec<(&str, String)> = th
                                                        .sensors
                                                        .iter()
                                                        .take(24)
                                                        .map(|s| (s.name.as_str(), s.celsius.format_with_unit(1, "°C")))
                                                        .collect();
                                                    draw_striped_kv_grid(ui, "sysinfo_thermal_sensors_grid", &rows);
                                                });
                                        }
                                    });
                                }
                                SysInfoCategory::Wifi => {
                                    if cache.wifi_report.is_none() && !cache.wifi_scanning {
                                        cache.wifi_scanning = true;
                                        let slot = Arc::clone(wifi_slot);
                                        std::thread::spawn(move || {
                                            let rep = scan_wifi();
                                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rep);
                                        });
                                    }
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                hig_card_header_with_pill(
                                                    ui,
                                                    "Wi-Fi Interface & Spectrum",
                                                    "Current wireless association, RF signal-to-noise metrics, and nearby APs.",
                                                    net_prov,
                                                    hig_green(ui),
                                                );
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                                if ui.add_enabled(!cache.wifi_scanning, egui::Button::new("Rescan Wi-Fi")).clicked() {
                                                    cache.wifi_scanning = true;
                                                    let slot = Arc::clone(wifi_slot);
                                                    std::thread::spawn(move || {
                                                        let rep = scan_wifi();
                                                        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rep);
                                                    });
                                                }
                                            });
                                        });
                                        if let Some(ref rep) = cache.wifi_report {
                                            let conn = rep.networks.iter().find(|n| n.is_connected);
                                            draw_striped_kv_grid(
                                                ui,
                                                "sysinfo_wifi_kv",
                                                &[
                                                    ("Interface", rep.interface.to_string()),
                                                    ("Connected SSID", rep.connected_ssid.as_deref().unwrap_or("Redacted / None").to_string()),
                                                    ("Band / Channel", conn.map_or_else(|| "-".into(), |c| format!("{} · Ch {}", c.band.as_str(), c.channel))),
                                                    ("Signal / Noise", conn.map_or_else(|| "-".into(), |c| format!("{} / {}", c.rssi_dbm.format_with_unit(0, "dBm"), c.noise_dbm.format_with_unit(0, "dBm")))),
                                                    ("Nearby Access Points", rep.networks.len().to_string()),
                                                ],
                                            );
                                            if !rep.networks.is_empty() {
                                                ui.add_space(SPACE_SM);
                                                egui::CollapsingHeader::new(format!("Nearby Networks ({})", rep.networks.len()))
                                                    .default_open(true)
                                                    .show(ui, |ui| {
                                                        egui::Grid::new("sysinfo_wifi_ap_grid")
                                                            .num_columns(5)
                                                            .striped(true)
                                                            .spacing([12.0, 5.0])
                                                            .show(ui, |ui| {
                                                                ui.label(RichText::new("SSID").strong());
                                                                ui.label(RichText::new("Band").strong());
                                                                ui.label(RichText::new("Ch").strong());
                                                                ui.label(RichText::new("RSSI").strong());
                                                                ui.label(RichText::new("Security").strong());
                                                                ui.end_row();
                                                                for n in rep.networks.iter().take(20) {
                                                                    ui.label(n.ssid.as_str());
                                                                    ui.label(n.band.as_str());
                                                                    ui.label(n.channel.to_string());
                                                                    ui.label(n.rssi_dbm.format_with_unit(0, "dBm"));
                                                                    ui.label(n.security.as_str());
                                                                    ui.end_row();
                                                                }
                                                            });
                                                    });
                                            }
                                        } else {
                                            ui.label("Scanning Wi-Fi interface in background...");
                                        }
                                    });
                                }
                                SysInfoCategory::EthernetInterfaces => {
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Ethernet / Network Interfaces",
                                            "Primary IP assignment, subnet, live Rx/Tx rates, and cumulative byte counters.",
                                            net_prov,
                                            hig_green(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_eth_summary_kv",
                                            &[
                                                ("Primary IP", cache.primary_ip.clone().unwrap_or_else(|| "Unavailable".into())),
                                                ("Detected Subnet", cache.subnet_input.clone()),
                                                ("Active Interfaces", snap.networks.len().to_string()),
                                            ],
                                        );
                                        ui.add_space(SPACE_SM);
                                        if snap.networks.is_empty() {
                                            ui.label("No active network interface metrics available.");
                                        } else {
                                            egui::Grid::new("sysinfo_net_grid")
                                                .num_columns(4)
                                                .striped(true)
                                                .spacing([14.0, 5.0])
                                                .show(ui, |ui| {
                                                    ui.label(RichText::new("Interface").strong());
                                                    ui.label(RichText::new("Rx / sec").strong());
                                                    ui.label(RichText::new("Tx / sec").strong());
                                                    ui.label(RichText::new("Total Rx / Tx").strong());
                                                    ui.end_row();
                                                    for net in &snap.networks {
                                                        ui.label(net.interface.as_str());
                                                        ui.label(format!("{}/s", format_metric_bytes(&net.rx_bytes_per_sec)));
                                                        ui.label(format!("{}/s", format_metric_bytes(&net.tx_bytes_per_sec)));
                                                        ui.label(format!(
                                                            "{} / {}",
                                                            format_metric_bytes(&net.rx_bytes_total),
                                                            format_metric_bytes(&net.tx_bytes_total)
                                                        ));
                                                        ui.end_row();
                                                    }
                                                });
                                        }
                                    });
                                }
                                SysInfoCategory::OsHealthDiagnosis => {
                                    let health = HealthScoring::evaluate_snapshot(snap);
                                    let trend = cache.health_tracker.trend();
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "OS & Health Diagnosis",
                                            "Operating system build, composite health score, bottleneck diagnosis, and subsystem grades.",
                                            host_prov,
                                            health_level_hig_color(ui, health.overall_level),
                                        );
                                        ui.horizontal(|ui| {
                                            draw_health_ring_gauge(ui, health.overall_score, health.overall_level, trend);
                                            ui.add_space(SPACE_MD);
                                            ui.vertical(|ui| {
                                                let (sev_label, sev_col) = match health.bottleneck.severity {
                                                    BottleneckSeverity::None => ("Healthy", hig_green(ui)),
                                                    BottleneckSeverity::Mild => ("Mild Load", hig_blue(ui)),
                                                    BottleneckSeverity::Moderate => ("Moderate Bottleneck", hig_amber(ui)),
                                                    BottleneckSeverity::Severe => ("Severe Bottleneck", hig_red(ui)),
                                                };
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new(format!("Score: {:.0}/100 ({})", health.overall_score, health.overall_level.as_str())).strong());
                                                    hig_status_pill(ui, sev_label, sev_col);
                                                });
                                                ui.label(RichText::new(health.bottleneck.headline.as_str()).strong());
                                                ui.label(RichText::new(health.bottleneck.explanation.as_str()).font(FontId::proportional(TEXT_CAPTION)).color(ui.visuals().weak_text_color()));
                                                if !health.bottleneck.upgrade_advice.is_empty() {
                                                    ui.label(RichText::new(format!("Tip: {}", health.bottleneck.upgrade_advice)).font(FontId::proportional(TEXT_CAPTION)).color(accent));
                                                }
                                            });
                                        });
                                        ui.add_space(SPACE_SM);
                                        egui::Grid::new("sysinfo_subhealth_grid")
                                            .num_columns(3)
                                            .striped(true)
                                            .spacing([14.0, 5.0])
                                            .show(ui, |ui| {
                                                ui.label(RichText::new("Subsystem").strong());
                                                ui.label(RichText::new("Grade").strong());
                                                ui.label(RichText::new("Assessment").strong());
                                                ui.end_row();
                                                for sub in [&health.cpu, &health.memory, &health.disk, &health.gpu, &health.thermal] {
                                                    ui.label(RichText::new(sub.name.as_str()).strong());
                                                    let badge = sub.score.map_or_else(|| "N/A".to_string(), |v| format!("{v:.0}/100"));
                                                    let col = match sub.score {
                                                        Some(v) if v >= 80.0 => hig_green(ui),
                                                        Some(v) if v >= 60.0 => hig_amber(ui),
                                                        Some(_) => hig_red(ui),
                                                        None => hig_gray(ui),
                                                    };
                                                    hig_status_pill(ui, &badge, col);
                                                    ui.label(sub.summary.as_str());
                                                    ui.end_row();
                                                }
                                            });
                                    });
                                    ui.add_space(SPACE_SM);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                hig_card_header(ui, "Health Trends", "Composite health, CPU, and memory trajectory over time.", accent);
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                                for (idx, lbl) in [(2usize, "30d"), (1, "7d"), (0, "24h")] {
                                                    if ui.selectable_label(cache.health_trend_window == idx, lbl).clicked() {
                                                        cache.health_trend_window = idx;
                                                        cache.refresh_health_trends();
                                                    }
                                                }
                                            });
                                        });
                                        let trend_action = draw_health_trend_sparkline(
                                            ui,
                                            &cache.health_trend_points,
                                            &cache.health_tracker,
                                            &mut cache.health_time_travel,
                                            accent,
                                        );
                                        match trend_action {
                                            HealthTrendAction::PinMoment(ts) => {
                                                cache.request_process_moment(ts);
                                            }
                                            HealthTrendAction::SelectRange(a, b) => {
                                                cache.request_process_range(a, b);
                                            }
                                            HealthTrendAction::None => {}
                                        }
                                    });
                                    match cache.health_time_travel.selection.clone() {
                                        HealthTimeTravelSelection::PinnedMoment {
                                            target_ts,
                                            resolved_bucket_ts,
                                        } => {
                                            ui.add_space(SPACE_SM);
                                            let display_ts = resolved_bucket_ts.unwrap_or(target_ts);
                                            let banner_detail = format!(
                                                "Pinned Moment · {}",
                                                format_unix_timestamp_utc(display_ts)
                                            );
                                            let mut return_live = false;
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    hig_status_pill(ui, "Pinned Moment", accent);
                                                    ui.label(RichText::new(banner_detail).strong());
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if ui.button("Return to Live").clicked() {
                                                                return_live = true;
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                            ui.add_space(SPACE_SM);
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                hig_card_header_with_pill(
                                                    ui,
                                                    "Top Resource Consumers",
                                                    "Recorded top processes at the pinned historical bucket.",
                                                    "Pinned Moment",
                                                    accent,
                                                );
                                                if cache.health_time_travel.loading {
                                                    ui.label("Loading historical process snapshot...");
                                                } else if cache.health_time_travel.moment_rows.is_empty() {
                                                    ui.label("No process rollup samples found within ±120s of this timestamp.");
                                                } else {
                                                    egui::Grid::new("health_top_consumers_moment")
                                                        .num_columns(6)
                                                        .striped(true)
                                                        .spacing([12.0, 5.0])
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new("Process").strong());
                                                            ui.label(RichText::new("CPU %").strong());
                                                            ui.label(RichText::new("Memory").strong());
                                                            ui.label(RichText::new("GPU %").strong());
                                                            ui.label(RichText::new("Disk").strong());
                                                            ui.label(RichText::new("Net").strong());
                                                            ui.end_row();
                                                            for row in &cache.health_time_travel.moment_rows {
                                                                ui.label(format!("{} (PID {})", row.process_name, row.pid));
                                                                ui.label(format!("{:.1}%", row.cpu_percent));
                                                                ui.label(format_bytes(row.memory_bytes));
                                                                ui.label(format!("{:.1}%", row.gpu_percent));
                                                                ui.label(format!("{}/s", format_bytes(row.disk_bps)));
                                                                ui.label(format!("{}/s", format_bytes(row.net_bps)));
                                                                ui.end_row();
                                                            }
                                                        });
                                                }
                                            });
                                            if return_live {
                                                cache.health_time_travel.return_to_live();
                                            }
                                        }
                                        HealthTimeTravelSelection::Range { from_ts, to_ts } => {
                                            ui.add_space(SPACE_SM);
                                            let banner_detail = format!(
                                                "Historical Window · {} to {}",
                                                format_unix_timestamp_utc(from_ts),
                                                format_unix_timestamp_utc(to_ts)
                                            );
                                            let mut return_live = false;
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    hig_status_pill(ui, "Historical Window", hig_amber(ui));
                                                    ui.label(RichText::new(banner_detail).strong());
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if ui.button("Return to Live").clicked() {
                                                                return_live = true;
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                            ui.add_space(SPACE_SM);
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                hig_card_header_with_pill(
                                                    ui,
                                                    "Top Resource Consumers",
                                                    "Aggregated process CPU, memory, GPU, disk, and network peaks across the selected window.",
                                                    "Historical Window",
                                                    hig_amber(ui),
                                                );
                                                if cache.health_time_travel.loading {
                                                    ui.label("Loading historical window rollups...");
                                                } else if cache.health_time_travel.range_rows.is_empty() {
                                                    ui.label("No process rollup samples recorded in this time window.");
                                                } else {
                                                    egui::Grid::new("health_top_consumers_range")
                                                        .num_columns(6)
                                                        .striped(true)
                                                        .spacing([12.0, 5.0])
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new("Process").strong());
                                                            ui.label(RichText::new("Avg / Peak CPU").strong());
                                                            ui.label(RichText::new("Peak Memory").strong());
                                                            ui.label(RichText::new("Avg GPU").strong());
                                                            ui.label(RichText::new("Peak Disk").strong());
                                                            ui.label(RichText::new("Peak Net").strong());
                                                            ui.end_row();
                                                            for row in &cache.health_time_travel.range_rows {
                                                                ui.label(&row.process_name);
                                                                ui.label(format!(
                                                                    "{:.1}% / {:.1}%",
                                                                    row.avg_cpu_percent, row.peak_cpu_percent
                                                                ));
                                                                ui.label(format_bytes(row.peak_memory_bytes));
                                                                ui.label(format!("{:.1}%", row.avg_gpu_percent));
                                                                ui.label(format!("{}/s", format_bytes(row.peak_disk_bps)));
                                                                ui.label(format!("{}/s", format_bytes(row.peak_net_bps)));
                                                                ui.end_row();
                                                            }
                                                        });
                                                }
                                            });
                                            if return_live {
                                                cache.health_time_travel.return_to_live();
                                            }
                                        }
                                        HealthTimeTravelSelection::Live => {
                                            if !health.top_consumers.is_empty() {
                                                ui.add_space(SPACE_SM);
                                                hig_card(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    hig_card_header_with_pill(ui, "Top Resource Consumers", "Active processes ranked by combined CPU and memory impact.", "Live Snapshot", hig_blue(ui));
                                                    egui::Grid::new("health_top_consumers")
                                                        .num_columns(5)
                                                        .striped(true)
                                                        .spacing([12.0, 5.0])
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new("Process").strong());
                                                            ui.label(RichText::new("PID").strong());
                                                            ui.label(RichText::new("CPU %").strong());
                                                            ui.label(RichText::new("Memory").strong());
                                                            ui.label(RichText::new("Impact").strong());
                                                            ui.end_row();
                                                            for c in health.top_consumers.iter().take(6) {
                                                                ui.label(c.name.as_str());
                                                                ui.label(c.key.pid.to_string());
                                                                ui.label(c.cpu_percent.map_or_else(|| "n/a".into(), |v| format!("{v:.1}%")));
                                                                ui.label(c.memory_bytes.map_or_else(|| "n/a".into(), |b| format_bytes(b as u64)));
                                                                ui.label(format!("{:.0}", c.impact_score));
                                                                ui.end_row();
                                                            }
                                                        });
                                                });
                                            }
                                        }
                                    }
                                }
                                SysInfoCategory::StartupServices => {
                                    if cache.startup_items.is_empty() {
                                        cache.startup_items = list_startup_items();
                                    }
                                    if cache.services.is_empty() {
                                        cache.services = list_services();
                                    }
                                    let running_svcs = cache.services.iter().filter(|s| s.state == ServiceState::Running).count();
                                    let enabled_startup = cache.startup_items.iter().filter(|i| i.is_enabled).count();
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Startup & Services",
                                            "Registered login items, LaunchAgents/Daemons, and active background services.",
                                            host_prov,
                                            hig_blue(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_startup_svc_summary",
                                            &[
                                                ("Startup Items", format!("{} total ({} enabled)", cache.startup_items.len(), enabled_startup)),
                                                ("Background Services", format!("{} total ({} running)", cache.services.len(), running_svcs)),
                                            ],
                                        );
                                        ui.add_space(SPACE_SM);
                                        egui::CollapsingHeader::new(format!("Startup Items ({})", cache.startup_items.len()))
                                            .default_open(true)
                                            .show(ui, |ui| {
                                                egui::Grid::new("sysinfo_startup_grid")
                                                    .num_columns(3)
                                                    .striped(true)
                                                    .spacing([14.0, 5.0])
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new("Name").strong());
                                                        ui.label(RichText::new("Scope").strong());
                                                        ui.label(RichText::new("Status").strong());
                                                        ui.end_row();
                                                        for item in cache.startup_items.iter().take(25) {
                                                            ui.label(item.name.as_str());
                                                            ui.label(startup_scope_label(item));
                                                            hig_status_pill(
                                                                ui,
                                                                if item.is_enabled { "Enabled" } else { "Disabled" },
                                                                if item.is_enabled { hig_green(ui) } else { hig_gray(ui) },
                                                            );
                                                            ui.end_row();
                                                        }
                                                    });
                                            });
                                        ui.add_space(SPACE_XS);
                                        egui::CollapsingHeader::new(format!("Background Services ({})", cache.services.len()))
                                            .default_open(false)
                                            .show(ui, |ui| {
                                                egui::Grid::new("sysinfo_services_grid")
                                                    .num_columns(3)
                                                    .striped(true)
                                                    .spacing([14.0, 5.0])
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new("Service").strong());
                                                        ui.label(RichText::new("State").strong());
                                                        ui.label(RichText::new("PID").strong());
                                                        ui.end_row();
                                                        for svc in cache.services.iter().take(30) {
                                                            ui.label(svc.name.as_str());
                                                            hig_status_pill(
                                                                ui,
                                                                svc.state.as_str(),
                                                                if svc.state == ServiceState::Running { hig_green(ui) } else { hig_gray(ui) },
                                                            );
                                                            ui.label(svc.pid.map_or_else(|| "—".into(), |p| p.to_string()));
                                                            ui.end_row();
                                                        }
                                                    });
                                            });
                                    });
                                }
                                SysInfoCategory::Applications => {
                                    if cache.installed_apps.is_empty() && !cache.apps_loading {
                                        cache.trigger_apps_refresh();
                                    }
                                    let combined_bytes: u64 = cache.installed_apps.iter().filter_map(|a| a.size_bytes).sum();
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Installed Applications",
                                            "Discovered desktop applications, bundle identifiers, versions, and disk footprints.",
                                            if plat.is_macos() { "/Applications" } else { "OS Inventory" },
                                            accent,
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_apps_summary",
                                            &[
                                                ("Installed Apps", cache.installed_apps.len().to_string()),
                                                ("Measured Footprint", format_bytes(combined_bytes)),
                                            ],
                                        );
                                        ui.add_space(SPACE_SM);
                                        if cache.installed_apps.is_empty() && cache.apps_loading {
                                            ui.label("Scanning installed applications...");
                                        } else {
                                            egui::Grid::new("sysinfo_apps_grid")
                                                .num_columns(4)
                                                .striped(true)
                                                .spacing([14.0, 5.0])
                                                .show(ui, |ui| {
                                                    ui.label(RichText::new("Application").strong());
                                                    ui.label(RichText::new("Version").strong());
                                                    ui.label(RichText::new("Size").strong());
                                                    ui.label(RichText::new("Identifier").strong());
                                                    ui.end_row();
                                                    for app in cache.installed_apps.iter().take(60) {
                                                        ui.label(app.name.as_str());
                                                        ui.label(app.version.as_str());
                                                        ui.label(app.size_bytes.map_or_else(|| "Measuring...".into(), format_bytes));
                                                        ui.label(RichText::new(app.bundle_id.as_str()).color(ui.visuals().weak_text_color()));
                                                        ui.end_row();
                                                    }
                                                });
                                        }
                                    });
                                }
                            }
                        });
                },
            );
        },
    );

    export_request
}

pub fn draw_users_view(ui: &mut egui::Ui, cache: &mut PlatformDataCache, accent: Color32) {
    if cache.users.is_empty() {
        cache.users = collect_users();
    }
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "User Sessions & Login Seats",
        match plat {
            HostPlatform::MacOs => {
                "Inspect active macOS console, graphical desktop, and terminal or SSH login sessions."
            }
            HostPlatform::Windows => {
                "Inspect active Windows desktop console and remote login sessions."
            }
            HostPlatform::Linux => {
                "Inspect active Linux console, graphical seat, and terminal or SSH login sessions."
            }
        },
        accent,
    );

    let total_sessions = cache.users.len();
    let console_count = cache.users.iter().filter(|u| u.tty == "console").count();
    let terminal_ssh_count = total_sessions.saturating_sub(console_count);
    let shown_count = cache
        .users
        .iter()
        .filter(|u| match cache.users_filter_mode {
            UsersFilterMode::All => true,
            UsersFilterMode::Console => u.tty == "console",
            UsersFilterMode::TerminalSsh => u.tty != "console",
        })
        .count();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (UsersFilterMode::All, format!("All ({total_sessions})")),
                (
                    UsersFilterMode::Console,
                    format!("Console ({console_count})"),
                ),
                (
                    UsersFilterMode::TerminalSsh,
                    format!("Terminal / SSH ({terminal_ssh_count})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.users_filter_mode == mode, label)
                    .clicked()
                {
                    cache.users_filter_mode = mode;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    cache.users = collect_users();
                }
                hig_status_pill(
                    ui,
                    &format!("{shown_count} shown"),
                    if shown_count == 0 {
                        hig_gray(ui)
                    } else {
                        accent
                    },
                );
            });
        });
        ui.add_space(SPACE_SM);
        let filtered_users: Vec<&UserSessionEntry> = cache
            .users
            .iter()
            .filter(|u| match cache.users_filter_mode {
                UsersFilterMode::All => true,
                UsersFilterMode::Console => u.tty == "console",
                UsersFilterMode::TerminalSsh => u.tty != "console",
            })
            .collect();
        if filtered_users.is_empty() {
            ui.label(
                RichText::new("No active login sessions match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("users_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_MD).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("users_grid")
                        .num_columns(5)
                        .striped(true)
                        .spacing([18.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("User").strong());
                            ui.label(RichText::new("TTY / Seat").strong());
                            ui.label(RichText::new("Host").strong());
                            ui.label(RichText::new("Login Time").strong());
                            ui.label(RichText::new("Status").strong());
                            ui.end_row();
                            for u in filtered_users {
                                ui.label(RichText::new(u.username.as_str()).strong());
                                ui.label(u.tty.as_str());
                                ui.label(if u.host.is_empty() {
                                    "local"
                                } else {
                                    u.host.as_str()
                                });
                                ui.label(u.login_time.as_str());
                                let (badge_txt, badge_col) = if u.tty == "console" {
                                    ("Console", hig_blue(ui))
                                } else if !u.host.is_empty() && u.host != "local" && u.host != "-" {
                                    ("Remote / SSH", hig_amber(ui))
                                } else {
                                    (u.state.as_str(), hig_green(ui))
                                };
                                hig_status_pill(ui, badge_txt, badge_col);
                                ui.end_row();
                            }
                        });
                });
        }
    });
}

pub fn draw_power_rail_row(
    ui: &mut egui::Ui,
    label: &str,
    metric: &Metric<f64>,
    scale_max_watts: f64,
    fill: Color32,
) {
    let val = measured_val_f64(metric);
    let frac = (val / scale_max_watts.max(1.0)).clamp(0.0, 1.0) as f32;
    ui.horizontal(|ui| {
        ui.add_sized(
            [125.0, 18.0],
            egui::Label::new(RichText::new(label).strong()),
        );
        draw_hig_progress_bar(ui, 120.0, 8.0, frac, fill);
        ui.label(metric.format_with_unit(2, "W"));
    });
}

pub fn draw_installed_apps_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    accent: Color32,
) -> bool {
    let mut cols_dirty = false;
    cache.poll_async_workers();
    if cache.installed_apps.is_empty() && !cache.apps_loading {
        cache.trigger_apps_refresh();
    }

    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "Installed Applications & Storage Footprint",
        match plat {
            HostPlatform::MacOs => {
                "Inspect application bundle sizes, live processor and memory usage, and associated Library support files."
            }
            HostPlatform::Windows => {
                "Inspect installed Windows applications, estimated package sizes, and live processor and memory usage."
            }
            HostPlatform::Linux => {
                "Inspect installed desktop applications, package sizes, and live processor and memory usage."
            }
        },
        accent,
    );

    let total_apps = cache.installed_apps.len();
    let running_apps = cache
        .installed_apps
        .iter()
        .filter(|app| {
            cache
                .app_live_usage
                .get(&app.path)
                .is_some_and(|u| u.cpu_percent > 0.0 || u.memory_bytes > 0)
        })
        .count();
    let measured_count = cache
        .installed_apps
        .iter()
        .filter(|a| a.size_bytes.is_some())
        .count();
    let combined_bytes: u64 = cache
        .installed_apps
        .iter()
        .filter_map(|a| a.size_bytes)
        .sum();
    let footprint_val = if measured_count == 0 && cache.apps_loading {
        "Measuring...".to_string()
    } else {
        format_bytes(combined_bytes)
    };

    let q = cache.apps_filter.trim().to_ascii_lowercase();
    let mut sorted_apps: Vec<usize> = cache
        .installed_apps
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            q.is_empty()
                || a.name.to_ascii_lowercase().contains(&q)
                || a.bundle_id.to_ascii_lowercase().contains(&q)
        })
        .map(|(idx, _)| idx)
        .collect();
    let sort_col = cache.apps_sort_column;
    let sort_desc = cache.apps_sort_descending;
    sorted_apps.sort_by(|&ia, &ib| {
        let a = &cache.installed_apps[ia];
        let b = &cache.installed_apps[ib];
        let ua = cache.app_live_usage.get(&a.path);
        let ub = cache.app_live_usage.get(&b.path);
        let ord = match sort_col {
            AppSortColumn::Name => a
                .name
                .as_str()
                .to_ascii_lowercase()
                .cmp(&b.name.as_str().to_ascii_lowercase()),
            AppSortColumn::Version => a
                .version
                .as_str()
                .to_ascii_lowercase()
                .cmp(&b.version.as_str().to_ascii_lowercase()),
            AppSortColumn::Size => a.size_bytes.unwrap_or(0).cmp(&b.size_bytes.unwrap_or(0)),
            AppSortColumn::Cpu => ua
                .map_or(0.0, |u| u.cpu_percent)
                .partial_cmp(&ub.map_or(0.0, |u| u.cpu_percent))
                .unwrap_or(std::cmp::Ordering::Equal),
            AppSortColumn::Memory => ua
                .map_or(0, |u| u.memory_bytes)
                .cmp(&ub.map_or(0, |u| u.memory_bytes)),
            AppSortColumn::BundleId => a
                .bundle_id
                .as_str()
                .to_ascii_lowercase()
                .cmp(&b.bundle_id.as_str().to_ascii_lowercase()),
        };
        let directed = if sort_desc { ord.reverse() } else { ord };
        directed.then_with(|| ia.cmp(&ib))
    });
    let filtered_count = sorted_apps.len();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.apps_filter)
                    .hint_text("App name or identifier...")
                    .desired_width(220.0),
            );
            if ui.button("Rescan").clicked() {
                cache.trigger_apps_refresh();
            }
            if ui
                .selectable_label(cache.app_columns_open, "Configure Columns...")
                .clicked()
            {
                cache.app_columns_open = !cache.app_columns_open;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if cache.apps_loading {
                    hig_status_pill(ui, "Scanning...", hig_blue(ui));
                } else {
                    hig_status_pill(
                        ui,
                        &format!("{filtered_count} of {total_apps} apps · {running_apps} running · {footprint_val}"),
                        if filtered_count == 0 {
                            hig_gray(ui)
                        } else {
                            accent
                        },
                    );
                }
            });
        });
        if cache.app_columns_open {
            ui.add_space(SPACE_XS);
            if draw_configure_columns_panel(
                ui,
                "apps_cols",
                &mut cache.app_columns,
                default_app_columns,
                accent,
            ) {
                cols_dirty = true;
            }
        }
    });
    if !cache.app_uninstall_status.is_empty() {
        ui.add_space(SPACE_XS);
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(&cache.app_uninstall_status).color(accent));
        });
    }
    ui.add_space(SPACE_SM);

    let mut inspect_idx: Option<usize> = None;
    let max_app_bytes = cache
        .installed_apps
        .iter()
        .filter_map(|a| a.size_bytes)
        .max()
        .unwrap_or(1)
        .max(1) as f64;
    let visible_cols: Vec<TableColumnConfig> = cache
        .app_columns
        .iter()
        .filter(|c| c.style != ColumnDisplayStyle::Hidden)
        .cloned()
        .collect();
    let table_h = (ui.available_height() - 96.0).clamp(240.0, 480.0);

    hig_columns_2_equal_idx(ui, "installed_apps_split", |col_ui, col_idx| {
        if col_idx == 0 {
            hig_card(col_ui, |ui| {
                ui.set_min_width(ui.available_width());
                let apps_card_sub = match plat {
                    HostPlatform::MacOs => {
                        "Click any app to inspect its bundle footprint and ~/Library support files."
                    }
                    HostPlatform::Windows => {
                        "Click any application to inspect its installation path, registry size, and AppData support files."
                    }
                    HostPlatform::Linux => {
                        "Click any application to inspect its package path, footprint, and XDG config/cache files."
                    }
                };
                hig_card_header(ui, "Applications", apps_card_sub, accent);
                if cache.installed_apps.is_empty() && cache.apps_loading {
                    ui.label(
                        RichText::new("Scanning installed applications...")
                            .color(ui.visuals().weak_text_color()),
                    );
                } else if sorted_apps.is_empty() {
                    ui.label(
                        RichText::new("No applications match the current filter.")
                            .color(ui.visuals().weak_text_color()),
                    );
                } else {
                    let slim_app_list = visible_cols.len() <= 2;
                    let name_col_w = if slim_app_list {
                        (ui.available_width() - 160.0).clamp(180.0, 320.0)
                    } else {
                        166.0
                    };
                    let size_bar_w = if slim_app_list { 64.0 } else { 32.0 };
                    egui::ScrollArea::both()
                        .id_salt("apps_list_scroll")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .max_height(table_h)
                        .show(ui, |ui| {
                            egui::Grid::new("apps_grid")
                                .num_columns(visible_cols.len().max(1))
                                .striped(true)
                                .spacing([7.0, 5.0])
                                .show(ui, |ui| {
                                    let cur_sort_col = cache.apps_sort_column;
                                    let cur_sort_desc = cache.apps_sort_descending;
                                    for c in &visible_cols {
                                        if let Some(sc) = AppSortColumn::from_column_id(c.id.as_str())
                                        {
                                            let is_active = cur_sort_col == sc;
                                            let hdr_color = if is_active {
                                                accent
                                            } else {
                                                ui.visuals().strong_text_color()
                                            };
                                            let inner = ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = SPACE_XS;
                                                if is_active {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        Vec2::new(SPACE_SM, SPACE_XS + 2.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    let pts = if cur_sort_desc {
                                                        vec![
                                                            r.left_top(),
                                                            r.right_top(),
                                                            r.center_bottom(),
                                                        ]
                                                    } else {
                                                        vec![
                                                            r.left_bottom(),
                                                            r.right_bottom(),
                                                            r.center_top(),
                                                        ]
                                                    };
                                                    ui.painter().add(egui::Shape::convex_polygon(
                                                        pts,
                                                        hdr_color,
                                                        Stroke::NONE,
                                                    ));
                                                }
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(c.label.as_str())
                                                            .strong()
                                                            .color(hdr_color),
                                                    )
                                                    .selectable(false),
                                                );
                                            });
                                            let resp = ui
                                                .interact(
                                                    inner.response.rect,
                                                    ui.scope_id().with(("app_hdr", c.id.as_str())),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(
                                                    "Click to sort column (toggles high-to-low / low-to-high)",
                                                );
                                            if resp.clicked() {
                                                if cache.apps_sort_column == sc {
                                                    cache.apps_sort_descending =
                                                        !cache.apps_sort_descending;
                                                } else {
                                                    cache.apps_sort_column = sc;
                                                    cache.apps_sort_descending =
                                                        sc.default_descending();
                                                }
                                            }
                                        } else {
                                            ui.label(RichText::new(c.label.as_str()).strong());
                                        }
                                    }
                                    ui.end_row();
                                    for idx in sorted_apps.iter().copied().take(180) {
                                        let app = &cache.installed_apps[idx];
                                        let selected = cache.selected_app_idx == Some(idx);
                                        let usage = cache.app_live_usage.get(&app.path);
                                        let is_running = usage
                                            .is_some_and(|u| u.cpu_percent > 0.0 || u.memory_bytes > 0);
                                        for c in &visible_cols {
                                            match c.id.as_str() {
                                                "name" => {
                                                    ui.allocate_ui(
                                                        Vec2::new(name_col_w, 20.0),
                                                        |ui| {
                                                            ui.horizontal(|ui| {
                                                                let name_max_w = if is_running {
                                                                    (name_col_w - 64.0).max(102.0)
                                                                } else {
                                                                    (name_col_w - 4.0).max(162.0)
                                                                };
                                                                ui.allocate_ui(
                                                                    Vec2::new(name_max_w, 20.0),
                                                                    |ui| {
                                                                        let mut lbl = egui::Label::new(
                                                                            RichText::new(
                                                                                app.name.as_str(),
                                                                            )
                                                                            .color(if selected {
                                                                                accent
                                                                            } else {
                                                                                ui.visuals()
                                                                                    .text_color()
                                                                            }),
                                                                        )
                                                                        .truncate()
                                                                        .sense(egui::Sense::click());
                                                                        if selected {
                                                                            lbl = lbl.selectable(false);
                                                                        }
                                                                        let resp = ui
                                                                            .add(lbl)
                                                                            .on_hover_text(
                                                                                app.name.as_str(),
                                                                            );
                                                                        if resp.clicked() {
                                                                            inspect_idx = Some(idx);
                                                                        }
                                                                    },
                                                                );
                                                                if is_running {
                                                                    hig_status_pill(
                                                                        ui,
                                                                        "Running",
                                                                        hig_green(ui),
                                                                    );
                                                                }
                                                            });
                                                        },
                                                    );
                                                }
                                                "version" => {
                                                    ui.allocate_ui(
                                                        Vec2::new(50.0, 20.0),
                                                        |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    app.version.as_str(),
                                                                )
                                                                .truncate(),
                                                            )
                                                            .on_hover_text(app.version.as_str());
                                                        },
                                                    );
                                                }
                                                "size" => {
                                                    let sz_str = app
                                                        .size_bytes
                                                        .map(format_bytes)
                                                        .unwrap_or_else(|| {
                                                            if plat.is_macos() {
                                                                "Measuring...".to_string()
                                                            } else {
                                                                "Unknown".to_string()
                                                            }
                                                        });
                                                    if c.style == ColumnDisplayStyle::HorizontalBar {
                                                        let frac = (app.size_bytes.unwrap_or(0)
                                                            as f64
                                                            / max_app_bytes)
                                                            as f32;
                                                        draw_inline_hbar_w(
                                                            ui, size_bar_w, frac, &sz_str, accent,
                                                        );
                                                    } else {
                                                        ui.label(sz_str);
                                                    }
                                                }
                                                "cpu" => {
                                                    let cpu_pct =
                                                        usage.map_or(0.0, |u| u.cpu_percent);
                                                    let lbl = format!("{cpu_pct:.1}%");
                                                    match c.style {
                                                        ColumnDisplayStyle::LineChart => {
                                                            if let Some(u) = usage {
                                                                draw_inline_sparkline_w(
                                                                    ui,
                                                                    36.0,
                                                                    &u.cpu_history,
                                                                    false,
                                                                    &lbl,
                                                                    accent,
                                                                );
                                                            } else {
                                                                ui.label(lbl);
                                                            }
                                                        }
                                                        ColumnDisplayStyle::LineChartScaled100 => {
                                                            if let Some(u) = usage {
                                                                draw_inline_sparkline_w(
                                                                    ui,
                                                                    36.0,
                                                                    &u.cpu_history,
                                                                    true,
                                                                    &lbl,
                                                                    accent,
                                                                );
                                                            } else {
                                                                ui.label(lbl);
                                                            }
                                                        }
                                                        ColumnDisplayStyle::HorizontalBar => {
                                                            draw_inline_hbar_w(
                                                                ui,
                                                                32.0,
                                                                (cpu_pct / 100.0) as f32,
                                                                &lbl,
                                                                accent,
                                                            );
                                                        }
                                                        _ => {
                                                            ui.label(lbl);
                                                        }
                                                    }
                                                }
                                                "mem" => {
                                                    let mem_b =
                                                        usage.map_or(0, |u| u.memory_bytes);
                                                    let total_ram = cache.hardware.as_deref().map_or(
                                                        16_u64 * 1024 * 1024 * 1024,
                                                        |h| h.total_ram_bytes.max(1),
                                                    );
                                                    let lbl = format_bytes(mem_b);
                                                    if c.style == ColumnDisplayStyle::HorizontalBar {
                                                        let frac = (mem_b as f64
                                                            / total_ram as f64)
                                                            as f32;
                                                        draw_inline_hbar_w(
                                                            ui, 30.0, frac, &lbl, accent,
                                                        );
                                                    } else {
                                                        ui.label(lbl);
                                                    }
                                                }
                                                "bundle_id" => {
                                                    ui.allocate_ui(
                                                        Vec2::new(150.0, 20.0),
                                                        |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(
                                                                        app.bundle_id.as_str(),
                                                                    )
                                                                    .color(
                                                                        ui.visuals()
                                                                            .weak_text_color(),
                                                                    ),
                                                                )
                                                                .truncate(),
                                                            )
                                                            .on_hover_text(app.bundle_id.as_str());
                                                        },
                                                    );
                                                }
                                                "inspect" => {
                                                    if ui.small_button("Inspect").clicked() {
                                                        inspect_idx = Some(idx);
                                                    }
                                                }
                                                _ => {
                                                    ui.label("-");
                                                }
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        } else {
            hig_card(col_ui, |ui| {
                ui.set_min_width(ui.available_width());
                let (uninst_title, uninst_sub) = match plat {
                    HostPlatform::MacOs => (
                        "App Footprint & Safe Trash Uninstaller",
                        "Compare the .app bundle size against ~/Library caches and containers before moving items to Trash.",
                    ),
                    HostPlatform::Windows => (
                        "App Footprint & Uninstaller",
                        "Inspect the application install footprint and AppData support files before moving items to Recycle Bin.",
                    ),
                    HostPlatform::Linux => (
                        "App Footprint & Uninstaller",
                        "Inspect the application footprint and XDG config/cache files before moving items to Trash.",
                    ),
                };
                hig_card_header(ui, uninst_title, uninst_sub, accent);
                if let Some(idx) = cache.selected_app_idx
                    && let Some(app) = cache.installed_apps.get(idx).cloned()
                {
                    let bundle_bytes = app.size_bytes.unwrap_or(0);
                    let selected_related_bytes: u64 = cache
                        .selected_app_related
                        .iter()
                        .filter(|(_, checked)| *checked)
                        .map(|(r, _)| r.size_bytes)
                        .sum();
                    let total_footprint = bundle_bytes.saturating_add(selected_related_bytes);

                    ui.label(
                        RichText::new(format!("{} (v{})", app.name, app.version))
                            .font(FontId::proportional(14.0))
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!("{} · {}", app.bundle_id, app.path))
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(SPACE_XS);

                    // Visual stacked App vs Support bar
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(120.0), 14.0),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter_at(bar_rect);
                    let track = if ui.visuals().dark_mode {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                    } else {
                        Color32::from_rgba_unmultiplied(15, 23, 42, 18)
                    };
                    painter.rect_filled(bar_rect, CornerRadius::same(4), track);
                    let denom = (total_footprint.max(1)) as f64;
                    let bundle_w = ((bundle_bytes as f64 / denom) as f32) * bar_rect.width();
                    let lib_w = ((selected_related_bytes as f64 / denom) as f32) * bar_rect.width();
                    let bundle_col = hig_blue(ui);
                    let lib_col = hig_amber(ui);
                    if bundle_w > 0.5 {
                        painter.rect_filled(
                            Rect::from_min_size(
                                bar_rect.min,
                                Vec2::new(bundle_w, bar_rect.height()),
                            ),
                            CornerRadius::same(3),
                            bundle_col,
                        );
                    }
                    if lib_w > 0.5 {
                        painter.rect_filled(
                            Rect::from_min_size(
                                Pos2::new(bar_rect.min.x + bundle_w, bar_rect.min.y),
                                Vec2::new(lib_w, bar_rect.height()),
                            ),
                            CornerRadius::same(3),
                            lib_col,
                        );
                    }
                    ui.add_space(SPACE_XS);
                    let (bundle_lbl, support_lbl) = match plat {
                        HostPlatform::MacOs => ("* .app Bundle", "* ~/Library Support"),
                        HostPlatform::Windows => ("* Application Size", "* AppData Support"),
                        HostPlatform::Linux => ("* Package Size", "* XDG Config/Cache"),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            bundle_col,
                            format!("{bundle_lbl}: {}", format_bytes(bundle_bytes)),
                        );
                        ui.colored_label(
                            lib_col,
                            format!("{support_lbl}: {}", format_bytes(selected_related_bytes)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Total Reclaimable: {}",
                                format_bytes(total_footprint)
                            ))
                            .strong(),
                        );
                    });
                    ui.separator();

                    egui::ScrollArea::vertical()
                        .id_salt("app_related_scroll")
                        .auto_shrink([false, true])
                        .max_height((table_h - 170.0).clamp(120.0, 260.0))
                        .show(ui, |ui| {
                            if cache.selected_app_related.is_empty() {
                                if plat.is_macos() {
                                    ui.label("No matching ~/Library support, cache, or container items found.");
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("Sandboxed container sizes require Full Disk Access:")
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                        if ui.small_button("Open Full Disk Access").clicked() {
                                            open_macos_privacy_pane(
                                                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                                            );
                                        }
                                    });
                                } else {
                                    ui.label("No matching user support or cache directories found.");
                                }
                            }
                            for (rel, checked) in &mut cache.selected_app_related {
                                ui.checkbox(
                                    checked,
                                    format!(
                                        "[{}] {} ({})",
                                        rel.category,
                                        rel.path,
                                        format_bytes(rel.size_bytes)
                                    ),
                                );
                            }
                        });
                    ui.separator();
                    let move_btn_label = format!(
                        "Move App + {} Selected Related to {}",
                        cache
                            .selected_app_related
                            .iter()
                            .filter(|(_, c)| *c)
                            .count(),
                        plat.trash_noun()
                    );
                    let move_btn_tip = match plat {
                        HostPlatform::MacOs => {
                            "Moves the .app bundle and checked ~/Library support items to ~/.Trash (recoverable via Finder)."
                        }
                        HostPlatform::Windows => {
                            "Moves the selected application files to the Recycle Bin (recoverable via File Explorer)."
                        }
                        HostPlatform::Linux => {
                            "Moves the selected application files to the user Trash folder."
                        }
                    };
                    if ui
                        .button(move_btn_label)
                        .on_hover_text(move_btn_tip)
                        .clicked()
                    {
                        let paths: Vec<PathBuf> = cache
                            .selected_app_related
                            .iter()
                            .filter(|(_, c)| *c)
                            .map(|(r, _)| PathBuf::from(r.path.as_str()))
                            .collect();
                        match uninstall_app_to_trash(&app, &paths) {
                            Ok(receipt) => {
                                cache.app_uninstall_status = format!(
                                    "Moved {} item(s) for '{}' to {} ({} failed)",
                                    receipt.trashed_paths.len(),
                                    receipt.app_name,
                                    plat.trash_noun(),
                                    receipt.failed_paths.len()
                                );
                                cache.selected_app_idx = None;
                                cache.selected_app_related.clear();
                                cache.trigger_apps_refresh();
                            }
                            Err(err) => {
                                cache.app_uninstall_status = err;
                            }
                        }
                    }
                    if plat.is_macos()
                        && (cache
                            .app_uninstall_status
                            .contains("Operation not permitted")
                            || cache.app_uninstall_status.contains("permission")
                            || cache.app_uninstall_status.contains("failed"))
                    {
                        ui.add_space(SPACE_XS);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("macOS blocked moving this app:")
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(hig_amber(ui)),
                            );
                            if ui.small_button("Open App Management").clicked() {
                                open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles",
                                );
                            }
                        });
                    }
                } else {
                    hig_status_pill(ui, "No App Selected", hig_gray(ui));
                    ui.add_space(SPACE_XS);
                    let empty_hint = match plat {
                        HostPlatform::MacOs => {
                            "Select an application from the list on the left to inspect its bundle size, ~/Library footprint, and Trash uninstall options."
                        }
                        HostPlatform::Windows => {
                            "Select an application from the list on the left to inspect its installation size, AppData footprint, and Recycle Bin options."
                        }
                        HostPlatform::Linux => {
                            "Select an application from the list on the left to inspect its package footprint and Trash options."
                        }
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(empty_hint).color(ui.visuals().weak_text_color()),
                        )
                        .wrap(),
                    );
                }
                if plat.is_macos() {
                    ui.add_space(SPACE_SM);
                    egui::CollapsingHeader::new(
                        RichText::new("macOS Privacy Permissions")
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(ui.visuals().weak_text_color()),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("Full Disk Access")
                                .on_hover_text(
                                    "Grant Full Disk Access so Nexus can inspect ~/Library/Containers sizes",
                                )
                                .clicked()
                            {
                                open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                                );
                            }
                            if ui
                                .small_button("App Management")
                                .on_hover_text(
                                    "Grant App Management so Nexus can move protected app bundles to Trash",
                                )
                                .clicked()
                            {
                                open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles",
                                );
                            }
                        });
                    });
                }
            });
        }
    });

    if let Some(idx) = inspect_idx
        && let Some(app) = cache.installed_apps.get(idx)
    {
        cache.selected_app_idx = Some(idx);
        let rel = resolve_related_files(app);
        cache.selected_app_related = rel.into_iter().map(|r| (r, true)).collect();
    }
    cols_dirty
}

pub fn draw_drivers_view(ui: &mut egui::Ui, cache: &mut PlatformDataCache, accent: Color32) {
    cache.poll_async_workers();
    if cache.drivers.is_empty() && !cache.drivers_loading {
        cache.trigger_drivers_refresh();
    }
    let plat = HostPlatform::current();

    hig_view_header(
        ui,
        match plat {
            HostPlatform::MacOs => "Kernel & DriverKit Extensions",
            HostPlatform::Windows => "Kernel Drivers & System Modules",
            HostPlatform::Linux => "Loaded Kernel Modules",
        },
        match plat {
            HostPlatform::MacOs => {
                "Inspect loaded macOS kernel extensions (.kext) and user-space DriverKit system extensions (.dext)."
            }
            HostPlatform::Windows => {
                "Inspect installed Windows kernel drivers (.sys) and system driver packages."
            }
            HostPlatform::Linux => {
                "Inspect loaded Linux kernel modules (/proc/modules and /sys/module)."
            }
        },
        accent,
    );

    let total_ext = cache.drivers.len();
    let system_count = cache
        .drivers
        .iter()
        .filter(|d| d.scope == DriverScope::AppleSystem)
        .count();
    let third_party_or_dext = cache
        .drivers
        .iter()
        .filter(|d| d.scope == DriverScope::ThirdParty || d.kind == DriverKind::SystemExtension)
        .count();

    if !cache.driver_refusal_status.is_empty() {
        if draw_slim_permission_banner(
            ui,
            SlimBannerSpec {
                id_salt: "drivers_refusal",
                badge: if plat.is_macos() {
                    "SIP / DriverKit"
                } else {
                    "Driver Policy"
                },
                badge_color: hig_amber(ui),
                message: &cache.driver_refusal_status,
                action_label: if plat.is_macos() {
                    Some("Open Login Items")
                } else {
                    None
                },
                copy_cmd: None,
                accent,
            },
            &mut cache.banner_dismissed_drivers,
        ) {
            open_macos_privacy_pane(
                "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
            );
        }
        if !cache.banner_dismissed_drivers {
            ui.add_space(SPACE_XS);
        }
    }

    let q = cache.drivers_filter.trim().to_ascii_lowercase();
    let mut check_refusal_idx: Option<usize> = None;
    let filtered_indices: Vec<usize> = cache
        .drivers
        .iter()
        .enumerate()
        .filter(|(_, d)| {
            let matches_q = q.is_empty()
                || d.name.to_ascii_lowercase().contains(&q)
                || d.state.as_str().to_ascii_lowercase().contains(&q);
            let matches_mode = match cache.drivers_filter_mode {
                DriversFilterMode::All => true,
                DriversFilterMode::System => d.scope == DriverScope::AppleSystem,
                DriversFilterMode::ThirdParty => {
                    d.scope == DriverScope::ThirdParty || d.kind == DriverKind::SystemExtension
                }
            };
            matches_q && matches_mode
        })
        .map(|(idx, _)| idx)
        .take(200)
        .collect();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.drivers_filter)
                    .hint_text("Bundle ID or driver state...")
                    .desired_width(210.0),
            );
            ui.separator();
            for (mode, label) in [
                (DriversFilterMode::All, format!("All ({total_ext})")),
                (
                    DriversFilterMode::System,
                    if plat.is_macos() {
                        format!("SIP / Apple ({system_count})")
                    } else {
                        format!("System ({system_count})")
                    },
                ),
                (
                    DriversFilterMode::ThirdParty,
                    if plat.is_macos() {
                        format!("Third-Party / DriverKit ({third_party_or_dext})")
                    } else {
                        format!("Third-Party ({third_party_or_dext})")
                    },
                ),
            ] {
                if ui
                    .selectable_label(cache.drivers_filter_mode == mode, label)
                    .clicked()
                {
                    cache.drivers_filter_mode = mode;
                }
            }
            ui.separator();
            if ui.button("Refresh").clicked() {
                cache.trigger_drivers_refresh();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if cache.drivers_loading {
                    hig_status_pill(ui, "Scanning...", hig_blue(ui));
                } else {
                    hig_status_pill(
                        ui,
                        &format!("{} of {} drivers", filtered_indices.len(), total_ext),
                        if filtered_indices.is_empty() {
                            hig_gray(ui)
                        } else {
                            accent
                        },
                    );
                }
            });
        });
        ui.add_space(SPACE_SM);

        if cache.drivers.is_empty() && cache.drivers_loading {
            ui.label(
                RichText::new("Scanning loaded kernel extensions and drivers...")
                    .color(ui.visuals().weak_text_color()),
            );
        } else if filtered_indices.is_empty() {
            ui.label(
                RichText::new("No drivers match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("drivers_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_MD).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("drivers_grid")
                        .num_columns(7)
                        .striped(true)
                        .spacing([12.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Classification").strong());
                            ui.label(RichText::new("Protection / State").strong());
                            ui.label(RichText::new("Bundle / Driver ID").strong());
                            ui.label(RichText::new("Version").strong());
                            ui.label(RichText::new("Deps").strong());
                            ui.label(RichText::new("Size / Location").strong());
                            ui.label(RichText::new("Unload Check").strong());
                            ui.end_row();
                            for idx in filtered_indices {
                                let d = &cache.drivers[idx];
                                let (origin_label, origin_col) = match (d.scope, d.kind, plat) {
                                    (
                                        DriverScope::AppleSystem,
                                        DriverKind::KernelExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Apple System Kext", hig_blue(ui)),
                                    (
                                        DriverScope::AppleSystem,
                                        DriverKind::SystemExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Apple DriverKit", hig_blue(ui)),
                                    (
                                        DriverScope::ThirdParty,
                                        DriverKind::SystemExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Third-Party DriverKit", hig_amber(ui)),
                                    (
                                        DriverScope::ThirdParty,
                                        DriverKind::KernelExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Third-Party Kext", hig_amber(ui)),
                                    (_, _, HostPlatform::Windows) => {
                                        ("Windows Kernel Driver (.sys)", hig_blue(ui))
                                    }
                                    (_, _, HostPlatform::Linux) => {
                                        ("Linux Kernel Module", hig_blue(ui))
                                    }
                                };
                                hig_status_pill(ui, origin_label, origin_col);

                                let (state_label, state_col) = if d.scope == DriverScope::AppleSystem
                                {
                                    (
                                        if plat.is_macos() {
                                            "SIP Protected"
                                        } else {
                                            "OS Protected"
                                        },
                                        hig_blue(ui),
                                    )
                                } else if d.state == DriverState::Loaded
                                    || d.state == DriverState::ActivatedEnabled
                                {
                                    (d.state.as_str(), hig_green(ui))
                                } else {
                                    (d.state.as_str(), hig_gray(ui))
                                };
                                hig_status_pill(ui, state_label, state_col);

                                ui.add_sized(
                                    [220.0, 20.0],
                                    egui::Label::new(d.name.as_str()).truncate(),
                                )
                                .on_hover_text(d.name.as_str());
                                ui.label(d.version.as_str());
                                ui.label(if d.dependencies.is_empty() {
                                    "-".to_string()
                                } else {
                                    format!("{}", d.dependencies.len())
                                });
                                let loc_str = if d.kind == DriverKind::KernelExtension && d.loaded {
                                    format!("{} ({})", format_bytes(d.size_bytes), d.address)
                                } else {
                                    d.bundle_path
                                        .as_deref()
                                        .unwrap_or(d.address.as_str())
                                        .to_string()
                                };
                                ui.add_sized([180.0, 20.0], egui::Label::new(&loc_str).truncate())
                                    .on_hover_text(loc_str);
                                if ui
                                    .small_button("Inspect Unload")
                                    .on_hover_text("Explain whether SIP, DriverKit ownership, or dependency links block unloading.")
                                    .clicked()
                                {
                                    check_refusal_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    });

    if let Some(idx) = check_refusal_idx
        && let Some(d) = cache.drivers.get(idx)
    {
        cache.banner_dismissed_drivers = false;
        cache.driver_refusal_status = driver_unload_refusal(d).unwrap_or_else(|| {
            format!(
                "Eligible for privileged kextunload -b {} (third-party loaded kext with 0 dependencies).",
                d.name
            )
        });
    }
}

fn is_raw_dvfs_channel(name: &str) -> bool {
    let up = name.trim().to_ascii_uppercase();
    up.ends_with("_TRIG") || up.ends_with("_SRAM") || up.contains("DTL") || up.ends_with("CPM")
}

pub fn draw_power_and_freq_view(
    ui: &mut egui::Ui,
    snap: &SystemSnapshot,
    sleep_preventing: &mut bool,
    perf_profiles: &mut PerformanceProfileService,
    status_out: &mut String,
    accent: Color32,
) {
    let sp = &snap.hardware_telemetry.soc_power;
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "Power Rails, Clocks & Energy Profiles",
        match plat {
            HostPlatform::MacOs => {
                "Real-time Apple Silicon power draw across CPU, GPU, Neural Engine, and DRAM rails, plus sleep prevention and performance profiles."
            }
            HostPlatform::Windows => {
                "Real-time GPU board power, processor and graphics clock frequencies, sleep prevention, and guided performance profiles."
            }
            HostPlatform::Linux => {
                "Real-time processor and GPU power rails, sysfs cpufreq clock frequencies, sleep prevention, and guided performance profiles."
            }
        },
        accent,
    );

    let max_rail_w = measured_val_f64(&sp.package_watts)
        .max(
            measured_val_f64(&sp.cpu_watts)
                + measured_val_f64(&sp.gpu_watts)
                + measured_val_f64(&sp.ane_watts)
                + measured_val_f64(&sp.dram_watts),
        )
        .max(measured_val_f64(&sp.system_power_in_watts))
        .max(20.0);

    egui::ScrollArea::vertical()
        .id_salt("power_freq_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            hig_columns_2_equal(
                ui,
                "power_freq_split",
                |left_ui| {
                    hig_card(left_ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(
                            ui,
                            match plat {
                                HostPlatform::MacOs => "Apple Silicon Power Rails & Clocks",
                                HostPlatform::Windows => "Processor & GPU Power Rails & Clocks",
                                HostPlatform::Linux => "System Power Rails & Clocks",
                            },
                            match plat {
                                HostPlatform::MacOs => {
                                    "Live IOReport rail telemetry scaled against total package power draw."
                                }
                                HostPlatform::Windows => {
                                    "Live NVML / Win32 power and clock telemetry scaled against active board power draw."
                                }
                                HostPlatform::Linux => {
                                    "Live Linux hwmon and sysfs cpufreq telemetry scaled against system power draw."
                                }
                            },
                            accent,
                        );
                        draw_power_rail_row(ui, "CPU Rail", &sp.cpu_watts, max_rail_w, hig_blue(ui));
                        draw_power_rail_row(
                            ui,
                            "GPU Rail",
                            &sp.gpu_watts,
                            max_rail_w,
                            hig_green(ui),
                        );
                        if plat.is_macos() {
                            draw_power_rail_row(
                                ui,
                                "Neural Engine (ANE)",
                                &sp.ane_watts,
                                max_rail_w,
                                hig_amber(ui),
                            );
                        }
                        draw_power_rail_row(ui, "DRAM Rail", &sp.dram_watts, max_rail_w, accent);
                        if plat.is_macos() {
                            draw_power_rail_row(
                                ui,
                                "PMP / SoC Aux",
                                &sp.pmp_power_watts,
                                max_rail_w,
                                hig_gray(ui),
                            );
                        }
                        draw_power_rail_row(
                            ui,
                            "Package / Board Total",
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

                        ui.add_space(SPACE_SM);
                        ui.label(
                            RichText::new(if plat.is_macos() {
                                "DVFS Clocks & SoC Residency"
                            } else {
                                "Clock Frequencies & Active Provenance"
                            })
                            .strong(),
                        );
                        ui.add_space(SPACE_XS);
                        ui.horizontal_wrapped(|ui| {
                            if plat.is_macos() {
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "E-Cluster Clock: {} (Active Residency {})",
                                        sp.e_cluster_mhz.format_with_unit(0, "MHz"),
                                        sp.e_cluster_active_residency_percent
                                            .format_with_unit(1, "%")
                                    ),
                                    hig_green(ui),
                                );
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "P-Cluster Clock: {} (Active Residency {})",
                                        sp.p_cluster_mhz.format_with_unit(0, "MHz"),
                                        sp.p_cluster_active_residency_percent
                                            .format_with_unit(1, "%")
                                    ),
                                    hig_blue(ui),
                                );
                            } else {
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "CPU Clock: {}",
                                        sp.p_cluster_mhz.format_with_unit(0, "MHz")
                                    ),
                                    hig_blue(ui),
                                );
                            }
                            hig_status_pill(
                                ui,
                                &format!(
                                    "GPU Clock: {}",
                                    sp.gpu_clock_mhz.format_with_unit(0, "MHz")
                                ),
                                accent,
                            );
                            if plat.is_macos() {
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "SoC Floor: {}",
                                        sp.soc_floor_residency_percent.format_with_unit(1, "%")
                                    ),
                                    hig_amber(ui),
                                );
                            } else {
                                hig_status_pill(ui, plat.power_telemetry_badge(), hig_amber(ui));
                            }
                        });
                        if !sp.cluster_clocks.is_empty() {
                            let mut seen_names: Vec<&str> = Vec::new();
                            let mut clean_clusters = Vec::new();
                            let mut raw_clusters = Vec::new();
                            for cluster in &sp.cluster_clocks {
                                let name = cluster.cluster_name.as_str();
                                let is_measured = matches!(
                                    cluster.effective_mhz.reading,
                                    MetricReading::Measured { .. }
                                );
                                let is_dup = seen_names.contains(&name);
                                if !is_dup {
                                    seen_names.push(name);
                                }
                                if !is_dup && is_measured && !is_raw_dvfs_channel(name) {
                                    clean_clusters.push(cluster);
                                } else {
                                    raw_clusters.push(cluster);
                                }
                            }
                            if !clean_clusters.is_empty() {
                                ui.add_space(SPACE_SM);
                                for cluster in clean_clusters {
                                    ui.label(format!(
                                        "• {}: {} · {} active residency",
                                        cluster.cluster_name,
                                        cluster.effective_mhz.format_with_unit(0, "MHz"),
                                        cluster.active_residency_percent.format_with_unit(1, "%"),
                                    ));
                                }
                            }
                            if !raw_clusters.is_empty() {
                                ui.add_space(SPACE_XS);
                                egui::CollapsingHeader::new("Raw DVFS Channels")
                                    .default_open(false)
                                    .show(ui, |ui| {
                                        for cluster in raw_clusters {
                                            ui.label(
                                                RichText::new(format!(
                                                    "• {}: {} · {} active residency",
                                                    cluster.cluster_name,
                                                    cluster.effective_mhz.format_with_unit(0, "MHz"),
                                                    cluster
                                                        .active_residency_percent
                                                        .format_with_unit(1, "%"),
                                                ))
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                            );
                                        }
                                    });
                            }
                        }
                    });
                },
                |right_ui| {
                    hig_card(right_ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(
                            ui,
                            "Guided Performance Profiles",
                            "Apply reversible process scheduling presets or restore prior nice priorities.",
                            accent,
                        );
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Active Profile:").strong());
                            if let Some(name) = perf_profiles.active_profile_name() {
                                hig_status_pill(ui, name, hig_green(ui));
                            } else {
                                hig_status_pill(ui, "None", hig_gray(ui));
                            }
                            ui.label(
                                RichText::new(format!(
                                    "Pending Restores: {}",
                                    perf_profiles.pending_restores.len()
                                ))
                                .color(ui.visuals().weak_text_color()),
                            );
                        });
                        ui.add_space(SPACE_SM);

                        for idx in 0..perf_profiles.profiles.len() {
                            let p_id = perf_profiles.profiles[idx].id.clone();
                            let p_name = perf_profiles.profiles[idx].name.clone();
                            let p_desc = perf_profiles.profiles[idx].description.clone();
                            let is_active = perf_profiles
                                .active_profile_id
                                .as_ref()
                                .is_some_and(|cur| cur.as_str() == p_id.as_str());

                            egui::Frame::new()
                                .fill(ui.visuals().faint_bg_color)
                                .stroke(Stroke::new(
                                    1.0,
                                    if is_active {
                                        accent
                                    } else {
                                        ui.visuals().widgets.noninteractive.bg_stroke.color
                                    },
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(SPACE_MD as i8))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(p_name.as_str()).strong());
                                        if is_active {
                                            hig_status_pill(ui, "Active", hig_green(ui));
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if is_active {
                                                    if ui.button("Deactivate & Restore").clicked() {
                                                        let res = perf_profiles.deactivate(snap);
                                                        *status_out = format!(
                                                            "Deactivated profile '{}': restored {} receipts",
                                                            p_name,
                                                            res.len()
                                                        );
                                                    }
                                                } else if ui.button("Activate").clicked() {
                                                    match perf_profiles.activate(
                                                        p_id.as_str(),
                                                        snap,
                                                        1_700_000_000_000,
                                                    ) {
                                                        Ok(evs) => {
                                                            *status_out = format!(
                                                                "Activated profile '{}': {} process overrides queued",
                                                                p_name,
                                                                evs.len()
                                                            );
                                                        }
                                                        Err(e) => {
                                                            *status_out = format!(
                                                                "Profile activation refused: {e}"
                                                            );
                                                        }
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(p_desc.as_str())
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                });
                            ui.add_space(SPACE_SM);
                        }
                    });
                },
            );
            ui.add_space(SPACE_MD);
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let (sleep_lbl, sleep_col) = if *sleep_preventing {
                    ("Awake Locked", hig_green(ui))
                } else {
                    ("Normal Sleep", hig_gray(ui))
                };
                hig_card_header_with_pill(
                    ui,
                    if plat.is_macos() {
                        "Sleep Prevention (caffeinate -di)"
                    } else {
                        "System Sleep & Idle Prevention"
                    },
                    "Prevents your display and system from sleeping during long builds or recordings.",
                    sleep_lbl,
                    sleep_col,
                );
                ui.checkbox(
                    sleep_preventing,
                    match plat {
                        HostPlatform::MacOs => "Keep Mac Awake (caffeinate -di)",
                        HostPlatform::Windows => {
                            "Keep Windows PC Awake (SetThreadExecutionState)"
                        }
                        HostPlatform::Linux => "Keep Linux Host Awake (Inhibit Idle Sleep)",
                    },
                );
            });
            ui.add_space(12.0);
        });
}

/// Applies a curated [`CrystalGlassPreset`] to `theme`, clears any custom preset override,
/// and syncs `color_wheel` to the preset's accent metadata.
pub fn apply_curated_theme_preset(
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
    preset: CrystalGlassPreset,
) {
    let meta = preset.metadata();
    theme.glass_preset = preset;
    theme.custom_preset = None;
    color_wheel.sync_from_meta(&meta);
}

/// Renders the scrollable curated theme preset list with accent color swatches.
/// Returns `true` if the user selected a preset.
pub fn draw_curated_theme_presets_list(
    ui: &mut egui::Ui,
    id_salt: &str,
    max_height: f32,
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
) -> bool {
    let mut changed = false;
    egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .max_height(max_height)
        .show(ui, |ui| {
            for p in CrystalGlassPreset::ALL {
                let meta = p.metadata();
                let sw = srgb_to_color32(meta.accent_srgb);
                let is_active = theme.glass_preset == p && theme.custom_preset.is_none();
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(3), sw);
                    if ui
                        .selectable_label(is_active, format!("{} ({})", meta.name, meta.accent_hex))
                        .clicked()
                    {
                        apply_curated_theme_preset(theme, color_wheel, p);
                        changed = true;
                    }
                });
            }
        });
    changed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    PopoutAndDisplay,
    AutomationAndAlerts,
    RemoteAndUpdates,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [
        Self::Appearance,
        Self::PopoutAndDisplay,
        Self::AutomationAndAlerts,
        Self::RemoteAndUpdates,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::PopoutAndDisplay => "Popout & Display",
            Self::AutomationAndAlerts => "Automation & Alerts",
            Self::RemoteAndUpdates => "Remote & Updates",
        }
    }

    const fn icon(self) -> SettingsIcon {
        match self {
            Self::Appearance => SettingsIcon::Appearance,
            Self::PopoutAndDisplay => SettingsIcon::Popout,
            Self::AutomationAndAlerts => SettingsIcon::Automation,
            Self::RemoteAndUpdates => SettingsIcon::Remote,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsSearchEntry {
    pub row_id: &'static str,
    pub tab: SettingsTab,
    pub section: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub keywords: &'static str,
    pub icon: SettingsIcon,
    pub expander_id: Option<&'static str>,
}

pub const SETTINGS_SEARCH_CATALOG: &[SettingsSearchEntry] = &[
    // Appearance -> NexusGlass
    SettingsSearchEntry {
        row_id: "hg.backdrop",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "NexusGlass Backdrop",
        subtitle: "Translucent window glass with live edge refraction and surface tint.",
        keywords: "nexusglass hyperglass crystal glass backdrop translucency blur",
        icon: SettingsIcon::Sparkles,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "hg.frost",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "Frost",
        subtitle: "Blur strength of the backdrop behind the window.",
        keywords: "frost blur sigma nexusglass hyperglass",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "hg.tint",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "Tint",
        subtitle: "Theme tint strength and dark dimming over the glass.",
        keywords: "tint dim dark light nexusglass hyperglass",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "hg.refraction",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "Edge refraction",
        subtitle: "How strongly the curved window edges bend the backdrop.",
        keywords: "refraction bevel rim bend nexusglass hyperglass",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "hg.saturation",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "Color saturation",
        subtitle: "Richness of colors seen through the glass.",
        keywords: "saturation color vibrancy nexusglass hyperglass",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "hg.surface_wash",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "Surface wash",
        subtitle: "Veil opacity of Nexus panels and cards over the glass.",
        keywords: "surface wash opacity veil panel card nexusglass hyperglass",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "hg.freeze",
        tab: SettingsTab::Appearance,
        section: "NexusGlass",
        title: "Freeze glass while not in front",
        subtitle: "Hold the last backdrop frame when the window is in the background.",
        keywords: "freeze background focus pause nexusglass hyperglass",
        icon: SettingsIcon::Clock,
        expander_id: None,
    },
    // Appearance -> Theme & Visual Effects
    SettingsSearchEntry {
        row_id: "app.bloom",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Visual Bloom (VFD Phosphor & Trace Glow)",
        subtitle: "Phosphor glow on VFD meters and trace highlights.",
        keywords: "bloom glow phosphor vfd",
        icon: SettingsIcon::Bloom,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.bloom_level",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Bloom Level",
        subtitle: "Intensity of phosphor and trace bloom (1 to 11).",
        keywords: "bloom level intensity",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.saturation",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Display Saturation",
        subtitle: "Global color saturation multiplier across the UI.",
        keywords: "display saturation color",
        icon: SettingsIcon::Saturation,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.curves",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Smooth Graph Curves (Cubic Bezier)",
        subtitle: "Render telemetry charts with cubic Bezier curves.",
        keywords: "graph curves bezier smooth",
        icon: SettingsIcon::Curve,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.hf_visuals",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "High-Frequency Visuals (60 Hz Frame Pacing)",
        subtitle: "Smooth 60 Hz meter ballistics and animations.",
        keywords: "high frequency 60hz frame pacing animations",
        icon: SettingsIcon::Speed,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.smooth_scroll",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Smooth 60 Hz graph scrolling",
        subtitle: "Continuously animates time-series graphs between 1 Hz updates.",
        keywords: "smooth scroll 60hz time series graph",
        icon: SettingsIcon::Curve,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.density",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Density",
        subtitle: "Spacing of cards, tables and page margins.",
        keywords: "density compact comfortable spacing margin",
        icon: SettingsIcon::Density,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.presets",
        tab: SettingsTab::Appearance,
        section: "Theme & Visual Effects",
        title: "Curated Theme Presets",
        subtitle: "Choose from 23 built-in Crystal-Glass and KDE theme presets.",
        keywords: "theme presets dracula nord solarized kde crystal",
        icon: SettingsIcon::Appearance,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "app.studio",
        tab: SettingsTab::Appearance,
        section: "Custom Theme Studio",
        title: "Custom Theme Studio (HSV Wheel & JSON)",
        subtitle: "Customize colors with the HSV wheel or import/export preset JSON.",
        keywords: "hsv color wheel custom theme json import export",
        icon: SettingsIcon::ThemeStudio,
        expander_id: Some("theme_studio"),
    },
    SettingsSearchEntry {
        row_id: "app.welcome_tour",
        tab: SettingsTab::Appearance,
        section: "Welcome Tour",
        title: "Replay Welcome Tour",
        subtitle: "Re-open the 4-step introduction to telemetry, NexusGlass, and tools.",
        keywords: "welcome tour intro onboarding tutorial help",
        icon: SettingsIcon::Sparkles,
        expander_id: None,
    },
    // Popout & Display
    SettingsSearchEntry {
        row_id: "pop.display_mode",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Display & Telemetry Cadence",
        title: "Display Mode",
        subtitle: "Use full-color palette, monochrome, or phosphor tint.",
        keywords: "display mode color mono tint green amber blue red purple",
        icon: SettingsIcon::Popout,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.vfd_color",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Display & Telemetry Cadence",
        title: "VFD Color",
        subtitle: "Set VFD instrument phosphor color.",
        keywords: "vfd phosphor auto amber green cyan",
        icon: SettingsIcon::Bloom,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.refresh_rate",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Display & Telemetry Cadence",
        title: "Refresh Rate",
        subtitle: "Telemetry sampling cadence (4Hz, 2Hz, 1Hz, 0.5Hz).",
        keywords: "refresh rate polling cadence hz interval",
        icon: SettingsIcon::Speed,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.gaming_mode",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Display & Telemetry Cadence",
        title: "Gaming Mode",
        subtitle: "Pause background shaders and throttle background hogs.",
        keywords: "gaming mode throttle fps",
        icon: SettingsIcon::Speed,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.window",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Popout Mini-Monitor",
        title: "Popout Window",
        subtitle: "Open or close the floating .nexusskin desktop mini-monitor.",
        keywords: "popout mini monitor floating window",
        icon: SettingsIcon::Popout,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.skin",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Popout Mini-Monitor",
        title: "Popout Skin",
        subtitle: "Select .nexusskin faceplate style.",
        keywords: "popout skin console traces winamp media player",
        icon: SettingsIcon::Appearance,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.opacity",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Popout Mini-Monitor",
        title: "Popout Opacity",
        subtitle: "Transparency of the floating mini-monitor.",
        keywords: "popout opacity transparency",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.hover_opaque",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Popout Mini-Monitor",
        title: "Full Opacity on Hover",
        subtitle: "Make the floating mini-monitor fully opaque when hovered.",
        keywords: "popout hover opacity",
        icon: SettingsIcon::Popout,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "pop.reset_pos",
        tab: SettingsTab::PopoutAndDisplay,
        section: "Popout Mini-Monitor",
        title: "Default Placement",
        subtitle: "Move the floating mini-monitor back to its default screen position.",
        keywords: "reset popout position placement",
        icon: SettingsIcon::Popout,
        expander_id: None,
    },
    // Automation & Alerts
    SettingsSearchEntry {
        row_id: "auto.quiet_hours",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Quiet Hours & Automation",
        title: "Quiet Hours Window",
        subtitle: "Suppress notifications during configured quiet hours.",
        keywords: "quiet hours schedule suppress notifications",
        icon: SettingsIcon::Clock,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.quiet_times",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Quiet Hours & Automation",
        title: "Window (Start / End HH:MM)",
        subtitle: "Start and end timestamps for Quiet Hours.",
        keywords: "quiet hours start end time hh:mm",
        icon: SettingsIcon::Clock,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.autobalance",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Quiet Hours & Automation",
        title: "Auto-Balance High-CPU (>80% CPU to nice +10)",
        subtitle: "Automatically renice sustained high-CPU processes.",
        keywords: "autobalance cpu nice priority throttle",
        icon: SettingsIcon::Automation,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.idle_throttle",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Quiet Hours & Automation",
        title: "Throttle Idle Background (nice +19)",
        subtitle: "Lower scheduling priority for idle background tasks.",
        keywords: "idle throttle background nice priority",
        icon: SettingsIcon::Automation,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.auto_execute",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Quiet Hours & Automation",
        title: "Execute automation actions automatically",
        subtitle: "Apply priority and Efficiency Mode (EcoQoS) changes to matching processes when enabled.",
        keywords: "automation auto execute priority ecoqos efficiency mode rules",
        icon: SettingsIcon::Automation,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.alert_cpu",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Alert Thresholds & Webhook",
        title: "CPU Alert %",
        subtitle: "Trigger warning alert when CPU exceeds threshold.",
        keywords: "cpu alert threshold warning",
        icon: SettingsIcon::Alert,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.alert_mem",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Alert Thresholds & Webhook",
        title: "Memory Alert %",
        subtitle: "Trigger warning alert when memory exceeds threshold.",
        keywords: "memory ram alert threshold",
        icon: SettingsIcon::Alert,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.alert_temp",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Alert Thresholds & Webhook",
        title: "Thermal Alert C",
        subtitle: "Trigger warning alert when temperature exceeds threshold.",
        keywords: "thermal temperature celsius alert threshold",
        icon: SettingsIcon::Alert,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.alert_disk",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Alert Thresholds & Webhook",
        title: "Disk Alert %",
        subtitle: "Trigger warning alert when disk usage exceeds threshold.",
        keywords: "disk storage alert threshold",
        icon: SettingsIcon::Alert,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.webhook",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Alert Thresholds & Webhook",
        title: "Webhook URL",
        subtitle: "Optional outbound webhook URL for alert delivery.",
        keywords: "webhook url http alert notification",
        icon: SettingsIcon::Alert,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.watchdog",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Watchdog Rules",
        title: "Watchdog Rules",
        subtitle: "Create persistent process patterns that adjust priority or alert.",
        keywords: "watchdog rules process pattern cpu",
        icon: SettingsIcon::Shield,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "auto.confirmations",
        tab: SettingsTab::AutomationAndAlerts,
        section: "Safety & Confirmations",
        title: "Process Action Confirmations",
        subtitle: "Restore confirmation prompts for Quit, Force Quit, Suspend, Resume.",
        keywords: "confirmations safety reset prompts",
        icon: SettingsIcon::Shield,
        expander_id: None,
    },
    // Remote & Updates
    SettingsSearchEntry {
        row_id: "rem.server",
        tab: SettingsTab::RemoteAndUpdates,
        section: "Companion Remote Server",
        title: "Encrypted Telemetry Server",
        subtitle: "Start or stop the ChaCha20-Poly1305 encrypted companion server.",
        keywords: "remote server encrypted chacha20 telemetry",
        icon: SettingsIcon::Remote,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "rem.cgnat",
        tab: SettingsTab::RemoteAndUpdates,
        section: "Companion Remote Server",
        title: "Allow Tailscale / CGNAT peers (100.64.0.0/10)",
        subtitle: "Permit companion connections from Tailscale CGNAT addresses.",
        keywords: "tailscale cgnat peers remote",
        icon: SettingsIcon::Remote,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "rem.bonjour",
        tab: SettingsTab::RemoteAndUpdates,
        section: "Companion Remote Server",
        title: "Advertise via Bonjour (dns-sd -R)",
        subtitle: "Broadcast companion server availability on local network.",
        keywords: "bonjour mdns dns-sd advertise",
        icon: SettingsIcon::Remote,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "rem.sensors_hwinfo",
        tab: SettingsTab::RemoteAndUpdates,
        section: "Sensors",
        title: "HWiNFO Shared Memory (Windows)",
        subtitle: "Opt-in Layer 2 hardware sensor bridge via HWiNFO64 SM2 shared memory.",
        keywords: "sensors hwinfo sm2 shared memory bridge windows temperature fan",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "rem.sensors_lhm",
        tab: SettingsTab::RemoteAndUpdates,
        section: "Sensors",
        title: "LibreHardwareMonitor Local HTTP",
        subtitle: "Opt-in Layer 2 hardware sensor bridge via local HTTP JSON endpoint.",
        keywords: "sensors librehardwaremonitor lhm http localhost url bridge",
        icon: SettingsIcon::Sliders,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "rem.ai_mcp",
        tab: SettingsTab::RemoteAndUpdates,
        section: "AI Access",
        title: "Enable Local AI Access (MCP)",
        subtitle: "Configure local stdio MCP server (`nexus --mcp`) with privacy redaction.",
        keywords: "ai mcp model context protocol claude cursor json config",
        icon: SettingsIcon::Sparkles,
        expander_id: None,
    },
    SettingsSearchEntry {
        row_id: "rem.updates",
        tab: SettingsTab::RemoteAndUpdates,
        section: "Updates",
        title: "Updates",
        subtitle: "Manage automatic release checks and manually check for updates.",
        keywords: "updates release check version download",
        icon: SettingsIcon::Update,
        expander_id: None,
    },
];

pub fn search_settings_entries(query: &str) -> Vec<&'static SettingsSearchEntry> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    SETTINGS_SEARCH_CATALOG
        .iter()
        .filter(|entry| {
            let title = entry.title.to_ascii_lowercase();
            let sub = entry.subtitle.to_ascii_lowercase();
            let kw = entry.keywords.to_ascii_lowercase();
            let sec = entry.section.to_ascii_lowercase();
            let tab = entry.tab.label().to_ascii_lowercase();
            tokens.iter().all(|tok| {
                title.contains(tok)
                    || sub.contains(tok)
                    || kw.contains(tok)
                    || sec.contains(tok)
                    || tab.contains(tok)
            })
        })
        .collect()
}

/// Centers a single readable column up to `max_width` inside the available width.
pub fn centered_settings_column(
    ui: &mut egui::Ui,
    max_width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let avail = ui.available_width().max(240.0);
    let col_w = avail.min(max_width);
    let side_pad = ((avail - col_w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        if side_pad > 0.0 {
            ui.add_space(side_pad);
        }
        ui.allocate_ui_with_layout(
            Vec2::new(col_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(col_w);
                ui.set_max_width(col_w);
                add_contents(ui);
            },
        );
    });
}

/// Renders one Settings row with a left-aligned label and right-aligned control(s).
pub fn settings_row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(label).font(FontId::proportional(TEXT_BODY)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.horizontal(|ui| control(ui));
        });
    });
    ui.add_space(2.0);
}

/// Renders one Settings row with a title, secondary subtitle, and right-aligned control(s).
pub fn settings_row_with_subtitle(
    ui: &mut egui::Ui,
    label: &str,
    subtitle: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 48.0).max(160.0));
            ui.label(RichText::new(label).font(FontId::proportional(TEXT_BODY)));
            ui.add(
                egui::Label::new(
                    RichText::new(subtitle)
                        .font(FontId::proportional(TEXT_CAPTION))
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.horizontal(|ui| control(ui));
        });
    });
    ui.add_space(2.0);
}

/// Renders the sidebar-footer `"Colors / Themes"` button and its compact appearance popover.
/// Returns `true` when any theme control changed.
pub fn draw_colors_themes_button(
    ui: &mut egui::Ui,
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
    last_tint_mode: &mut DisplayMode,
    accent: Color32,
) -> bool {
    let mut changed = false;
    let (response, _) = egui::containers::menu::MenuButton::new("Colors / Themes")
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
            ui.set_min_width(270.0);
            ui.set_max_width(300.0);

            ui.label(RichText::new("Theme Preset").strong());
            if let Some(custom) = &theme.custom_preset {
                ui.label(
                    RichText::new(format!("Active: {} (Custom)", custom.name))
                        .small()
                        .color(accent),
                );
            }
            if draw_curated_theme_presets_list(
                ui,
                "footer_themes_presets_list",
                165.0,
                theme,
                color_wheel,
            ) {
                changed = true;
            }

            ui.separator();
            ui.label(RichText::new("Meter Style").strong());
            ui.horizontal_wrapped(|ui| {
                for style in [
                    nexus_core::InstrumentStyle::Modern,
                    nexus_core::InstrumentStyle::RetroVfd,
                ] {
                    if ui
                        .selectable_label(theme.instrument_style == style, style.label())
                        .clicked()
                    {
                        theme.instrument_style = style;
                        changed = true;
                    }
                }
            });

            ui.separator();
            ui.label(RichText::new("Display Mode").strong());
            let is_tint = !matches!(theme.display_mode, DisplayMode::Color | DisplayMode::Mono);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(theme.display_mode == DisplayMode::Color, "Color")
                    .clicked()
                {
                    theme.display_mode = DisplayMode::Color;
                    changed = true;
                }
                if ui
                    .selectable_label(theme.display_mode == DisplayMode::Mono, "Mono")
                    .clicked()
                {
                    theme.display_mode = DisplayMode::Mono;
                    changed = true;
                }
                if ui.selectable_label(is_tint, "Tint").clicked() {
                    theme.display_mode = *last_tint_mode;
                    changed = true;
                }
            });
            if is_tint {
                ui.horizontal_wrapped(|ui| {
                    for tint in [
                        DisplayMode::Green,
                        DisplayMode::Amber,
                        DisplayMode::Blue,
                        DisplayMode::Red,
                        DisplayMode::Purple,
                    ] {
                        if ui
                            .selectable_label(theme.display_mode == tint, tint.title())
                            .clicked()
                        {
                            theme.display_mode = tint;
                            *last_tint_mode = tint;
                            changed = true;
                        }
                    }
                });
            }

            ui.add_space(4.0);
            ui.label(RichText::new("VFD Color").strong());
            ui.horizontal_wrapped(|ui| {
                for (vc, label) in [
                    (VfdTextColor::Automatic, "Auto"),
                    (VfdTextColor::Amber, "Amber"),
                    (VfdTextColor::Green, "Green"),
                    (VfdTextColor::Blue, "Cyan"),
                ] {
                    if ui
                        .selectable_label(theme.vfd_text_color == vc, label)
                        .clicked()
                    {
                        theme.vfd_text_color = vc;
                        changed = true;
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Saturation");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Slider::new(&mut theme.display_saturation, 0.0..=1.5)
                                .fixed_decimals(2),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut theme.visual_bloom, "Visual Bloom")
                    .changed()
                {
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            theme.visual_bloom,
                            egui::Slider::new(&mut theme.visual_bloom_level, 1..=11),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
            });
        });
    response.on_hover_text("Quick theme preset, display mode, VFD color, saturation, and bloom");
    changed
}

fn draw_settings_search_input(ui: &mut egui::Ui, query: &mut String, width: f32) {
    ui.horizontal(|ui| {
        ui.set_max_width(width);
        let edit_w = if query.is_empty() {
            width
        } else {
            (width - 26.0).max(80.0)
        };
        ui.add(
            egui::TextEdit::singleline(query)
                .desired_width(edit_w)
                .hint_text("Search settings..."),
        );
        if !query.is_empty()
            && ui
                .add_sized(Vec2::new(22.0, 22.0), egui::Button::new("×"))
                .on_hover_text("Clear search")
                .clicked()
        {
            query.clear();
        }
    });
}

fn draw_settings_nav_row(
    ui: &mut egui::Ui,
    tab: SettingsTab,
    selected: bool,
    is_strip: bool,
    is_glass: bool,
    accent: Color32,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, NAV_ROW_H), egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let dark = ui.visuals().dark_mode;
        let fill = if selected {
            if is_glass {
                if dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 34)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 115)
                }
            } else if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 24)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 18)
            }
        } else if resp.hovered() {
            if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, 10)
            }
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            let stroke = if selected && is_glass {
                Stroke::new(
                    1.0,
                    if dark {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 56)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 180)
                    },
                )
            } else {
                Stroke::NONE
            };
            painter.rect(
                rect,
                CornerRadius::same(7),
                fill,
                stroke,
                StrokeKind::Inside,
            );
        }
        if selected {
            let bar = Rect::from_min_size(
                Pos2::new(rect.left() + 3.0, rect.center().y - 9.0),
                Vec2::new(3.0, 18.0),
            );
            painter.rect_filled(bar, CornerRadius::same(2), accent);
        }

        let fg = if selected {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().text_color()
        };
        let icon_center = if is_strip {
            rect.center()
        } else {
            Pos2::new(rect.left() + 20.0, rect.center().y)
        };
        let icon_rect = Rect::from_center_size(icon_center, Vec2::splat(16.0));
        draw_settings_icon(
            painter,
            icon_rect,
            tab.icon(),
            if selected { accent } else { fg },
        );

        if !is_strip {
            let text_pos = Pos2::new(rect.left() + 36.0, rect.center().y);
            let font = if selected {
                crate::theme::spacing::font_medium(14.0)
            } else {
                FontId::proportional(14.0)
            };
            painter.text(text_pos, egui::Align2::LEFT_CENTER, tab.label(), font, fg);
        }
    }
    if is_strip {
        resp.on_hover_text(tab.label())
    } else {
        resp
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_settings_view(
    ui: &mut egui::Ui,
    active_tab: &mut SettingsTab,
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
    saved_custom_presets: &mut Vec<ThemePresetMetadata>,
    preset_json_buf: &mut String,
    quiet_hours: &mut QuietHoursService,
    autobalance: &mut AutoBalanceService,
    idle_throttle: &mut IdleThrottleService,
    automation_auto_execute: &mut bool,
    alerts_cpu_thresh: &mut f64,
    alerts_mem_thresh: &mut f64,
    alerts_temp_thresh: &mut f64,
    alerts_disk_thresh: &mut f64,
    alerts_webhook_buf: &mut String,
    runtime_state: &AutomationRuntimeState,
    remote_server: &mut Option<RemoteServerHandle>,
    remote_allow_cgnat: &mut bool,
    remote_advertise_bonjour: &mut bool,
    sensor_ai: &mut SensorAndAiSettings,
    tokio_handle: &tokio::runtime::Handle,
    status_out: &mut String,
    replay_welcome: &mut bool,
    accent: Color32,
    popout_display: &mut dyn FnMut(&mut egui::Ui, &mut ThemeEngine),
    automation_extra: &mut dyn FnMut(&mut egui::Ui),
    updates: &mut dyn FnMut(&mut egui::Ui),
) -> bool {
    let mut dirty = false;
    let is_glass = theme.effective_nexusglass_enabled();
    let ctx = ui.ctx().clone();

    let search_id = egui::Id::unique("nexus_settings_search_query");
    let studio_open_id = egui::Id::unique("nexus_settings_studio_open");
    let mut search_query = ctx.data_mut(|d| d.get_temp::<String>(search_id).unwrap_or_default());
    let mut studio_open = ctx.data_mut(|d| d.get_temp::<bool>(studio_open_id).unwrap_or(false));

    let avail_w = ui.available_width().max(260.0);
    let col_w = avail_w.min(CONTENT_MAX_W);
    let _ = (
        NAV_RAIL_W,
        NAV_STRIP_W,
        nav_is_strip(avail_w),
        draw_settings_nav_row,
    );

    ui.vertical(|ui| {
        ui.set_max_width(col_w);

        // Top Settings header row: title on left, inline search on right (no second sidebar)
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new("Settings")
                    .font(crate::theme::spacing::font_semibold(20.0))
                    .color(ui.visuals().strong_text_color()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let search_w = (col_w * 0.32).clamp(180.0, 260.0);
                draw_settings_search_input(ui, &mut search_query, search_w);
            });
        });

        ui.add_space(SPACE_SM);

        // Horizontal segmented tab bar replacing the inner vertical sidebar
        let is_dark = ui.visuals().dark_mode;
        let card_bg = ui.visuals().extreme_bg_color;
        let tab_bar_fill = Color32::from_rgba_unmultiplied(
            card_bg.r(),
            card_bg.g(),
            card_bg.b(),
            if is_dark { 196 } else { 220 },
        );
        egui::Frame::new()
            .fill(tab_bar_fill)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for tab in SettingsTab::ALL {
                        let selected = search_query.trim().is_empty() && *active_tab == tab;
                        let tab_fill = if selected {
                            if is_dark {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 24)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 235)
                            }
                        } else {
                            Color32::TRANSPARENT
                        };
                        let fg = if selected {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        let resp = egui::Frame::new()
                            .fill(tab_fill)
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (ic_r, _) = ui.allocate_exact_size(
                                        Vec2::splat(15.0),
                                        Sense::hover(),
                                    );
                                    if ui.is_rect_visible(ic_r) {
                                        draw_settings_icon(
                                            ui.painter(),
                                            ic_r,
                                            tab.icon(),
                                            if selected { accent } else { fg },
                                        );
                                    }
                                    let font = if selected {
                                        crate::theme::spacing::font_medium(13.5)
                                    } else {
                                        FontId::proportional(13.5)
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(tab.label()).font(font).color(fg),
                                        )
                                        .selectable(false),
                                    );
                                });
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if !selected && resp.hovered() {
                            let hover = if is_dark {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 10)
                            } else {
                                Color32::from_rgba_unmultiplied(15, 23, 42, 8)
                            };
                            ui.painter()
                                .rect_filled(resp.rect, CornerRadius::same(7), hover);
                        }
                        if resp.clicked() {
                            *active_tab = tab;
                            search_query.clear();
                        }
                    }
                });
            });

        ui.add_space(SPACE_MD);

        // Scrollable Settings content column
        let content_h = ui.available_height().max(240.0);
        ui.allocate_ui_with_layout(
            Vec2::new(col_w, content_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(col_w);

                egui::ScrollArea::vertical()
                    .id_salt("settings_view_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_width(col_w);
                        ui.set_max_width(col_w);

                        let trimmed = search_query.trim();
                        if !trimmed.is_empty() {
                            let matches = search_settings_entries(trimmed);
                            ui.label(
                                RichText::new(format!("Search results for \"{trimmed}\""))
                                    .font(FontId::proportional(TEXT_SECTION))
                                    .strong()
                                    .color(ui.visuals().strong_text_color()),
                            );
                            ui.add_space(SPACE_SM);

                            if matches.is_empty() {
                                settings_group_card(ui, |ui| {
                                    ui.label(
                                        RichText::new("No matching settings found.")
                                            .font(FontId::proportional(TEXT_BODY))
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                });
                            } else {
                                for tab in SettingsTab::ALL {
                                    let group: Vec<&SettingsSearchEntry> = matches
                                        .iter()
                                        .copied()
                                        .filter(|e| e.tab == tab)
                                        .collect();
                                    if group.is_empty() {
                                        continue;
                                    }
                                    settings_group_card(ui, |ui| {
                                        settings_group_header(
                                            ui,
                                            tab.icon(),
                                            tab.label(),
                                            &format!("{} matching setting(s)", group.len()),
                                            accent,
                                            |_| {},
                                        );
                                        for (idx, entry) in group.iter().enumerate() {
                                            if idx > 0 {
                                                draw_hairline(ui);
                                            }
                                            let row_resp = ui
                                                .horizontal(|ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    ui.set_min_height(48.0);
                                                    let (ic_r, _) = ui.allocate_exact_size(
                                                        Vec2::splat(18.0),
                                                        Sense::hover(),
                                                    );
                                                    if ui.is_rect_visible(ic_r) {
                                                        draw_settings_icon(
                                                            ui.painter(),
                                                            ic_r,
                                                            entry.icon,
                                                            accent,
                                                        );
                                                    }
                                                    ui.add_space(4.0);
                                                    let max_text_w =
                                                        (ui.available_width() - 72.0).max(120.0);
                                                    ui.vertical(|ui| {
                                                        ui.set_max_width(max_text_w);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(entry.title)
                                                                    .font(FontId::proportional(
                                                                        TEXT_BODY,
                                                                    ))
                                                                    .strong(),
                                                            )
                                                            .wrap(),
                                                        );
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(format!(
                                                                    "{} · {}",
                                                                    entry.section, entry.subtitle
                                                                ))
                                                                .font(FontId::proportional(
                                                                    TEXT_CAPTION,
                                                                ))
                                                                .color(
                                                                    ui.visuals().weak_text_color(),
                                                                ),
                                                            )
                                                            .wrap(),
                                                        );
                                                    });
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new("Open →")
                                                                    .font(FontId::proportional(
                                                                        TEXT_CAPTION,
                                                                    ))
                                                                    .color(accent),
                                                            );
                                                        },
                                                    );
                                                })
                                                .response
                                                .interact(Sense::click());
                                            if row_resp.hovered() {
                                                ui.ctx()
                                                    .set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if row_resp.clicked() {
                                                *active_tab = entry.tab;
                                                if entry.expander_id == Some("theme_studio") {
                                                    studio_open = true;
                                                }
                                                set_row_highlight(&ctx, entry.row_id);
                                                search_query.clear();
                                            }
                                        }
                                    });
                                    ui.add_space(SPACE_SM);
                                }
                            }
                            return;
                        }

                        match *active_tab {
                            SettingsTab::Appearance => {
                                // Dedicated NexusGlass card at the top of Appearance
                                settings_group_card(ui, |ui| {
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Sparkles,
                                        "NexusGlass",
                                        "Live optical window backdrop. Changes apply immediately.",
                                        accent,
                                        |ui| {
                                            if ui.button("Reset to defaults").clicked() {
                                                theme.reset_nexusglass();
                                                dirty = true;
                                            }
                                            ui.add_space(SPACE_XS);
                                            let badge_col = if is_glass {
                                                hig_blue(ui)
                                            } else {
                                                hig_gray(ui)
                                            };
                                            let badge_label = if theme.os_reduced_transparency {
                                                "Reduced Transparency (Solid)"
                                            } else if is_glass {
                                                theme.glass_backend.label()
                                            } else {
                                                "Standard (Solid)"
                                            };
                                            hig_status_pill(ui, badge_label, badge_col);
                                        },
                                    );

                                    if theme.os_reduced_transparency {
                                        theme.nexusglass_enabled = false;
                                    }

                                    let (hl, scr) = consume_row_highlight(&ctx, "hg.backdrop");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Sparkles),
                                        "NexusGlass Backdrop",
                                        Some(if theme.os_reduced_transparency {
                                            "Disabled because OS Reduce Transparency is active."
                                        } else {
                                            "Opt-in translucent window glass with live edge refraction and surface tint."
                                        }),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            ui.add_enabled_ui(
                                                !theme.os_reduced_transparency,
                                                |ui| {
                                                    if liquid_toggle(
                                                        ui,
                                                        &mut theme.nexusglass_enabled,
                                                        is_glass,
                                                    )
                                                    .changed()
                                                    {
                                                        dirty = true;
                                                    }
                                                },
                                            );
                                        },
                                    );

                                    ui.add_enabled_ui(is_glass, |ui| {
                                        draw_hairline(ui);
                                        let (hl, scr) = consume_row_highlight(&ctx, "hg.frost");
                                        settings_item_row(
                                            ui,
                                            None,
                                            "Frost",
                                            Some("How much the backdrop behind the window blurs."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_slider(
                                                    ui,
                                                    &mut theme.nexusglass_frost,
                                                    0..=100,
                                                    "",
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );

                                        draw_hairline(ui);
                                        let (hl, scr) = consume_row_highlight(&ctx, "hg.tint");
                                        settings_item_row(
                                            ui,
                                            None,
                                            "Tint",
                                            Some("Theme tint strength and dark dimming over the glass."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_slider(
                                                    ui,
                                                    &mut theme.nexusglass_tint,
                                                    0..=100,
                                                    "",
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );

                                        draw_hairline(ui);
                                        let (hl, scr) =
                                            consume_row_highlight(&ctx, "hg.refraction");
                                        settings_item_row(
                                            ui,
                                            None,
                                            "Edge refraction",
                                            Some("How strongly the curved window edges bend the backdrop."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_slider(
                                                    ui,
                                                    &mut theme.nexusglass_refraction,
                                                    0..=100,
                                                    "",
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );

                                        draw_hairline(ui);
                                        let (hl, scr) =
                                            consume_row_highlight(&ctx, "hg.saturation");
                                        settings_item_row(
                                            ui,
                                            None,
                                            "Color saturation",
                                            Some("Richness of colors seen through the glass."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_slider(
                                                    ui,
                                                    &mut theme.nexusglass_saturation,
                                                    0..=100,
                                                    "",
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );

                                        draw_hairline(ui);
                                        let (hl, scr) =
                                            consume_row_highlight(&ctx, "hg.surface_wash");
                                        settings_item_row(
                                            ui,
                                            None,
                                            "Surface wash",
                                            Some("Veil opacity of Nexus panels and cards over the glass."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_slider(
                                                    ui,
                                                    &mut theme.nexusglass_surface_wash,
                                                    0..=100,
                                                    "",
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );

                                        draw_hairline(ui);
                                        let (hl, scr) = consume_row_highlight(&ctx, "hg.freeze");
                                        settings_item_row(
                                            ui,
                                            Some(SettingsIcon::Clock),
                                            "Freeze glass while not in front",
                                            Some("Hold the last backdrop frame when the window is in the background."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_toggle(
                                                    ui,
                                                    &mut theme.nexusglass_freeze_behind,
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );
                                    });
                                });

                                ui.add_space(SPACE_SM);

                                // Theme & Visual Effects card
                                settings_group_card(ui, |ui| {
                                    let lum = theme.luminance_analyzer.current_luminance;
                                    let floor = theme.luminance_analyzer.current_opacity_floor;
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Appearance,
                                        &format!(
                                            "Theme & Visual Effects ({} Presets)",
                                            CrystalGlassPreset::ALL.len()
                                        ),
                                        &format!(
                                            "Wallpaper luminance {:.3} · Adaptive glass floor {:.2}",
                                            lum, floor
                                        ),
                                        accent,
                                        |_| {},
                                    );

                                    let (hl, scr) = consume_row_highlight(&ctx, "app.meter_style");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Sliders),
                                        "Meter & Instrument Style",
                                        Some("Clean modern bars by default, or classic 16-segment Retro VFD meters."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            ui.horizontal(|ui| {
                                                for style in [
                                                    nexus_core::InstrumentStyle::RetroVfd,
                                                    nexus_core::InstrumentStyle::Modern,
                                                ] {
                                                    if ui
                                                        .selectable_label(
                                                            theme.instrument_style == style,
                                                            style.label(),
                                                        )
                                                        .clicked()
                                                    {
                                                        theme.instrument_style = style;
                                                        dirty = true;
                                                    }
                                                }
                                            });
                                        },
                                    );

                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "app.bloom");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Bloom),
                                        "Visual Bloom (VFD Phosphor & Trace Glow)",
                                        Some("Phosphor glow on VFD meters and trace highlights."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(ui, &mut theme.visual_bloom, is_glass)
                                                .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );

                                    if theme.visual_bloom {
                                        draw_hairline(ui);
                                        let (hl, scr) =
                                            consume_row_highlight(&ctx, "app.bloom_level");
                                        settings_item_row(
                                            ui,
                                            Some(SettingsIcon::Sliders),
                                            "Bloom Level",
                                            Some("Intensity of phosphor and trace bloom (1 to 11)."),
                                            hl,
                                            scr,
                                            accent,
                                            |ui| {
                                                if liquid_slider(
                                                    ui,
                                                    &mut theme.visual_bloom_level,
                                                    1..=11,
                                                    "",
                                                    is_glass,
                                                )
                                                .changed()
                                                {
                                                    dirty = true;
                                                }
                                            },
                                        );
                                    }

                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "app.saturation");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Saturation),
                                        "Display Saturation",
                                        Some("Global color saturation multiplier across the interface."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_slider(
                                                ui,
                                                &mut theme.display_saturation,
                                                0.0..=1.5,
                                                "",
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );

                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "app.curves");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Curve),
                                        "Smooth Graph Curves (Cubic Bezier)",
                                        Some("Render telemetry charts with cubic Bezier curves."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut theme.smooth_graph_curves,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );

                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "app.hf_visuals");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Speed),
                                        "High-Frequency Visuals (60 Hz Frame Pacing)",
                                        Some("Smooth 60 Hz meter ballistics and animations."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut theme.high_frequency_visuals,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );

                                    draw_hairline(ui);
                                    let (hl, scr) =
                                        consume_row_highlight(&ctx, "app.smooth_scroll");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Curve),
                                        "Smooth 60 Hz graph scrolling",
                                        Some("Continuously animates time-series graphs between 1 Hz updates (off by default to save CPU)."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut theme.smooth_graph_scrolling,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );

                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "app.density");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Density),
                                        "Density",
                                        Some("Spacing of cards, tables and page margins. Text sizes do not change."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            for d in crate::theme::Density::ALL {
                                                if ui
                                                    .selectable_label(theme.density == d, d.label())
                                                    .clicked()
                                                    && theme.density != d
                                                {
                                                    theme.density = d;
                                                    dirty = true;
                                                }
                                            }
                                        },
                                    );

                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "app.presets");
                                    let selected_label = if let Some(custom) = &theme.custom_preset {
                                        format!("{} (Custom)", custom.name)
                                    } else {
                                        theme.glass_preset.metadata().name.to_string()
                                    };
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Appearance),
                                        "Curated Theme Presets",
                                        Some("Select a built-in Crystal-Glass or KDE scheme."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            egui::ComboBox::from_id_salt("settings_curated_presets_dropdown")
                                                .width(230.0)
                                                .selected_text(selected_label.as_str())
                                                .show_ui(ui, |ui| {
                                                    for p in CrystalGlassPreset::ALL {
                                                        let meta = p.metadata();
                                                        let sw = srgb_to_color32(meta.accent_srgb);
                                                        let is_active = theme.glass_preset == p
                                                            && theme.custom_preset.is_none();
                                                        ui.horizontal(|ui| {
                                                            let (r, _) = ui.allocate_exact_size(
                                                                Vec2::new(12.0, 12.0),
                                                                egui::Sense::hover(),
                                                            );
                                                            ui.painter().rect_filled(
                                                                r,
                                                                CornerRadius::same(3),
                                                                sw,
                                                            );
                                                            if ui
                                                                .selectable_label(
                                                                    is_active,
                                                                    format!(
                                                                        "{} ({})",
                                                                        meta.name, meta.accent_hex
                                                                    ),
                                                                )
                                                                .clicked()
                                                            {
                                                                apply_curated_theme_preset(
                                                                    theme,
                                                                    color_wheel,
                                                                    p,
                                                                );
                                                                dirty = true;
                                                                ui.close();
                                                            }
                                                        });
                                                    }
                                                });
                                        },
                                    );
                                });

                                ui.add_space(SPACE_SM);

                                // Collapsible Expander Card: Custom Theme Studio (HSV Wheel & JSON)
                                let (hl, scr) = consume_row_highlight(&ctx, "app.studio");
                                if hl > 0.0 {
                                    studio_open = true;
                                }
                                if scr {
                                    ui.scroll_to_cursor(Some(egui::Align::Center));
                                }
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
                                                *status_out =
                                                    "Exported active theme preset to JSON box."
                                                        .to_string();
                                            }
                                            if ui.button("Import Custom Preset JSON").clicked() {
                                                match theme
                                                    .import_custom_preset_json(preset_json_buf)
                                                {
                                                    Ok(m) => {
                                                        color_wheel.sync_from_meta(&m);
                                                        *status_out = format!(
                                                            "Imported custom preset '{}'",
                                                            m.name
                                                        );
                                                        dirty = true;
                                                    }
                                                    Err(e) => {
                                                        *status_out =
                                                            format!("Invalid preset JSON: {e}");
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

                                ui.add_space(SPACE_SM);

                                settings_group_card(ui, |ui| {
                                    let (hl, scr) =
                                        consume_row_highlight(&ctx, "app.welcome_tour");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Sparkles),
                                        "Welcome Tour",
                                        Some("Walk through telemetry honesty, NexusGlass, everyday tools, and power-user opt-ins."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if ui.button("Replay Welcome Tour").clicked() {
                                                *replay_welcome = true;
                                            }
                                        },
                                    );
                                });
                            }
                            SettingsTab::PopoutAndDisplay => {
                                popout_display(ui, theme);
                            }
                            SettingsTab::AutomationAndAlerts => {
                                settings_group_card(ui, |ui| {
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Clock,
                                        "Quiet Hours & Background Automation",
                                        "Control automatic background throttling and notification suppression windows.",
                                        accent,
                                        |ui| {
                                            if quiet_hours.is_active() {
                                                hig_status_pill(ui, "Quiet Active", hig_blue(ui));
                                            } else {
                                                hig_status_pill(ui, "Inactive", hig_gray(ui));
                                            }
                                        },
                                    );
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.quiet_hours");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Clock),
                                        "Quiet Hours Window",
                                        Some("Suppress non-critical alerts during configured hours."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut quiet_hours.enabled,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.quiet_times");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Clock),
                                        "Window (Start / End HH:MM)",
                                        Some("24-hour local time window for Quiet Hours."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            let mut s = quiet_hours.start_hhmm.to_string();
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut s)
                                                        .desired_width(58.0),
                                                )
                                                .changed()
                                            {
                                                quiet_hours.start_hhmm = CompactString::from(s);
                                                dirty = true;
                                            }
                                            ui.label("to");
                                            let mut e = quiet_hours.end_hhmm.to_string();
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut e)
                                                        .desired_width(58.0),
                                                )
                                                .changed()
                                            {
                                                quiet_hours.end_hhmm = CompactString::from(e);
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.autobalance");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Automation),
                                        "Auto-Balance High-CPU (>80% CPU to nice +10)",
                                        Some("Automatically lower priority of sustained high-CPU processes."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut autobalance.enabled,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) =
                                        consume_row_highlight(&ctx, "auto.idle_throttle");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Automation),
                                        "Throttle Idle Background (nice +19)",
                                        Some("Lower scheduling priority for idle background tasks."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut idle_throttle.enabled,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) =
                                        consume_row_highlight(&ctx, "auto.auto_execute");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Automation),
                                        "Execute automation actions automatically",
                                        Some("Applies priority and Efficiency Mode (EcoQoS) changes to matching processes when enabled. Off by default."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                automation_auto_execute,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    if !runtime_state.recent_automation_actions.is_empty() {
                                        draw_hairline(ui);
                                        ui.add_space(SPACE_XS);
                                        ui.label(
                                            RichText::new("Recent Automated Executions")
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .strong(),
                                        );
                                        for rec in runtime_state
                                            .recent_automation_actions
                                            .iter()
                                            .rev()
                                            .take(5)
                                        {
                                            let color = if rec.succeeded {
                                                hig_green(ui)
                                            } else {
                                                hig_amber(ui)
                                            };
                                            ui.colored_label(
                                                color,
                                                RichText::new(format!(
                                                    "• {} (PID {}): {} - {}",
                                                    rec.process_name,
                                                    rec.pid,
                                                    rec.action,
                                                    rec.detail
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

                                ui.add_space(SPACE_SM);

                                settings_group_card(ui, |ui| {
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Alert,
                                        "Alert Thresholds & Webhook",
                                        "Configure resource warning thresholds and optional outbound alert delivery.",
                                        accent,
                                        |_| {},
                                    );
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.alert_cpu");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Alert),
                                        "CPU Alert %",
                                        Some("Trigger alert when system CPU exceeds threshold."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_slider(
                                                ui,
                                                alerts_cpu_thresh,
                                                20.0..=100.0,
                                                "%",
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.alert_mem");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Alert),
                                        "Memory Alert %",
                                        Some("Trigger alert when physical memory exceeds threshold."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_slider(
                                                ui,
                                                alerts_mem_thresh,
                                                20.0..=100.0,
                                                "%",
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.alert_temp");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Alert),
                                        "Thermal Alert C",
                                        Some("Trigger alert when sensor temperature exceeds threshold."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_slider(
                                                ui,
                                                alerts_temp_thresh,
                                                40.0..=115.0,
                                                "°C",
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.alert_disk");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Alert),
                                        "Disk Alert %",
                                        Some("Trigger alert when disk usage exceeds threshold."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_slider(
                                                ui,
                                                alerts_disk_thresh,
                                                50.0..=99.0,
                                                "%",
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                dirty = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "auto.webhook");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Remote),
                                        "Webhook URL",
                                        Some("Optional HTTP endpoint for alert delivery."),
                                        hl,
                                        scr,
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
                                            &format!(
                                                "Recent Alerts: {}",
                                                runtime_state.recent_alerts.len()
                                            ),
                                            if runtime_state.recent_alerts.is_empty() {
                                                hig_green(ui)
                                            } else {
                                                hig_amber(ui)
                                            },
                                        );
                                        hig_status_pill(
                                            ui,
                                            &format!(
                                                "Active Rules: {}",
                                                runtime_state.active_rule_triggers.len()
                                            ),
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

                                ui.add_space(SPACE_SM);
                                automation_extra(ui);
                            }
                            SettingsTab::RemoteAndUpdates => {
                                settings_group_card(ui, |ui| {
                                    let (srv_lbl, srv_col) = if remote_server.is_some() {
                                        ("Active", hig_green(ui))
                                    } else {
                                        ("Stopped", hig_gray(ui))
                                    };
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Remote,
                                        "Companion Remote Server",
                                        &format!(
                                            "Bonjour ({BONJOUR_SERVICE_TYPE}, Port {DEFAULT_REMOTE_PORT}) · ChaCha20-Poly1305 encrypted telemetry"
                                        ),
                                        accent,
                                        |ui| {
                                            hig_status_pill(ui, srv_lbl, srv_col);
                                        },
                                    );
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.server");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Remote),
                                        "Encrypted Telemetry Server",
                                        Some("Start or stop the encrypted companion endpoint."),
                                        hl,
                                        scr,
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
                                                            *status_out = "Companion remote server started."
                                                                .to_string();
                                                        }
                                                        Err(err) => {
                                                            *status_out = format!(
                                                                "Remote server start failed: {err}"
                                                            );
                                                        }
                                                    }
                                                }
                                            } else if ui.button("Stop Remote Server").clicked() {
                                                if let Some(mut srv) = remote_server.take() {
                                                    srv.stop();
                                                }
                                                *status_out =
                                                    "Companion remote server stopped.".to_string();
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.cgnat");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Shield),
                                        "Allow Tailscale / CGNAT peers (100.64.0.0/10)",
                                        Some("Permit connections from Tailscale CGNAT addresses."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(ui, remote_allow_cgnat, is_glass)
                                                .changed()
                                                && let Some(srv) = remote_server
                                                && let Ok(mut st) = srv.status.lock()
                                            {
                                                st.allow_cgnat = *remote_allow_cgnat;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.bonjour");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Remote),
                                        "Advertise via Bonjour (dns-sd -R)",
                                        Some("Broadcast companion server availability on local network."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                remote_advertise_bonjour,
                                                is_glass,
                                            )
                                            .changed()
                                                && let Some(srv) = remote_server
                                            {
                                                match srv.set_bonjour_advertising(
                                                    *remote_advertise_bonjour,
                                                ) {
                                                    Ok(active) => {
                                                        *status_out = if active {
                                                            "Bonjour dns-sd advertising started."
                                                                .to_string()
                                                        } else {
                                                            "Bonjour dns-sd advertising stopped."
                                                                .to_string()
                                                        };
                                                    }
                                                    Err(err) => {
                                                        *status_out = format!(
                                                            "Bonjour toggle failed: {err}"
                                                        );
                                                    }
                                                }
                                            }
                                        },
                                    );
                                    ui.add_space(4.0);
                                    if let Some(srv) = remote_server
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
                                                RichText::new("Connected Peers: None")
                                                    .color(ui.visuals().weak_text_color()),
                                            );
                                        } else {
                                            for peer in &st.connected_peers {
                                                ui.label(format!(
                                                    "• {} ({}) @ {} [SAS {}]",
                                                    peer.device_name,
                                                    peer.device_id,
                                                    peer.peer_addr,
                                                    peer.sas_code
                                                ));
                                            }
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(
                                                "Server stopped. Private RFC1918/link-local policy active with ChaCha20-Poly1305 sealed frames.",
                                            )
                                            .font(FontId::proportional(11.5))
                                            .color(ui.visuals().weak_text_color()),
                                        );
                                    }
                                });

                                ui.add_space(SPACE_SM);

                                // Sensors (Layer 2 Opt-In Bridge)
                                settings_group_card(ui, |ui| {
                                    let bridge_status = sensor_bridge_status();
                                    let (bridge_pill, bridge_col) =
                                        if let Some(ref src) = bridge_status.active_source {
                                            (src.as_str(), hig_green(ui))
                                        } else if sensor_ai.hwinfo_bridge_enabled
                                            || sensor_ai.lhm_bridge_enabled
                                        {
                                            ("Configured", hig_amber(ui))
                                        } else {
                                            ("Off", hig_gray(ui))
                                        };
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Sliders,
                                        "Sensors",
                                        "Layer 2 Opt-In Hardware Sensor Bridge (Windows)",
                                        accent,
                                        |ui| {
                                            hig_status_pill(ui, bridge_pill, bridge_col);
                                        },
                                    );
                                    let mut bridge_changed = false;
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.sensors_hwinfo");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Sliders),
                                        "HWiNFO Shared Memory (Windows)",
                                        Some("Read temperatures, power, fans, and voltages from HWiNFO64 SM2 shared memory."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut sensor_ai.hwinfo_bridge_enabled,
                                                is_glass,
                                            )
                                            .changed()
                                            {
                                                bridge_changed = true;
                                            }
                                        },
                                    );
                                    draw_hairline(ui);
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.sensors_lhm");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Sliders),
                                        "LibreHardwareMonitor Local HTTP",
                                        Some("Poll LibreHardwareMonitor JSON web server on loopback."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut sensor_ai.lhm_bridge_enabled,
                                                is_glass,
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
                                                egui::TextEdit::singleline(
                                                    &mut sensor_ai.lhm_bridge_url,
                                                )
                                                .desired_width(url_w)
                                                .hint_text("http://127.0.0.1:8085/data.json"),
                                            )
                                            .changed()
                                        {
                                            bridge_changed = true;
                                        }
                                        if ui.button("Reset").clicked() {
                                            sensor_ai.lhm_bridge_url =
                                                "http://127.0.0.1:8085/data.json".to_string();
                                            bridge_changed = true;
                                        }
                                    });
                                    if bridge_changed {
                                        dirty = true;
                                        set_sensor_bridge_config(SensorBridgeConfig {
                                            hwinfo_enabled: sensor_ai.hwinfo_bridge_enabled,
                                            lhm_enabled: sensor_ai.lhm_bridge_enabled,
                                            lhm_url: sensor_ai.lhm_bridge_url.clone(),
                                        });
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
                                        .font(FontId::proportional(11.5))
                                        .color(ui.visuals().weak_text_color()),
                                    );
                                });

                                ui.add_space(SPACE_SM);

                                // AI Access (nexus --mcp)
                                settings_group_card(ui, |ui| {
                                    let (ai_lbl, ai_col) = if sensor_ai.ai_mcp_enabled {
                                        ("Enabled", hig_green(ui))
                                    } else {
                                        ("Off", hig_gray(ui))
                                    };
                                    settings_group_header(
                                        ui,
                                        SettingsIcon::Sparkles,
                                        "AI Access",
                                        "Local stdio Model Context Protocol server (nexus --mcp)",
                                        accent,
                                        |ui| {
                                            hig_status_pill(ui, ai_lbl, ai_col);
                                        },
                                    );
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.ai_mcp");
                                    settings_item_row(
                                        ui,
                                        Some(SettingsIcon::Sparkles),
                                        "Enable Local AI Access (MCP)",
                                        Some("Expose read-only telemetry tools over local stdio MCP without network listeners."),
                                        hl,
                                        scr,
                                        accent,
                                        |ui| {
                                            if liquid_toggle(
                                                ui,
                                                &mut sensor_ai.ai_mcp_enabled,
                                                is_glass,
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
                                        let exe_path = resolve_nexus_mcp_executable_for(
                                            sensor_ai.screenshot_redact,
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!("Resolved Binary: {exe_path}"))
                                                .font(FontId::monospace(11.5)),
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
                                            *status_out =
                                                "Copied MCP JSON config to clipboard.".to_string();
                                        }
                                    }
                                });

                                ui.add_space(SPACE_SM);

                                settings_group_card(ui, |ui| {
                                    let (hl, scr) = consume_row_highlight(&ctx, "rem.updates");
                                    if scr {
                                        ui.scroll_to_cursor(Some(egui::Align::Center));
                                    }
                                    let _ = hl;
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
                        }
                        ui.add_space(12.0);
                    });
            },
        );
    });

    ctx.data_mut(|d| {
        d.insert_temp(search_id, search_query);
        d.insert_temp(studio_open_id, studio_open);
    });

    dirty
}

pub fn draw_disk_top_entries_list(
    ui: &mut egui::Ui,
    empty_msg: &str,
    scroll_id: &str,
    max_height: f32,
    entries: &[nexus_disk::DiskNodeSummary],
    limit: usize,
    accent: Color32,
) {
    if entries.is_empty() {
        ui.label(RichText::new(empty_msg).color(ui.visuals().weak_text_color()));
    } else {
        let row_w = (ui.available_width() - 12.0).max(80.0);
        let row_h = (ui.text_style_height(&egui::TextStyle::Body) + 4.0).max(20.0);
        let gap = ui.spacing().item_spacing.y;
        let row_pitch = (row_h + gap).max(1.0);
        let visible_rows = ((max_height + gap) / row_pitch).floor().max(1.0);
        let snapped_max_height = visible_rows * row_h + (visible_rows - 1.0) * gap;
        egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink([false, true])
            .max_height(snapped_max_height)
            .show(ui, |ui| {
                for entry in entries.iter().take(limit) {
                    ui.allocate_ui(Vec2::new(row_w, row_h), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:>9}", format_bytes(entry.size)))
                                    .monospace()
                                    .color(accent),
                            );
                            ui.add(egui::Label::new(entry.full_path.as_str()).truncate())
                                .on_hover_text(entry.full_path.as_str());
                        });
                    });
                }
            });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_disk_space_extra_tabs(
    ui: &mut egui::Ui,
    tab: DiskSubTab,
    disk_report: &Arc<DiskScanReport>,
    treemap_rects: &mut Vec<TreemapRect>,
    treemap_last_size: &mut Option<Vec2>,
    duplicate_groups: &Arc<Mutex<Vec<DuplicateGroup>>>,
    dup_scanning: &mut bool,
    disk_store: &mut DiskSnapshotStore,
    disk_snapshots: &mut Vec<DiskSnapshotInfo>,
    selected_diff: &mut Option<DiskSnapshotDiff>,
    volumes: &[VolumeSpaceSummary],
    accent: Color32,
) {
    match tab {
        DiskSubTab::Visualizer => {
            ui.add_space(SPACE_SM);
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::CollapsingHeader::new(
                    RichText::new(format!(
                        "Largest Files ({})",
                        disk_report.largest_files.len().min(10)
                    ))
                    .strong(),
                )
                .id_salt("disk_largest_files_footer")
                .default_open(false)
                .show(ui, |ui| {
                    draw_disk_top_entries_list(
                        ui,
                        "Scan a directory to list largest files.",
                        "disk_largest_files_scroll",
                        200.0,
                        &disk_report.largest_files,
                        10,
                        accent,
                    );
                });
            });
        }
        DiskSubTab::Treemap => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Storage Treemap",
                    "Proportional squarified map of folders and files colored by content category.",
                    accent,
                );
                let avail = Vec2::new(ui.available_width().max(240.0), 310.0);
                let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::hover());
                let dims_changed = treemap_last_size.is_some_and(|prev| {
                    (prev.x - rect.width()).abs() > 2.0 || (prev.y - rect.height()).abs() > 2.0
                });
                if dims_changed {
                    treemap_rects.clear();
                }
                if treemap_rects.is_empty() && !disk_report.root_node.children.is_empty() {
                    *treemap_rects = compute_squarified_treemap(
                        &disk_report.root_node.children,
                        RectBounds {
                            x: 0.0,
                            y: 0.0,
                            width: rect.width(),
                            height: rect.height(),
                        },
                    );
                    *treemap_last_size = Some(rect.size());
                }
                let painter = ui.painter_at(rect);
                let map_bg = if ui.visuals().dark_mode {
                    Color32::from_rgb(10, 14, 20)
                } else {
                    Color32::from_rgb(236, 240, 246)
                };
                painter.rect_filled(rect, CornerRadius::same(6), map_bg);
                if treemap_rects.is_empty() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Scan a directory to generate a storage treemap.",
                        FontId::proportional(TEXT_BODY),
                        ui.visuals().weak_text_color(),
                    );
                }
                let hover_pos = resp.hover_pos();
                let mut hovered_info: Option<String> = None;

                for tr in treemap_rects.iter() {
                    let r = Rect::from_min_size(
                        Pos2::new(rect.min.x + tr.x, rect.min.y + tr.y),
                        Vec2::new((tr.width - 1.0).max(1.0), (tr.height - 1.0).max(1.0)),
                    );
                    let col = srgb_to_color32(tr.category.default_color_srgb());
                    let fill = Color32::from_rgba_unmultiplied(
                        col.r(),
                        col.g(),
                        col.b(),
                        if tr.is_dir { 125 } else { 190 },
                    );
                    painter.rect_filled(r, CornerRadius::same(2), fill);
                    painter.rect_stroke(
                        r,
                        CornerRadius::same(2),
                        Stroke::new(0.8, map_bg),
                        StrokeKind::Inside,
                    );
                    if r.width() > 74.0 && r.height() > 21.0 {
                        ui.painter_at(r.shrink(2.0)).text(
                            r.min + Vec2::new(4.0, 3.0),
                            egui::Align2::LEFT_TOP,
                            tr.name.as_str(),
                            FontId::proportional(11.5),
                            Color32::WHITE,
                        );
                    }
                    if let Some(hp) = hover_pos
                        && r.contains(hp)
                    {
                        hovered_info = Some(format!(
                            "{} ({}) [{}]",
                            tr.full_path,
                            format_bytes(tr.size),
                            tr.category.label()
                        ));
                    }
                }
                if let Some(tip) = hovered_info {
                    ui.add_space(SPACE_XS);
                    ui.label(RichText::new(tip).color(accent));
                }
            });
        }
        DiskSubTab::Duplicates => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Duplicate File Finder",
                    "Runs a two-pass size and SHA-256 content check to locate exact duplicate files.",
                    accent,
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Run 2-Pass SHA-256 Duplicate Scan").clicked() && !*dup_scanning {
                        *dup_scanning = true;
                        let report_arc = Arc::clone(disk_report);
                        let slot = Arc::clone(duplicate_groups);
                        std::thread::spawn(move || {
                            let res = find_duplicates(&report_arc.root_node);
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = res;
                        });
                    }
                    let groups_count = duplicate_groups
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .len();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if *dup_scanning {
                            hig_status_pill(ui, "Hashing...", hig_blue(ui));
                        } else {
                            hig_status_pill(
                                ui,
                                &format!("{groups_count} groups"),
                                if groups_count == 0 {
                                    hig_gray(ui)
                                } else {
                                    accent
                                },
                            );
                        }
                    });
                });
                let groups = duplicate_groups.lock().unwrap_or_else(|e| e.into_inner());
                if *dup_scanning && !groups.is_empty() {
                    *dup_scanning = false;
                }
                ui.add_space(SPACE_SM);
                if groups.is_empty() {
                    let msg = if *dup_scanning {
                        "Hashing candidate files with SHA-256..."
                    } else {
                        "No duplicate groups listed yet. Run a 2-pass SHA-256 scan to check scanned files."
                    };
                    ui.label(RichText::new(msg).color(ui.visuals().weak_text_color()));
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("dup_groups_scroll")
                        .auto_shrink([false, true])
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for g in groups.iter().take(40) {
                                hig_card(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new(format!(
                                            "SHA256 {}.. · Size {} · Wasted {} ({} copies)",
                                            &g.hash_hex[..12.min(g.hash_hex.len())],
                                            format_bytes(g.file_size),
                                            format_bytes(g.wasted_bytes),
                                            g.paths.len()
                                        ))
                                        .strong(),
                                    );
                                    for p in &g.paths {
                                        ui.label(
                                            RichText::new(p.as_str())
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                    }
                                });
                                ui.add_space(SPACE_XS);
                            }
                        });
                }
            });
        }
        DiskSubTab::Snapshots => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Saved Disk Snapshots & Growth Diff",
                    "Save point-in-time directory trees to SQLite and compare disk usage changes.",
                    accent,
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save Disk Snapshot to SQLite").clicked() {
                        let _ = disk_store.save_disk_snapshot(disk_report, Some("GUI Disk Scan"));
                        *disk_snapshots = disk_store.list_disk_snapshots(None).unwrap_or_default();
                    }
                    if disk_snapshots.len() >= 2 && ui.button("Diff Latest 2 Snapshots").clicked() {
                        let base = disk_snapshots[1].id;
                        let targ = disk_snapshots[0].id;
                        *selected_diff = disk_store.diff_disk_snapshots(base, targ).ok();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        hig_status_pill(
                            ui,
                            &format!("{} saved", disk_snapshots.len()),
                            if disk_snapshots.is_empty() {
                                hig_gray(ui)
                            } else {
                                accent
                            },
                        );
                    });
                });
                ui.add_space(SPACE_SM);
                if disk_snapshots.is_empty() {
                    ui.label(
                        RichText::new(
                            "No saved snapshots yet. Save a snapshot to track storage growth over time.",
                        )
                        .color(ui.visuals().weak_text_color()),
                    );
                } else {
                    egui::ScrollArea::both()
                        .id_salt("disk_snapshots_scroll")
                        .auto_shrink([false, true])
                        .max_height(220.0)
                        .show(ui, |ui| {
                            egui::Grid::new("disk_snapshots_grid")
                                .num_columns(5)
                                .striped(true)
                                .spacing([12.0, 5.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("ID").strong());
                                    ui.label(RichText::new("Label").strong());
                                    ui.label(RichText::new("Root Path").strong());
                                    ui.label(RichText::new("Size").strong());
                                    ui.label(RichText::new("Files").strong());
                                    ui.end_row();
                                    for snap in disk_snapshots.iter().take(16) {
                                        ui.label(format!("#{}", snap.id));
                                        ui.label(snap.label.as_str());
                                        ui.label(snap.root_path.as_str());
                                        ui.label(format_bytes(snap.total_bytes));
                                        ui.label(snap.total_files.to_string());
                                        ui.end_row();
                                    }
                                });
                        });
                }
                if let Some(diff) = selected_diff {
                    ui.add_space(SPACE_XS);
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "Diff #{} to #{}: deltaBytes={:+} bytes, deltaFiles={:+}, Added={}, Removed={}, Grown={}",
                            diff.baseline_id,
                            diff.target_id,
                            diff.total_delta_bytes,
                            diff.total_delta_files,
                            diff.added_paths.len(),
                            diff.removed_paths.len(),
                            diff.grown_paths.len()
                        ))
                        .color(accent),
                    );
                }
            });
        }
        DiskSubTab::Volumes => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Physical & Mounted Volumes",
                    if HostPlatform::current().is_macos() {
                        "Capacity, filesystem type, and available space across mounted APFS and external volumes."
                    } else {
                        "Capacity, filesystem type, and available space across mounted storage volumes."
                    },
                    accent,
                );
                if volumes.is_empty() {
                    ui.label(
                        RichText::new("No mounted volumes detected.")
                            .color(ui.visuals().weak_text_color()),
                    );
                } else {
                    egui::ScrollArea::both()
                        .id_salt("disk_volumes_scroll")
                        .auto_shrink([false, true])
                        .max_height(240.0)
                        .show(ui, |ui| {
                            egui::Grid::new("volumes_grid")
                                .num_columns(6)
                                .striped(true)
                                .spacing([14.0, 6.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Mount Point").strong());
                                    ui.label(RichText::new("Filesystem").strong());
                                    ui.label(RichText::new("Total").strong());
                                    ui.label(RichText::new("Used").strong());
                                    ui.label(RichText::new("Available").strong());
                                    ui.label(RichText::new("Used %").strong());
                                    ui.end_row();

                                    for v in volumes {
                                        ui.label(v.mount_point.as_str());
                                        ui.label(v.filesystem.as_str());
                                        ui.label(format_metric_bytes(&v.total_bytes));
                                        ui.label(format_metric_bytes(&v.used_bytes));
                                        ui.label(format_metric_bytes(&v.available_bytes));
                                        ui.label(v.used_percent.format_with_unit(1, "%"));
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        }
    }
}

/// True when a meter's title and readout do not fit side by side (with a small gap) in `avail`.
pub fn vfd_header_stacked(avail: f32, title_w: f32, readout_w: f32) -> bool {
    title_w + readout_w + 8.0 > avail
}

/// Meters per line for a VFD strip: the most that each keep `min_w`, at least one.
pub fn vfd_strip_per_row(avail: f32, n: usize, spacing: f32, min_w: f32) -> usize {
    (1..=n.max(1))
        .rev()
        .find(|&k| (avail - spacing * (k as f32 - 1.0)) / (k as f32) >= min_w)
        .unwrap_or(1)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_single_vfd_bar(
    ui: &mut egui::Ui,
    title: &str,
    readout: &str,
    level: f64,
    positional: bool,
    accent: Color32,
    theme: &ThemeEngine,
) {
    let _ = draw_single_vfd_bar_inner(
        ui, title, readout, level, positional, accent, theme, false, None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_clickable_vfd_bar(
    ui: &mut egui::Ui,
    title: &str,
    readout: &str,
    level: f64,
    positional: bool,
    accent: Color32,
    theme: &ThemeEngine,
    hover_hint: &str,
) -> egui::Response {
    draw_single_vfd_bar_inner(
        ui,
        title,
        readout,
        level,
        positional,
        accent,
        theme,
        true,
        Some(hover_hint),
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_modern_live_meter_inner(
    ui: &mut egui::Ui,
    title: &str,
    readout: &str,
    level: f64,
    positional: bool,
    accent: Color32,
    compact_clickable: bool,
    hover_hint: Option<&str>,
) -> egui::Response {
    let is_dark = ui.visuals().dark_mode;
    let clamped = level.clamp(0.0, 1.0) as f32;
    let bar_color = if positional {
        if clamped >= 0.82 {
            if is_dark {
                Color32::from_rgb(248, 113, 113)
            } else {
                Color32::from_rgb(220, 38, 38)
            }
        } else if clamped >= 0.60 {
            if is_dark {
                Color32::from_rgb(251, 191, 36)
            } else {
                Color32::from_rgb(217, 119, 6)
            }
        } else {
            accent
        }
    } else {
        accent
    };

    let bg_fill = if is_dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 11)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 10)
    };
    let border_stroke = if is_dark {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24))
    } else {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 24))
    };

    let margin = if compact_clickable {
        egui::Margin::symmetric(10, 7)
    } else {
        egui::Margin::symmetric(12, 9)
    };

    let frame = egui::Frame::new()
        .fill(bg_fill)
        .stroke(border_stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(margin);

    let inner = frame.show(ui, |ui| {
        if compact_clickable {
            ui.set_min_width(ui.available_width());
        }
        let title_font = crate::theme::spacing::font_medium(12.0);
        let readout_font = FontId::monospace(13.5);
        let title_color = ui.visuals().weak_text_color();
        let readout_color = ui.visuals().strong_text_color();

        let measure = |ui: &egui::Ui, text: &str, font: &FontId, col: Color32| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), col)
                .size()
                .x
        };
        let dot_reserve = 12.0;
        let title_w = measure(ui, title, &title_font, title_color) + dot_reserve;
        let readout_w = measure(ui, readout, &readout_font, readout_color);

        let paint_dot = |ui: &mut egui::Ui| {
            let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(6.0, 6.0), egui::Sense::hover());
            let dot_col = if clamped > 0.005 {
                bar_color
            } else {
                Color32::from_rgba_unmultiplied(bar_color.r(), bar_color.g(), bar_color.b(), 96)
            };
            ui.painter().circle_filled(dot_rect.center(), 3.0, dot_col);
        };

        if vfd_header_stacked(ui.available_width(), title_w, readout_w) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                paint_dot(ui);
                ui.add(
                    egui::Label::new(RichText::new(title).font(title_font).color(title_color))
                        .truncate(),
                );
            });
            ui.label(
                RichText::new(readout)
                    .font(readout_font)
                    .color(readout_color),
            );
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                paint_dot(ui);
                ui.label(RichText::new(title).font(title_font).color(title_color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(readout)
                            .font(readout_font)
                            .color(readout_color),
                    );
                });
            });
        }

        ui.add_space(5.0);

        let avail_w = ui.available_width().max(8.0);
        let bar_h = if compact_clickable { 6.0 } else { 7.0 };
        let radius = CornerRadius::same(3);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, bar_h), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let track_col = if is_dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 24)
        };
        painter.rect_filled(rect, radius, track_col);

        if clamped > 0.005 {
            let fill_w = (rect.width() * clamped).clamp(4.0, rect.width());
            let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
            painter.rect_filled(fill_rect, radius, bar_color);
            let sheen_rect = Rect::from_min_size(
                fill_rect.min,
                Vec2::new(fill_rect.width(), (fill_rect.height() * 0.35).max(1.0)),
            );
            painter.rect_filled(
                sheen_rect,
                radius,
                Color32::from_rgba_unmultiplied(255, 255, 255, 42),
            );
        }
        let _ = VfdSegmentedMeterState::compute_geometry(f64::from(avail_w), 8.0, 2.0, 12.0);
    });

    let mut resp = inner.response;
    if compact_clickable {
        resp = resp
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() {
            ui.painter().rect_stroke(
                resp.rect,
                CornerRadius::same(8),
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 170),
                ),
                StrokeKind::Inside,
            );
        }
        if let Some(hint) = hover_hint {
            resp = resp.on_hover_text(hint);
        }
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn draw_single_vfd_bar_inner(
    ui: &mut egui::Ui,
    title: &str,
    readout: &str,
    level: f64,
    positional: bool,
    accent: Color32,
    theme: &ThemeEngine,
    compact_clickable: bool,
    hover_hint: Option<&str>,
) -> egui::Response {
    if theme.instrument_style == nexus_core::InstrumentStyle::Modern {
        return draw_modern_live_meter_inner(
            ui,
            title,
            readout,
            level,
            positional,
            accent,
            compact_clickable,
            hover_hint,
        );
    }
    let mut frame = egui::Frame::group(ui.style());
    if compact_clickable {
        frame = frame.inner_margin(egui::Margin::symmetric(8, 5));
    }
    let inner = frame.show(ui, |ui| {
        if compact_clickable {
            ui.set_min_width(ui.available_width());
        }
        let title_font = FontId::new(11.0, FontFamily::Name("michroma".into()));
        let readout_font = FontId::new(15.0, FontFamily::Name("led".into()));
        let measure = |ui: &egui::Ui, text: &str, font: &FontId| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), accent)
                .size()
                .x
        };
        let title_w = measure(ui, title, &title_font);
        let readout_w = measure(ui, readout, &readout_font);
        if vfd_header_stacked(ui.available_width(), title_w, readout_w) {
            // Too narrow for one line: the title truncates with an ellipsis, the readout sits below.
            ui.add(
                egui::Label::new(RichText::new(title).font(title_font).color(accent)).truncate(),
            );
            ui.label(RichText::new(readout).font(readout_font).color(accent));
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).font(title_font).color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(readout).font(readout_font).color(accent));
                });
            });
        }

        let avail_w = ui.available_width().max(8.0);
        let bar_h = if compact_clickable { 14.0 } else { 18.0 };
        let seg_h = if compact_clickable { 10.0 } else { 12.0 };
        let seg_y_off = (bar_h - seg_h) * 0.5;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, bar_h), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(2), Color32::from_rgb(8, 12, 16));

        let steps = constants::VFD_POSITIONAL_STEPS;
        let gap = 2.0_f32;
        let seg_w = ((rect.width() - gap * ((steps - 1) as f32)) / (steps as f32)).max(2.0);
        let lit_float = (level.clamp(0.0, 1.0) * (steps as f64)) as f32;

        let base_rgb = [
            f32::from(accent.r()) / 255.0,
            f32::from(accent.g()) / 255.0,
            f32::from(accent.b()) / 255.0,
        ];
        let ghost_rgb = vfd_dark_unlit_segment_srgb(base_rgb);

        for i in 0..steps {
            let x0 = rect.min.x + (i as f32) * (seg_w + gap);
            let seg_rect = Rect::from_min_size(
                Pos2::new(x0, rect.min.y + seg_y_off),
                Vec2::new(seg_w, seg_h),
            );
            let lit_rgb = if positional {
                theme.apply_display_saturation(vfd_positional_lit_srgb(i))
            } else {
                base_rgb
            };
            let unlit_rgb = if positional {
                vfd_positional_unlit_srgb(i)
            } else {
                ghost_rgb
            };
            let frac = (lit_float - (i as f32)).clamp(0.0, 1.0);
            let lit = VfdLitAppearance::make(lit_rgb, theme.visual_bloom, theme.visual_bloom_level);

            if frac > 0.02 && theme.visual_bloom && lit.glow_alpha > 0.0 {
                let outer_expand = (1.5 * lit.glow_radius_multiplier * frac).max(0.6);
                let halo_outer = seg_rect.expand(outer_expand);
                let halo_alpha = (lit.glow_alpha * frac * 0.42).clamp(0.0, 1.0);
                painter.rect_filled(
                    halo_outer,
                    CornerRadius::same(2),
                    srgb_rgba_to_color32([
                        lit.glow_rgb[0],
                        lit.glow_rgb[1],
                        lit.glow_rgb[2],
                        halo_alpha,
                    ]),
                );
                let halo_inner = seg_rect.expand(outer_expand * 0.45);
                let inner_alpha = (lit.glow_alpha * frac * 0.65).clamp(0.0, 1.0);
                painter.rect_filled(
                    halo_inner,
                    CornerRadius::same(1),
                    srgb_rgba_to_color32([
                        lit.glow_rgb[0],
                        lit.glow_rgb[1],
                        lit.glow_rgb[2],
                        inner_alpha,
                    ]),
                );
            }

            let col = [
                unlit_rgb[0] + (lit.base_rgb[0] - unlit_rgb[0]) * frac,
                unlit_rgb[1] + (lit.base_rgb[1] - unlit_rgb[1]) * frac,
                unlit_rgb[2] + (lit.base_rgb[2] - unlit_rgb[2]) * frac,
            ];
            painter.rect_filled(seg_rect, CornerRadius::same(1), srgb_to_color32(col));

            if frac > 0.15 {
                let core_rect = seg_rect.shrink2(Vec2::new(0.8, 2.5));
                if core_rect.width() > 0.5 && core_rect.height() > 0.5 {
                    painter.rect_filled(
                        core_rect,
                        CornerRadius::same(1),
                        srgb_rgba_to_color32([
                            lit.inner_core_rgb[0],
                            lit.inner_core_rgb[1],
                            lit.inner_core_rgb[2],
                            (frac * 0.78).clamp(0.0, 1.0),
                        ]),
                    );
                }
                let spec_rect = Rect::from_min_size(
                    seg_rect.min,
                    Vec2::new(seg_rect.width(), (seg_rect.height() * 0.18).max(1.2)),
                );
                painter.rect_filled(
                    spec_rect,
                    CornerRadius::same(1),
                    srgb_rgba_to_color32([
                        lit.specular_rgb[0],
                        lit.specular_rgb[1],
                        lit.specular_rgb[2],
                        (frac * 0.65).clamp(0.0, 1.0),
                    ]),
                );
            }
        }
        let _ = VfdSegmentedMeterState::compute_geometry(f64::from(avail_w), 8.0, 2.0, 12.0);
    });
    let mut resp = inner.response;
    if compact_clickable {
        resp = resp
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.hovered() {
            ui.painter().rect_stroke(
                resp.rect,
                CornerRadius::same(6),
                Stroke::new(1.0, accent),
                StrokeKind::Inside,
            );
        }
        if let Some(hint) = hover_hint {
            resp = resp.on_hover_text(hint);
        }
    }
    resp
}

/// egui temp-data key holding the scroll repaint interval chosen by the event loop.
pub(crate) const SCROLL_REPAINT_INTERVAL_ID: &str = "nexus_scroll_repaint_interval";
/// egui temp-data key holding whether opt-in 60 Hz smooth graph scrolling is enabled.
pub(crate) const SMOOTH_GRAPH_SCROLLING_ID: &str = "nexus_smooth_graph_scrolling";
/// Segments narrower than this many pixels are drawn straight instead of as Bezier curves.
const BEZIER_MIN_SEGMENT_PX: f32 = 4.0;
/// Graphs shorter than this skip the bloom halo (it is not visible at that size).
const BLOOM_MIN_GRAPH_HEIGHT: f32 = 40.0;

thread_local! {
    /// Reused per-frame buffer for raw (pre-decimation) curve points.
    static SCRATCH_POINTS: std::cell::RefCell<Vec<Pos2>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Repaint interval for smooth graph scrolling. `visual_frame_rate` is the gaming-mode
/// throttle setting (0 = no animation; callers idle in that case). Values are clamped to
/// 15..=144 fps; an unfocused window scrolls at half rate.
pub fn scroll_repaint_interval(visual_frame_rate: u32, focused: bool) -> Duration {
    let fps = if visual_frame_rate == 0 {
        60
    } else {
        visual_frame_rate
    }
    .clamp(15, 144);
    let fps = if focused { fps } else { (fps / 2).max(15) };
    Duration::from_secs_f64(1.0 / f64::from(fps))
}

/// Returns the repaint interval for smooth graph scrolling, or `None` when disabled
/// or when gaming-mode throttling pauses visual frame rate (`visual_frame_rate == 0`).
pub fn smooth_scroll_repaint_interval(
    enabled: bool,
    visual_frame_rate: u32,
    focused: bool,
) -> Option<Duration> {
    if !enabled || visual_frame_rate == 0 {
        return None;
    }
    Some(scroll_repaint_interval(visual_frame_rate, focused))
}

/// Bezier substeps for a segment `width_px` wide: about one per 4 px, between 2 and 8.
fn bezier_steps_for_width(width_px: f32) -> usize {
    ((width_px / BEZIER_MIN_SEGMENT_PX).ceil() as usize).clamp(2, 8)
}

/// Min/max decimation per 1-px column: for each run of points that fall into the same
/// pixel column, keeps only the lowest and highest point (in x order), so peaks survive.
/// The first and last input points are always kept. Output size <= 2 * columns + 2.
/// Input must be sorted by x (non-decreasing).
fn decimate_min_max_per_column(input: &[Pos2], out: &mut Vec<Pos2>) {
    out.clear();
    if input.len() <= 2 {
        out.extend_from_slice(input);
        return;
    }
    let last_idx = input.len() - 1;
    out.push(input[0]);
    let mut i = 1;
    while i < last_idx {
        let col = input[i].x.floor();
        let (mut lo, mut hi) = (i, i);
        let mut j = i + 1;
        while j < last_idx && input[j].x.floor() == col {
            if input[j].y < input[lo].y {
                lo = j;
            }
            if input[j].y > input[hi].y {
                hi = j;
            }
            j += 1;
        }
        let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        out.push(input[a]);
        if b != a {
            out.push(input[b]);
        }
        i = j;
    }
    out.push(input[last_idx]);
}

/// Per-graph scroll clock state: maps the egui frame clock onto the sample clock domain.
#[derive(Clone, Copy)]
struct ScrollClock {
    last_newest: f64,
    offset: f64,
    target_offset: f64,
    last_frame: f64,
    last_now: f64,
}

/// Returns the "now" timestamp (in sample-clock seconds) for this frame and whether the
/// graph is still scrolling. When `smooth_scrolling` is false, snaps directly to
/// `newest_t` with `scrolling = false` so graphs redraw only on snapshots and user input.
/// When `smooth_scrolling` is true, the offset between the frame clock and the sample
/// clock is re-anchored when a sample lands and slewed smoothly, so arrivals cause no
/// jump; `now` never moves backwards, and extrapolation stops `2 x interval` (min 3 s)
/// past the newest sample so a paused feed freezes instead of scrolling away.
fn scroll_clock_now(
    key: usize,
    newest_t: f64,
    frame_time: f64,
    interval: f64,
    smooth_scrolling: bool,
) -> (f64, bool) {
    thread_local! {
        static CLOCKS: std::cell::RefCell<std::collections::HashMap<usize, ScrollClock>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    if !newest_t.is_finite() || newest_t <= 0.0 {
        return (newest_t, false);
    }
    CLOCKS.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() > 256 {
            map.clear();
        }
        let fresh = newest_t - frame_time;
        let st = map.entry(key).or_insert(ScrollClock {
            last_newest: newest_t,
            offset: fresh,
            target_offset: fresh,
            last_frame: frame_time,
            last_now: newest_t,
        });
        if !smooth_scrolling {
            st.last_newest = newest_t;
            st.offset = fresh;
            st.target_offset = fresh;
            st.last_frame = frame_time;
            st.last_now = newest_t;
            return (newest_t, false);
        }
        if newest_t != st.last_newest {
            st.target_offset = fresh;
            if (fresh - st.offset).abs() > interval.max(1.0) * 1.5 || newest_t < st.last_newest {
                // Discontinuity (first sample after a gap, reset, clock change): snap.
                st.offset = fresh;
                st.last_now = newest_t;
            }
            st.last_newest = newest_t;
        }
        let dt = (frame_time - st.last_frame).clamp(0.0, 0.25);
        st.last_frame = frame_time;
        st.offset += (st.target_offset - st.offset) * (1.0 - (-dt / 0.35).exp());
        let cap = newest_t + (interval * 2.0).max(3.0);
        let now = (frame_time + st.offset).max(st.last_now).min(cap);
        st.last_now = now;
        (now, (cap - now) > 1e-4)
    })
}

/// Renders one or more `CompressedHistoryGraph` series using actual cubic Bezier control points,
/// gradient `egui::epaint::Mesh` area fills, optional phosphor bloom stroke, optional top legend,
/// 4-band non-linear time compression, and combined multi-series hover scrub tooltip.
#[allow(clippy::too_many_arguments)]
pub fn draw_multi_series_history_canvas(
    ui: &mut egui::Ui,
    title: &str,
    series: &[(&str, Color32, &CompressedHistoryGraph)],
    accent: Color32,
    height: f32,
    show_legend: bool,
    fill_opacity: u8,
    grid_lines: bool,
    smooth_curves: bool,
    visual_bloom: bool,
    bloom_level: u32,
    range_auto_y: bool,
    range_from: f64,
    range_to: f64,
    unit: &str,
) {
    if series.is_empty() {
        draw_multi_series_history_canvas_with_units(
            ui,
            title,
            &[],
            accent,
            height,
            show_legend,
            fill_opacity,
            grid_lines,
            smooth_curves,
            visual_bloom,
            bloom_level,
            range_auto_y,
            range_from,
            range_to,
            unit,
        );
        return;
    }
    if series.len() <= 8 {
        let placeholder = ("", Color32::TRANSPARENT, "", series[0].2);
        let mut buf = [placeholder; 8];
        for (dst, &(lbl, col, graph)) in buf.iter_mut().zip(series.iter()) {
            *dst = (lbl, col, unit, graph);
        }
        draw_multi_series_history_canvas_with_units(
            ui,
            title,
            &buf[..series.len()],
            accent,
            height,
            show_legend,
            fill_opacity,
            grid_lines,
            smooth_curves,
            visual_bloom,
            bloom_level,
            range_auto_y,
            range_from,
            range_to,
            unit,
        );
        return;
    }
    let with_units: Vec<(&str, Color32, &str, &CompressedHistoryGraph)> = series
        .iter()
        .map(|&(lbl, col, graph)| (lbl, col, unit, graph))
        .collect();
    draw_multi_series_history_canvas_with_units(
        ui,
        title,
        &with_units,
        accent,
        height,
        show_legend,
        fill_opacity,
        grid_lines,
        smooth_curves,
        visual_bloom,
        bloom_level,
        range_auto_y,
        range_from,
        range_to,
        unit,
    );
}

/// Renders one or more `CompressedHistoryGraph` series where each series specifies its own
/// legend/tooltip unit while `y_axis_unit` labels the shared Y-axis bounds.
#[allow(clippy::too_many_arguments)]
pub fn draw_multi_series_history_canvas_with_units(
    ui: &mut egui::Ui,
    title: &str,
    series: &[(&str, Color32, &str, &CompressedHistoryGraph)],
    _accent: Color32,
    height: f32,
    show_legend: bool,
    fill_opacity: u8,
    grid_lines: bool,
    smooth_curves: bool,
    visual_bloom: bool,
    bloom_level: u32,
    range_auto_y: bool,
    range_from: f64,
    range_to: f64,
    y_axis_unit: &str,
) {
    if !title.is_empty() {
        ui.label(
            RichText::new(title)
                .font(FontId::proportional(TEXT_SECTION))
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
    }
    if !series.is_empty() && (show_legend || height >= 80.0) {
        // One row of chips that fits the tile width; the series that do not fit (or past
        // LEGEND_MAX) go into a "+N" label that lists them on hover. A first chip wider than
        // the tile truncates. A long legend never runs past the tile edge.
        const LEGEND_MAX: usize = 6;
        let font = FontId::proportional(TEXT_CAPTION);
        let text_col = ui.visuals().text_color();
        let gap = ui.spacing().item_spacing.x;
        let avail = ui.available_width();
        // Stats are computed once per snapshot mutation and cached in `CompressedHistoryGraph`.
        let chip_text = |&(lbl, _col, s_unit, graph): &(
            &str,
            Color32,
            &str,
            &CompressedHistoryGraph,
        )|
         -> String {
            let name = if lbl.is_empty() { "Current" } else { lbl };
            if let Some((cur, avg, peak)) = graph.stats() {
                format!(
                    "{name}: {} (Avg {} · Peak {})",
                    format_chart_value(cur, s_unit, 1),
                    format_chart_value(avg, s_unit, 1),
                    format_chart_value(peak, s_unit, 1),
                )
            } else {
                format!("{name}: No data")
            }
        };
        // Chip width: text + dot (8) + inner gap + margins (2 x 8) + stroke (2).
        let chip_w = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), text_col)
                .size()
                .x
                + 8.0
                + gap
                + 18.0
        };
        let more_w = 36.0;
        let mut shown_chips: Vec<(String, Color32)> = Vec::new();
        let mut used = 0.0_f32;
        for (i, item) in series.iter().enumerate().take(LEGEND_MAX) {
            let text = chip_text(item);
            let w = chip_w(&text) + if i > 0 { gap } else { 0.0 };
            let reserve = if i + 1 < series.len() { more_w } else { 0.0 };
            if i > 0 && used + w + reserve > avail {
                break;
            }
            used += w;
            shown_chips.push((text, item.1));
        }
        let shown = shown_chips.len();
        let chip_max_w = (avail - 30.0 - if series.len() > 1 { more_w } else { 0.0 }).max(40.0);
        ui.horizontal(|ui| {
            for (text, col) in &shown_chips {
                let col = *col;
                let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 28);
                let border = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 96);
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Width is set before the dot is allocated so the truncating
                            // label starts after the dot instead of under it.
                            ui.set_max_width(chip_max_w);
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_r.center(), 3.6, col);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text.as_str())
                                        .font(font.clone())
                                        .color(text_col),
                                )
                                .truncate(),
                            );
                        });
                    });
            }
            let more = series.len().saturating_sub(shown);
            if more > 0 {
                ui.label(
                    RichText::new(format!("+{more}"))
                        .font(font.clone())
                        .color(ui.visuals().weak_text_color()),
                )
                .on_hover_ui(|ui| {
                    for item in &series[shown..] {
                        ui.label(chip_text(item));
                    }
                });
            }
        });
        ui.add_space(4.0);
    }

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(120.0), height),
        egui::Sense::hover(),
    );
    let top_pad = if height >= 72.0 { 14.0 } else { 4.0 };
    let bot_pad = if height >= 72.0 { 14.0 } else { 4.0 };
    let plot_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 2.0, rect.min.y + top_pad),
        Pos2::new(
            (rect.max.x - 2.0).max(rect.min.x + 12.0),
            (rect.max.y - bot_pad).max(rect.min.y + top_pad + 8.0),
        ),
    );
    let painter = ui.painter_at(rect);
    let dark = ui.visuals().dark_mode;
    let kde = kde_scheme_of(ui.ctx());
    let canvas_bg = kde
        .map(|s| rgb8(s.view.background_normal))
        .unwrap_or(if dark {
            Color32::from_rgb(10, 14, 20)
        } else {
            Color32::from_rgb(244, 247, 252)
        });
    let canvas_border = kde.map(|s| rgb8(s.separator(0.2))).unwrap_or(if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 26)
    });
    let grid_col = kde.map(|s| rgb8(s.separator(0.2))).unwrap_or(if dark {
        Color32::from_rgba_unmultiplied(148, 163, 184, 30)
    } else {
        Color32::from_rgba_unmultiplied(100, 116, 139, 36)
    });
    painter.rect_filled(rect, CornerRadius::same(6), canvas_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, canvas_border),
        StrokeKind::Inside,
    );

    if grid_lines {
        let grid_stroke = Stroke::new(1.0, grid_col);
        for band in 1..4 {
            let frac = band as f32 * 0.25;
            let x = plot_rect.min.x + plot_rect.width() * frac;
            painter.line_segment(
                [Pos2::new(x, plot_rect.min.y), Pos2::new(x, plot_rect.max.y)],
                grid_stroke,
            );
            let y = plot_rect.min.y + plot_rect.height() * frac;
            painter.line_segment(
                [Pos2::new(plot_rect.min.x, y), Pos2::new(plot_rect.max.x, y)],
                grid_stroke,
            );
        }
    }

    let newest_t = series
        .iter()
        .filter_map(|(_, _, _, g)| g.samples.back().map(|s| s.sampled_at_sec))
        .fold(0.0_f64, f64::max);
    let oldest_t = series
        .iter()
        .filter_map(|(_, _, _, g)| g.samples.front().map(|s| s.sampled_at_sec))
        .fold(newest_t, f64::min);
    // Smooth time-based scrolling: when opt-in `SMOOTH_GRAPH_SCROLLING_ID` is enabled, x comes
    // from age relative to the frame clock so the curve slides every frame instead of stepping
    // per sample. Off by default to keep idle CPU near zero.
    let smooth_scrolling = ui.ctx().data(|d| {
        d.get_temp::<bool>(egui::Id::unique(SMOOTH_GRAPH_SCROLLING_ID))
            .unwrap_or(false)
    });
    let frame_time = ui.input(|i| i.time);
    let key = series
        .first()
        .map_or(0, |(_, _, _, g)| std::ptr::from_ref(*g) as usize);
    let sample_interval = series
        .first()
        .and_then(|(_, _, _, g)| {
            let n = g.samples.len();
            (n >= 2).then(|| g.samples[n - 1].sampled_at_sec - g.samples[n - 2].sampled_at_sec)
        })
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(1.0);
    let (now_t, scrolling) =
        scroll_clock_now(key, newest_t, frame_time, sample_interval, smooth_scrolling);
    let window_sec = (now_t - oldest_t).max(1.0);
    let age_mapper = AgeToXMapper::new(window_sec, 15.0);

    let all_percent = y_axis_unit == "%"
        && !series.is_empty()
        && series.iter().all(|(_, _, s_unit, _)| *s_unit == "%");
    let (y_floor, y_ceiling) = if !range_auto_y && range_to > range_from {
        (range_from, range_to)
    } else if all_percent {
        let max_sample_val = series
            .iter()
            .filter_map(|(_, _, _, g)| g.stats().map(|(_, _, peak)| peak))
            .fold(100.0_f64, f64::max);
        let ceil = if max_sample_val > 100.5 {
            (max_sample_val * 1.15).max(100.0)
        } else {
            100.0
        };
        (0.0, ceil)
    } else {
        let max_sample_val = series
            .iter()
            .filter_map(|(_, _, _, g)| g.stats().map(|(_, _, peak)| peak))
            .fold(1.0_f64, f64::max);
        let ceil = (max_sample_val * 1.20).max(1.0);
        (0.0, ceil)
    };
    let y_span = (y_ceiling - y_floor).max(1e-6);

    let map_pt = |t_sec: f64, val: f64| -> Pos2 {
        let age = (now_t - t_sec).max(0.0);
        let nx = age_mapper.map(age) as f32;
        let ny = ((val - y_floor) / y_span).clamp(0.0, 1.0) as f32;
        Pos2::new(
            plot_rect.min.x + nx * plot_rect.width(),
            plot_rect.max.y - ny * plot_rect.height(),
        )
    };

    for &(_, col, _, graph) in series {
        let subpaths = graph.curve_subpaths();
        let top_fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), fill_opacity);
        let bot_fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 4);
        let stroke = Stroke::new(1.8, col);
        let latest_val = graph.stats().map(|(cur, _, _)| cur);

        if subpaths.is_empty() || (newest_t - oldest_t) < 0.05 {
            if let Some(val) = latest_val {
                let ny = ((val - y_floor) / y_span).clamp(0.0, 1.0) as f32;
                let y = plot_rect.max.y - ny * plot_rect.height();
                let p0 = Pos2::new(plot_rect.min.x, y);
                let p1 = Pos2::new(plot_rect.max.x, y);
                let pts = vec![p0, p1];
                if fill_opacity > 0 {
                    let mut mesh = egui::Mesh::default();
                    mesh.colored_vertex(p0, top_fill);
                    mesh.colored_vertex(Pos2::new(p0.x, plot_rect.max.y), bot_fill);
                    mesh.colored_vertex(p1, top_fill);
                    mesh.colored_vertex(Pos2::new(p1.x, plot_rect.max.y), bot_fill);
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(1, 3, 2);
                    painter.add(egui::Shape::mesh(mesh));
                }
                if visual_bloom {
                    let bloom_w = 3.4 + (bloom_level.clamp(1, 11) as f32) * 0.25;
                    let bloom_c = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 46);
                    painter.add(egui::Shape::line(
                        pts.clone(),
                        Stroke::new(bloom_w, bloom_c),
                    ));
                }
                painter.add(egui::Shape::line(pts, stroke));
            }
            continue;
        }

        let mut latest_drawn_pt: Option<Pos2> = None;
        for segs in subpaths {
            let mut raw = SCRATCH_POINTS.with(|c| std::mem::take(&mut *c.borrow_mut()));
            raw.clear();
            let points = &mut raw;
            for (idx, seg) in segs.iter().enumerate() {
                let p0 = map_pt(seg.p0[0], seg.p0[1]);
                let p1 = map_pt(seg.p1[0], seg.p1[1]);
                let seg_w = (p1.x - p0.x).abs();
                if seg.is_straight || !smooth_curves || seg_w <= BEZIER_MIN_SEGMENT_PX {
                    if idx == 0 {
                        points.push(p0);
                    }
                    points.push(p1);
                } else {
                    let steps = bezier_steps_for_width(seg_w);
                    let start_k = usize::from(idx != 0);
                    for k in start_k..=steps {
                        let u = (k as f64) / (steps as f64);
                        let inv = 1.0 - u;
                        let w0 = inv * inv * inv;
                        let w1 = 3.0 * inv * inv * u;
                        let w2 = 3.0 * inv * u * u;
                        let w3 = u * u * u;
                        let tx = w0 * seg.p0[0] + w1 * seg.c1[0] + w2 * seg.c2[0] + w3 * seg.p1[0];
                        let vy = w0 * seg.p0[1] + w1 * seg.c1[1] + w2 * seg.c2[1] + w3 * seg.p1[1];
                        let mut pt = map_pt(tx, vy);
                        if let Some(prev) = points.last()
                            && pt.x < prev.x
                        {
                            pt.x = prev.x;
                        }
                        points.push(pt);
                    }
                }
            }
            let mut points: Vec<Pos2> =
                Vec::with_capacity(raw.len().min((plot_rect.width().max(1.0) as usize) * 2 + 4));
            decimate_min_max_per_column(&raw, &mut points);
            SCRATCH_POINTS.with(|c| *c.borrow_mut() = raw);
            if points.len() >= 2 {
                latest_drawn_pt = points.last().copied();
                if fill_opacity > 0 {
                    let mut mesh = egui::Mesh::default();
                    for p in &points {
                        mesh.colored_vertex(*p, top_fill);
                        mesh.colored_vertex(Pos2::new(p.x, plot_rect.max.y), bot_fill);
                    }
                    for i in 0..(points.len() - 1) {
                        let v = (i * 2) as u32;
                        mesh.add_triangle(v, v + 1, v + 2);
                        mesh.add_triangle(v + 1, v + 3, v + 2);
                    }
                    painter.add(egui::Shape::mesh(mesh));
                }

                if visual_bloom && plot_rect.height() >= BLOOM_MIN_GRAPH_HEIGHT {
                    // A wide soft halo hides sub-pixel detail: draw it from every other
                    // point (endpoints kept), halving its tessellation cost.
                    let bloom_w = 3.4 + (bloom_level.clamp(1, 11) as f32) * 0.25;
                    let bloom_c = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 46);
                    let mut half: Vec<Pos2> = points.iter().step_by(2).copied().collect();
                    if points.len().is_multiple_of(2)
                        && let Some(last) = points.last()
                    {
                        half.push(*last);
                    }
                    painter.add(egui::Shape::line(half, Stroke::new(bloom_w, bloom_c)));
                }
                painter.add(egui::Shape::line(points, stroke));
            }
        }
        if let Some(last_pt) = latest_drawn_pt {
            // Extend the last value to "now" (right edge) so the newest segment never leaves
            // a gap while the curve slides between samples.
            if last_pt.x < plot_rect.max.x - 0.5 {
                let edge = Pos2::new(plot_rect.max.x, last_pt.y);
                if fill_opacity > 0 {
                    let mut mesh = egui::Mesh::default();
                    mesh.colored_vertex(last_pt, top_fill);
                    mesh.colored_vertex(Pos2::new(last_pt.x, plot_rect.max.y), bot_fill);
                    mesh.colored_vertex(edge, top_fill);
                    mesh.colored_vertex(Pos2::new(edge.x, plot_rect.max.y), bot_fill);
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(1, 3, 2);
                    painter.add(egui::Shape::mesh(mesh));
                }
                painter.line_segment([last_pt, edge], stroke);
            }
        }
    }

    // Paint Y-axis labels AFTER series curves/fills inside the top/bottom padding bands so
    // `"0%"` never collides with plot lines.
    if height >= 72.0 {
        let axis_col = if dark {
            Color32::from_rgba_unmultiplied(214, 224, 238, 210)
        } else {
            Color32::from_rgba_unmultiplied(51, 65, 85, 220)
        };
        painter.text(
            rect.min + Vec2::new(6.0, 2.0),
            egui::Align2::LEFT_TOP,
            format_chart_value(y_ceiling, y_axis_unit, 0),
            FontId::proportional(TEXT_CAPTION),
            axis_col,
        );
        painter.text(
            Pos2::new(rect.min.x + 6.0, rect.max.y - 2.0),
            egui::Align2::LEFT_BOTTOM,
            format_chart_value(y_floor, y_axis_unit, 0),
            FontId::proportional(TEXT_CAPTION),
            axis_col,
        );
    }

    // Continuous repaint only when opt-in smooth scrolling is enabled, this graph is on
    // screen, and the clock is advancing. Hidden tabs never call this drawer;
    // minimized/occluded windows are idled by the loop.
    if smooth_scrolling && scrolling && ui.is_rect_visible(rect) {
        let interval = ui
            .ctx()
            .data(|d| d.get_temp::<Duration>(egui::Id::unique(SCROLL_REPAINT_INTERVAL_ID)))
            .unwrap_or_else(|| scroll_repaint_interval(60, true));
        ui.ctx().request_repaint_after(interval);
    }

    // Combined multi-series hover scrub crosshair + dots + tooltip
    if let Some(hover) = resp.hover_pos()
        && rect.contains(hover)
    {
        let mut tip_lines = Vec::new();
        let mut scrub_x: Option<f32> = None;
        let mut scrub_age = 0.0_f64;

        for &(lbl, col, s_unit, graph) in series {
            let mut best: Option<(f32, Pos2, f64, f64)> = None;
            for s in &graph.samples {
                if let Some(v) = s.value {
                    let p = map_pt(s.sampled_at_sec, v);
                    let dx = (p.x - hover.x).abs();
                    let age = (now_t - s.sampled_at_sec).max(0.0);
                    if best.is_none_or(|(bd, ..)| dx < bd) {
                        best = Some((dx, p, v, age));
                    }
                }
            }
            if let Some((_, pt, val, age)) = best {
                if scrub_x.is_none() {
                    scrub_x = Some(pt.x);
                    scrub_age = age;
                }
                painter.circle_filled(pt, 3.8, col);
                painter.circle_stroke(pt, 5.0, Stroke::new(1.1, Color32::WHITE));
                let name = if lbl.is_empty() { "Sample" } else { lbl };
                tip_lines.push(format!("{name}: {}", format_chart_value(val, s_unit, 1)));
            }
        }

        if let Some(sx) = scrub_x {
            let cross = Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 240, 255, 110));
            painter.line_segment(
                [
                    Pos2::new(sx, plot_rect.min.y),
                    Pos2::new(sx, plot_rect.max.y),
                ],
                cross,
            );
            tip_lines.push(format!("({scrub_age:.1}s ago)"));
            resp.on_hover_text(tip_lines.join(" | "));
        }
    }
}

/// Renders a single `CompressedHistoryGraph` delegating to `draw_multi_series_history_canvas`.
#[allow(clippy::too_many_arguments)]
pub fn draw_compressed_history_canvas(
    ui: &mut egui::Ui,
    title: &str,
    graph: &CompressedHistoryGraph,
    accent: Color32,
    height: f32,
    smooth_curves: bool,
    visual_bloom: bool,
    bloom_level: u32,
) {
    let label = if title.is_empty() { "Sample" } else { title };
    let unit = if title.contains('%') { "%" } else { "" };
    draw_multi_series_history_canvas(
        ui,
        title,
        &[(label, accent, graph)],
        accent,
        height,
        true,
        64,
        true,
        smooth_curves,
        visual_bloom,
        bloom_level,
        true,
        0.0,
        100.0,
        unit,
    );
}

pub fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// A chart value with its unit. `B/s` reads as KiB/s, MiB/s, GiB/s through `format_bytes`.
pub fn format_chart_value(v: f64, unit: &str, decimals: usize) -> String {
    if unit == "B/s" {
        format!("{}/s", format_bytes(v.max(0.0) as u64))
    } else {
        format!("{v:.decimals$}{unit}")
    }
}

pub fn format_metric_bytes(m: &Metric<f64>) -> String {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => format_bytes(value as u64),
        _ => m.format_with_unit(1, "B"),
    }
}

pub fn srgb_to_color32(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0) as u8,
    )
}

pub fn srgb_rgba_to_color32(rgba: [f32; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (rgba[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[3].clamp(0.0, 1.0) * 255.0) as u8,
    )
}

pub fn metric_mib(m: &Metric<f64>) -> f64 {
    match m.reading {
        MetricReading::Measured { value, .. } => value / (1024.0 * 1024.0),
        _ => 0.0,
    }
}

/// Floating column catalog (UX plan step 7a): one checkbox per catalog column.
/// Returns true when the layout changed.
pub fn draw_column_catalog_window(
    ctx: &egui::Context,
    open: &mut bool,
    columns: &mut [TableColumnConfig],
) -> bool {
    use crate::table_header::{can_hide, column_catalog, set_column_visible};
    let mut dirty = false;
    let style = ctx.global_style();
    let solid = egui::Frame::window(&style).fill(style.visuals.panel_fill.to_opaque());
    egui::Window::new("Column catalog")
        .frame(solid)
        .anchor(egui::Align2::RIGHT_TOP, [-SPACE_LG, 96.0])
        .open(open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.label(
                RichText::new("Choose which columns the table shows.")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(SPACE_SM);
            let ids: Vec<(CompactString, CompactString)> = columns
                .iter()
                .map(|c| (c.id.clone(), c.label.clone()))
                .collect();
            for (id, label) in ids {
                let mut visible = columns
                    .iter()
                    .any(|c| c.id == id && c.style != ColumnDisplayStyle::Hidden);
                let locked = visible && !can_hide(columns, id.as_str());
                if ui
                    .add_enabled(!locked, egui::Checkbox::new(&mut visible, label.as_str()))
                    .changed()
                    && set_column_visible(columns, id.as_str(), visible)
                {
                    dirty = true;
                }
            }
            ui.add_space(SPACE_SM);
            if ui.button("Restore default columns").clicked() {
                for c in column_catalog() {
                    let want = c.style != ColumnDisplayStyle::Hidden;
                    if set_column_visible(columns, c.id.as_str(), want) {
                        dirty = true;
                    }
                }
            }
        });
    dirty
}

/// UI actions emitted by `draw_file_lock_finder_modal` for the host shell to execute on worker threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileLockModalAction {
    PickFile,
    PickFolder,
    Recheck,
    Terminate { pid: u32, key: ProcessKey },
}

/// Pure UI and async-channel state for the File Lock Finder modal.
#[derive(Default)]
pub struct FileLockFinderState {
    pub open: bool,
    pub target_paths: Vec<PathBuf>,
    pub scanning: bool,
    pub report: Option<FileLockReport>,
    pub scan_rx: Option<std::sync::mpsc::Receiver<FileLockReport>>,
    pub picker_rx: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    pub terminate_rx: Option<std::sync::mpsc::Receiver<(u32, Result<ActionReceipt, ActionError>)>>,
    pub terminating_pid: Option<u32>,
    pub entry_feedback: HashMap<u32, (bool, String)>,
}

impl FileLockFinderState {
    pub fn open_dialog(&mut self) {
        self.open = true;
    }

    pub fn close_dialog(&mut self) {
        self.open = false;
    }

    pub fn begin_scan(&mut self, paths: Vec<PathBuf>) {
        self.open = true;
        self.target_paths = paths;
        self.scanning = !self.target_paths.is_empty();
        self.report = None;
        self.scan_rx = None;
        self.entry_feedback.clear();
        self.terminating_pid = None;
    }

    pub fn apply_report(&mut self, report: FileLockReport) {
        self.scanning = false;
        self.scan_rx = None;
        self.report = Some(report);
    }

    pub fn apply_terminate_result(&mut self, pid: u32, result: Result<ActionReceipt, ActionError>) {
        if self.terminating_pid == Some(pid) {
            self.terminating_pid = None;
        }
        let feedback = match result {
            Ok(receipt) => (
                true,
                format!(
                    "{} (PID {}): {} - {}. Click Recheck to confirm release.",
                    receipt.process_name, receipt.pid, receipt.action, receipt.detail
                ),
            ),
            Err(ActionError::Refused { pid, reason }) => {
                (false, format!("Refused (PID {pid}): {reason}"))
            }
            Err(err) => (false, crate::confirm::describe_error(&err)),
        };
        self.entry_feedback.insert(pid, feedback);
    }

    pub fn clear(&mut self) {
        self.target_paths.clear();
        self.scanning = false;
        self.report = None;
        self.scan_rx = None;
        self.terminating_pid = None;
        self.terminate_rx = None;
        self.entry_feedback.clear();
    }

    /// Drains non-blocking worker channels for scan reports and process termination results.
    /// Returns a newly picked path if a file/folder picker just completed.
    pub fn poll_channels(&mut self) -> Option<PathBuf> {
        let mut picked_path = None;
        if let Some(rx) = &self.picker_rx {
            match rx.try_recv() {
                Ok(opt_path) => {
                    self.picker_rx = None;
                    picked_path = opt_path;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.picker_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.scan_rx {
            match rx.try_recv() {
                Ok(report) => self.apply_report(report),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.scanning = false;
                    self.scan_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.terminate_rx {
            match rx.try_recv() {
                Ok((pid, res)) => {
                    self.terminate_rx = None;
                    self.apply_terminate_result(pid, res);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.terminating_pid = None;
                    self.terminate_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        picked_path
    }
}

/// Draws the File Lock Finder modal window and returns any requested async actions.
pub fn draw_file_lock_finder_modal(
    ctx: &egui::Context,
    state: &mut FileLockFinderState,
    accent: Color32,
) -> Vec<FileLockModalAction> {
    let mut actions = Vec::new();
    if !state.open {
        return actions;
    }

    let mut open = state.open;
    let mut close_clicked = false;
    let style = ctx.global_style();
    let solid = egui::Frame::window(&style).fill(style.visuals.panel_fill.to_opaque());
    egui::Window::new("File Lock Finder")
        .frame(solid)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([680.0, 480.0])
        .min_width(500.0)
        .min_height(340.0)
        .show(ctx, |ui| {
            let picker_open = state.picker_rx.is_some();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!picker_open, egui::Button::new("Pick File..."))
                    .clicked()
                {
                    actions.push(FileLockModalAction::PickFile);
                }
                if ui
                    .add_enabled(!picker_open, egui::Button::new("Pick Folder..."))
                    .clicked()
                {
                    actions.push(FileLockModalAction::PickFolder);
                }
                if ui
                    .add_enabled(
                        !state.target_paths.is_empty() && !state.scanning,
                        egui::Button::new("Recheck"),
                    )
                    .clicked()
                {
                    actions.push(FileLockModalAction::Recheck);
                }
                if ui
                    .add_enabled(
                        !state.target_paths.is_empty() || state.report.is_some(),
                        egui::Button::new("Clear"),
                    )
                    .clicked()
                {
                    state.clear();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                });
            });

            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new("Drop any file or folder onto the Nexus window to inspect locking processes.")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
            ui.separator();

            if !state.target_paths.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Target:").strong());
                    for p in state.target_paths.iter().take(4) {
                        hig_status_pill(ui, &p.display().to_string(), accent);
                    }
                    if state.target_paths.len() > 4 {
                        hig_status_pill(
                            ui,
                            &format!("+{} more", state.target_paths.len() - 4),
                            hig_gray(ui),
                        );
                    }
                });
                ui.add_space(SPACE_XS);
            }

            if state.scanning {
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Scanning for locking processes...")
                            .font(FontId::proportional(TEXT_BODY))
                            .strong(),
                    );
                });
                return;
            }

            let Some(report) = state.report.as_ref() else {
                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new("Select a file or folder above, or drop one onto the window.")
                        .color(ui.visuals().weak_text_color()),
                );
                return;
            };

            ui.horizontal_wrapped(|ui| {
                hig_status_pill(
                    ui,
                    &format!("Scanned files: {}", report.scanned_files),
                    hig_blue(ui),
                );
                hig_status_pill(
                    ui,
                    &format!("Locking processes: {}", report.entries.len()),
                    if report.entries.is_empty() {
                        hig_green(ui)
                    } else {
                        hig_amber(ui)
                    },
                );
                if report.truncated {
                    hig_status_pill(ui, "Truncated", hig_red(ui));
                }
            });

            if report.truncated {
                ui.add_space(SPACE_XS);
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, "Warning", hig_amber(ui));
                        ui.label("Scan results were truncated due to path limit or timeout; some locking processes may be omitted.");
                    });
                });
            }

            if let Some(note) = &report.privilege_note {
                ui.add_space(SPACE_XS);
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, "Privilege Note", hig_blue(ui));
                        ui.label(note);
                    });
                });
            }

            if !report.warnings.is_empty() {
                ui.add_space(SPACE_XS);
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    for w in &report.warnings {
                        ui.colored_label(
                            hig_amber(ui),
                            RichText::new(format!("Warning: {w}"))
                                .font(FontId::proportional(TEXT_CAPTION)),
                        );
                    }
                });
            }

            ui.add_space(SPACE_SM);
            if report.entries.is_empty() {
                ui.label(
                    RichText::new("No locking processes found.")
                        .font(FontId::proportional(TEXT_BODY))
                        .strong(),
                );
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("file_lock_entries_scroll")
                .max_height((ui.available_height() - 8.0).max(160.0))
                .show(ui, |ui| {
                    for entry in &report.entries {
                        hig_card(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&entry.process_name)
                                                .font(FontId::proportional(TEXT_BODY))
                                                .strong(),
                                        );
                                        hig_status_pill(
                                            ui,
                                            &format!("PID {}", entry.pid),
                                            hig_gray(ui),
                                        );
                                        let kind_label = match &entry.service_name {
                                            Some(svc) => format!("{} ({svc})", entry.app_type),
                                            None => entry.app_type.clone(),
                                        };
                                        hig_status_pill(ui, &kind_label, hig_blue(ui));
                                    });
                                    ui.label(
                                        RichText::new(&entry.matched_path)
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let can_end = entry.process_key.is_some()
                                            && state.terminating_pid != Some(entry.pid);
                                        let btn = ui.add_enabled(
                                            can_end,
                                            egui::Button::new("End Process"),
                                        );
                                        let btn = if entry.process_key.is_none() {
                                            btn.on_disabled_hover_text(
                                                "Process key unavailable (process may have exited or require elevation).",
                                            )
                                        } else {
                                            btn.on_hover_text(
                                                "Send Terminate (SIGTERM / TerminateProcess) via ActionCoordinator",
                                            )
                                        };
                                        if btn.clicked()
                                            && let Some(key) = entry.process_key
                                        {
                                            actions.push(FileLockModalAction::Terminate {
                                                pid: entry.pid,
                                                key,
                                            });
                                        }
                                    },
                                );
                            });
                            if let Some((ok, msg)) = state.entry_feedback.get(&entry.pid) {
                                ui.add_space(SPACE_XS);
                                let col = if *ok { hig_green(ui) } else { hig_red(ui) };
                                ui.colored_label(
                                    col,
                                    RichText::new(msg).font(FontId::proportional(TEXT_CAPTION)),
                                );
                            }
                        });
                        ui.add_space(SPACE_XS);
                    }
                });
        });

    if close_clicked || !open {
        state.close_dialog();
    }
    actions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WelcomeTourState {
    pub open: bool,
    pub step: u8,
}

impl WelcomeTourState {
    pub const STEP_COUNT: u8 = 4;

    pub fn new(open: bool) -> Self {
        Self { open, step: 0 }
    }

    pub fn replay(&mut self) {
        self.open = true;
        self.step = 0;
    }

    /// Advances to the next step; closes and returns `true` when finishing the final step.
    pub fn advance(&mut self) -> bool {
        if self.step + 1 < Self::STEP_COUNT {
            self.step += 1;
            false
        } else {
            self.open = false;
            true
        }
    }

    pub fn prev(&mut self) {
        self.step = self.step.saturating_sub(1);
    }

    pub fn dismiss(&mut self) {
        self.open = false;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WelcomeTourOutcome {
    pub prefs_dirty: bool,
    pub completed_or_skipped: bool,
}

/// Renders the 4-step first-launch Welcome & Feature Intro modal.
pub fn draw_welcome_tour_modal(
    ctx: &egui::Context,
    state: &mut WelcomeTourState,
    theme: &mut ThemeEngine,
    accent: Color32,
) -> WelcomeTourOutcome {
    let mut outcome = WelcomeTourOutcome::default();
    if !state.open {
        return outcome;
    }

    let step = state.step.min(WelcomeTourState::STEP_COUNT - 1);
    state.step = step;

    let style = ctx.global_style();
    let frame = egui::Frame::window(&style)
        .fill(style.visuals.window_fill().to_opaque())
        .inner_margin(egui::Margin::same(20));

    let modal_resp = egui::Modal::new(egui::Id::unique("nexus_welcome_tour_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(540.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Welcome to Nexus System Monitor")
                        .font(FontId::proportional(TEXT_TITLE))
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    hig_status_pill(
                        ui,
                        &format!("Step {} of {}", step + 1, WelcomeTourState::STEP_COUNT),
                        accent,
                    );
                });
            });
            ui.add_space(SPACE_XS);

            // Step progress indicator
            ui.horizontal(|ui| {
                let titles = [
                    "Honest Telemetry",
                    "Themes & NexusGlass",
                    "Everyday Tools",
                    "Power-User Opt-Ins",
                ];
                for (idx, lbl) in titles.iter().enumerate() {
                    let active = idx as u8 == step;
                    let col = if active {
                        accent
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    if ui
                        .selectable_label(active, RichText::new(*lbl).font(FontId::proportional(TEXT_CAPTION)).color(col))
                        .clicked()
                    {
                        state.step = idx as u8;
                    }
                }
            });

            ui.add_space(SPACE_SM);
            draw_hairline(ui);
            ui.add_space(SPACE_SM);

            match step {
                0 => {
                    ui.label(
                        RichText::new("1. Honest Telemetry")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Every metric in Nexus carries a live ValueState badge (Measured, Unavailable, or Permission-Gated). Zero fake zeroes, zero placeholder curves.",
                    );
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new("• CPU & Apple Silicon / x86 package telemetry from native OS collectors\n• GPU utilization, unified or discrete VRAM, and thermal states\n• Memory composition, swap pressure, and NVMe/SSD SMART health")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
                1 => {
                    ui.label(
                        RichText::new("2. Themes & Opt-In NexusGlass")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Nexus starts in crisp Standard visuals so text and charts stay sharp on every display. You can opt in to NexusGlass frosted refraction and edge bevels at any time.",
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        let glass_on = theme.effective_nexusglass_enabled();
                        let btn_label = if glass_on {
                            "NexusGlass: Active (Switch to Standard)"
                        } else {
                            "Try NexusGlass"
                        };
                        if ui
                            .add_enabled(
                                !theme.os_reduced_transparency,
                                egui::Button::new(btn_label),
                            )
                            .clicked()
                        {
                            theme.nexusglass_enabled = !theme.nexusglass_enabled;
                            outcome.prefs_dirty = true;
                        }
                        if theme.os_reduced_transparency {
                            hig_status_pill(ui, "OS Reduce Transparency Active", hig_amber(ui));
                        } else if glass_on {
                            hig_status_pill(ui, "NexusGlass On", hig_green(ui));
                        } else {
                            hig_status_pill(ui, "Standard Visuals", hig_gray(ui));
                        }
                    });
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new(
                            "Tip: Enabling Freeze Behind in Settings > Appearance holds the last backdrop frame so screenshots capture Nexus with live glass active.",
                        )
                        .font(FontId::proportional(TEXT_CAPTION))
                        .color(ui.visuals().weak_text_color()),
                    );
                }
                2 => {
                    ui.label(
                        RichText::new("3. Everyday Tools")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Inspect and manage running work without leaving one native window:",
                    );
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new("• Processes + EcoQoS: inspect process trees, adjust priority, and apply Efficiency Mode\n• File Lock Finder: drag and drop any file or folder onto Nexus to see which process holds a lock\n• Disk Space Treemap & 3D Visualizer: spot large directories and duplicate files\n• Health Trends: click or drag across the SQLite history chart to time-travel to any spike")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
                _ => {
                    ui.label(
                        RichText::new("4. Power-User Opt-Ins")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Advanced integrations stay off by default until you turn them on in Settings:",
                    );
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new("• Settings > Sensors: HWiNFO64 shared memory and LibreHardwareMonitor HTTP bridge\n• Settings > Automation: opt-in live process rules and Quiet Hours\n• Settings > AI Access: read-only local stdio MCP server (`nexus --mcp`) with privacy redaction\n• Popout HUD & Cmd+K Command Palette: jump to any page or action from anywhere")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
            }

            ui.add_space(SPACE_MD);
            draw_hairline(ui);
            ui.add_space(SPACE_SM);

            ui.horizontal(|ui| {
                if ui.button("Skip").clicked() {
                    state.dismiss();
                    outcome.completed_or_skipped = true;
                    outcome.prefs_dirty = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let is_last = step + 1 >= WelcomeTourState::STEP_COUNT;
                    let next_label = if is_last { "Finish" } else { "Next →" };
                    if ui.button(RichText::new(next_label).strong()).clicked() && state.advance() {
                        outcome.completed_or_skipped = true;
                        outcome.prefs_dirty = true;
                    }
                    if step > 0 && ui.button("← Back").clicked() {
                        state.prev();
                    }
                });
            });
        });

    if modal_resp.should_close() {
        state.dismiss();
        outcome.completed_or_skipped = true;
        outcome.prefs_dirty = true;
    }

    outcome
}

#[cfg(test)]
mod scroll_perf_tests {
    use super::*;

    #[test]
    fn decimation_bounds_count_and_keeps_peaks() {
        // 2,000 points squeezed into 100 px columns, with one spike and one dip.
        let mut pts: Vec<Pos2> = (0..2000)
            .map(|i| Pos2::new(i as f32 * 0.05, 50.0 + ((i % 7) as f32)))
            .collect();
        pts[777].y = 2.0;
        pts[1333].y = 97.0;
        let mut out = Vec::new();
        decimate_min_max_per_column(&pts, &mut out);
        assert!(out.len() <= 2 * 100 + 2, "len {}", out.len());
        assert!(out.contains(&pts[777]));
        assert!(out.contains(&pts[1333]));
        assert_eq!(out.first(), pts.first());
        assert_eq!(out.last(), pts.last());
        assert!(out.windows(2).all(|w| w[0].x <= w[1].x));
    }

    #[test]
    fn decimation_passes_sparse_input_through() {
        let pts: Vec<Pos2> = (0..10)
            .map(|i| Pos2::new(i as f32 * 5.0, i as f32))
            .collect();
        let mut out = Vec::new();
        decimate_min_max_per_column(&pts, &mut out);
        assert_eq!(out, pts);
    }

    #[test]
    fn repaint_interval_clamps_and_halves_when_unfocused() {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        assert!((ms(scroll_repaint_interval(60, true)) - 16.667).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(60, false)) - 33.333).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(1000, true)) - 1000.0 / 144.0).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(5, true)) - 1000.0 / 15.0).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(20, false)) - 1000.0 / 15.0).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(0, true)) - 16.667).abs() < 0.01);
    }

    #[test]
    fn smooth_scroll_repaint_interval_respects_toggle_and_focus() {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        assert_eq!(smooth_scroll_repaint_interval(false, 60, true), None);
        assert_eq!(smooth_scroll_repaint_interval(false, 60, false), None);
        assert_eq!(smooth_scroll_repaint_interval(true, 0, true), None);
        let focused = smooth_scroll_repaint_interval(true, 60, true).expect("focused interval");
        let unfocused =
            smooth_scroll_repaint_interval(true, 60, false).expect("unfocused interval");
        assert!((ms(focused) - 16.667).abs() < 0.01);
        assert!((ms(unfocused) - 33.333).abs() < 0.01);
    }

    #[test]
    fn scroll_clock_stops_scrolling_when_caught_up_to_newest_t() {
        let key = 0xDEAD_BEEF_usize;
        let (now1, s1) = scroll_clock_now(key, 100.0, 10.0, 1.0, false);
        assert!((now1 - 100.0).abs() < 1e-6);
        assert!(
            !s1,
            "default static mode must not schedule continuous scrolling"
        );

        // 1s idle later, next 1Hz snapshot arrives -> still caught up immediately
        let (now2, s2) = scroll_clock_now(key, 101.0, 11.0, 1.0, false);
        assert!((now2 - 101.0).abs() < 1e-6);
        assert!(!s2);
    }

    #[test]
    fn scroll_clock_advances_between_snapshots_when_smooth_scrolling_enabled() {
        let key = 0xCAFE_BABE_usize;
        let (now1, s1) = scroll_clock_now(key, 100.0, 10.0, 1.0, true);
        assert!((now1 - 100.0).abs() < 1e-6);
        assert!(
            s1,
            "opt-in smooth scrolling should advance between snapshots"
        );

        // 16.67ms later without a new snapshot, now advances smoothly.
        let (now2, s2) = scroll_clock_now(key, 100.0, 10.0 + (1.0 / 60.0), 1.0, true);
        assert!(now2 > now1);
        assert!((now2 - (100.0 + 1.0 / 60.0)).abs() < 1e-5);
        assert!(s2);

        // Once paused past cap (newest_t + max(2*interval, 3.0)), scrolling freezes.
        let mut now_final = now2;
        let mut scrolling_final = s2;
        for step in 1..=20 {
            let (n, s) = scroll_clock_now(key, 100.0, 10.0 + f64::from(step) * 0.25, 1.0, true);
            now_final = n;
            scrolling_final = s;
        }
        assert!((now_final - 103.0).abs() < 1e-6);
        assert!(!scrolling_final);
    }

    #[test]
    fn bezier_steps_scale_with_width() {
        assert_eq!(bezier_steps_for_width(5.0), 2);
        assert_eq!(bezier_steps_for_width(16.0), 4);
        assert_eq!(bezier_steps_for_width(400.0), 8);
    }

    #[test]
    fn history_canvas_schedules_repaint_only_when_smooth_scrolling_enabled() {
        let mut graph = CompressedHistoryGraph::new(32);
        graph.push_raw(100.0, Some(25.0));
        graph.push_raw(101.0, Some(50.0));

        let run_canvas = |ctx: &egui::Context, time: f64, smooth: bool, focused: bool| {
            if let Some(interval) = smooth_scroll_repaint_interval(smooth, 60, focused) {
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique(SMOOTH_GRAPH_SCROLLING_ID), true);
                    d.insert_temp(egui::Id::unique(SCROLL_REPAINT_INTERVAL_ID), interval);
                });
            } else {
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique(SMOOTH_GRAPH_SCROLLING_ID), false);
                    d.remove::<Duration>(egui::Id::unique(SCROLL_REPAINT_INTERVAL_ID));
                });
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::Vec2::new(600.0, 300.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    draw_multi_series_history_canvas(
                        ui,
                        "CPU",
                        &[("CPU", Color32::LIGHT_BLUE, &graph)],
                        Color32::LIGHT_BLUE,
                        120.0,
                        true,
                        40,
                        true,
                        true,
                        false,
                        5,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(Duration::MAX, |v| v.repaint_delay)
        };

        // Disabled (default): after initial layout settles, no continuous repaint is scheduled.
        let ctx_off = egui::Context::default();
        let mut delay_off = Duration::ZERO;
        for step in 0..5 {
            delay_off = run_canvas(&ctx_off, 10.0 + f64::from(step) * 0.5, false, true);
        }
        assert!(
            delay_off > Duration::from_secs(60),
            "expected idle repaint_delay when off, got {delay_off:?}"
        );

        // Enabled (focused): ~16.67 ms repaint delay.
        let ctx_on = egui::Context::default();
        for step in 0..4 {
            let _ = run_canvas(&ctx_on, 10.0 + f64::from(step) * 0.017, true, true);
        }
        let delay_focused = run_canvas(&ctx_on, 10.100, true, true);
        let focused_ms = delay_focused.as_secs_f64() * 1000.0;
        assert!(
            (focused_ms - 16.667).abs() < 1.0,
            "expected ~16.67ms focused repaint delay, got {focused_ms:.2}ms"
        );

        // Enabled (unfocused): ~33.33 ms repaint delay.
        let delay_unfocused = run_canvas(&ctx_on, 10.133, true, false);
        let unfocused_ms = delay_unfocused.as_secs_f64() * 1000.0;
        assert!(
            (unfocused_ms - 33.333).abs() < 1.0,
            "expected ~33.33ms unfocused repaint delay, got {unfocused_ms:.2}ms"
        );
    }
}

#[cfg(test)]
mod vfd_strip_layout_tests {
    use super::*;

    #[test]
    fn header_stacks_only_when_cramped() {
        assert!(!vfd_header_stacked(300.0, 90.0, 60.0));
        assert!(vfd_header_stacked(120.0, 90.0, 60.0));
    }

    #[test]
    fn strip_wraps_when_meters_get_too_narrow() {
        // Wide Dashboard: three meters stay on one line.
        assert_eq!(vfd_strip_per_row(1000.0, 3, 8.0, 170.0), 3);
        // Six meters in a narrow pane wrap, and each line keeps the minimum width.
        let k = vfd_strip_per_row(540.0, 6, 8.0, 170.0);
        assert_eq!(k, 3);
        assert!((540.0 - 8.0 * (k as f32 - 1.0)) / (k as f32) >= 170.0);
        // Never zero, even in a tiny pane.
        assert_eq!(vfd_strip_per_row(50.0, 6, 8.0, 170.0), 1);
        assert_eq!(vfd_strip_per_row(50.0, 0, 8.0, 170.0), 1);
    }
}

#[cfg(test)]
mod layout_polish_tests {
    use super::*;

    #[test]
    fn hig_columns_2_equal_matches_tall_card_and_shrinks_without_ratchet() {
        let ctx = egui::Context::default();
        let mut right_extra = 120.0_f32;
        let mut left_h = 0.0_f32;
        let mut right_h = 0.0_f32;

        // Frame 1 & 2: right card is taller; both cards equalize to right card height.
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                hig_columns_2_equal(
                    ui,
                    "test_eq_row",
                    |ui| {
                        left_h = hig_card(ui, |ui| {
                            ui.add_space(40.0);
                        })
                        .response
                        .rect
                        .height();
                    },
                    |ui| {
                        right_h = hig_card(ui, |ui| {
                            ui.add_space(right_extra);
                        })
                        .response
                        .rect
                        .height();
                    },
                );
            });
            out.textures_delta.clear();
        }
        assert!(
            (left_h - right_h).abs() < 1.5,
            "left_h={left_h} should equal right_h={right_h}"
        );
        let tall_h = right_h;

        // Shrink right card content; both cards must shrink together (no height ratchet).
        right_extra = 40.0;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                hig_columns_2_equal(
                    ui,
                    "test_eq_row",
                    |ui| {
                        left_h = hig_card(ui, |ui| {
                            ui.add_space(40.0);
                        })
                        .response
                        .rect
                        .height();
                    },
                    |ui| {
                        right_h = hig_card(ui, |ui| {
                            ui.add_space(right_extra);
                        })
                        .response
                        .rect
                        .height();
                    },
                );
            });
            out.textures_delta.clear();
        }
        assert!(
            (left_h - right_h).abs() < 1.5,
            "shrunk left_h={left_h} should equal shrunk right_h={right_h}"
        );
        assert!(
            right_h < tall_h - 40.0,
            "card height must shrink without ratcheting: tall_h={tall_h}, new_h={right_h}"
        );
    }

    #[test]
    fn health_level_hig_color_maps_good_to_green_not_amber() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(
                health_level_hig_color(ui, HealthLevel::Excellent),
                hig_green(ui)
            );
            assert_eq!(health_level_hig_color(ui, HealthLevel::Good), hig_green(ui));
            assert_eq!(health_level_hig_color(ui, HealthLevel::Fair), hig_amber(ui));
            assert_eq!(health_level_hig_color(ui, HealthLevel::Poor), hig_red(ui));
            assert_eq!(
                health_level_hig_color(ui, HealthLevel::Critical),
                hig_red(ui)
            );
        });
        out.textures_delta.clear();
    }

    #[test]
    fn apply_curated_theme_preset_clears_custom_preset_and_syncs_color_wheel() {
        let mut theme = ThemeEngine::default();
        theme.custom_preset = Some(CrystalGlassPreset::Nord.metadata());
        let mut wheel = ColorWheelState::new();
        apply_curated_theme_preset(&mut theme, &mut wheel, CrystalGlassPreset::Neon);
        assert_eq!(theme.glass_preset, CrystalGlassPreset::Neon);
        assert!(theme.custom_preset.is_none());
        let expected = CrystalGlassPreset::Neon.metadata();
        assert_eq!(
            theme.active_preset_metadata().accent_hex,
            expected.accent_hex
        );
    }

    #[test]
    fn settings_tab_defaults_to_appearance_with_four_tabs() {
        assert_eq!(SettingsTab::default(), SettingsTab::Appearance);
        assert_eq!(
            SettingsTab::ALL.map(SettingsTab::label),
            [
                "Appearance",
                "Popout & Display",
                "Automation & Alerts",
                "Remote & Updates"
            ]
        );
    }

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
    fn colors_themes_button_opens_popover_and_dismisses_on_outside_click() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let mut theme = ThemeEngine::default();
        let mut wheel = ColorWheelState::new();
        let mut last_tint = DisplayMode::Green;
        let mut btn_center = egui::Pos2::ZERO;
        let mut btn_id = egui::Id::NULL;

        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(0.1),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| {
                ui.horizontal(|ui| {
                    btn_id = ui.next_auto_id();
                    let _ = draw_colors_themes_button(
                        ui,
                        &mut theme,
                        &mut wheel,
                        &mut last_tint,
                        Color32::LIGHT_BLUE,
                    );
                    btn_center = ui.min_rect().center();
                });
            },
        );
        out.textures_delta.clear();
        assert!(!egui::Popup::is_any_open(&ctx));

        for (step, events) in [
            vec![egui::Event::PointerMoved(btn_center)],
            vec![egui::Event::PointerButton {
                pos: btn_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: btn_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![],
        ]
        .into_iter()
        .enumerate()
        {
            let mut input = egui::RawInput {
                time: Some(0.2 + step as f64 * 0.05),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(std::mem::take(&mut input), |ui| {
                ui.horizontal(|ui| {
                    let _ = draw_colors_themes_button(
                        ui,
                        &mut theme,
                        &mut wheel,
                        &mut last_tint,
                        Color32::LIGHT_BLUE,
                    );
                });
            });
            out.textures_delta.clear();
        }
        let popup_id = btn_id.with("popup");
        assert!(
            egui::Popup::is_id_open(&ctx, popup_id),
            "clicking Colors / Themes at {btn_center:?} should open popover"
        );
        if let Some(resp) = ctx.read_response(popup_id) {
            assert!(
                resp.rect.width() <= 320.0,
                "Colors / Themes popover width {} should stay compact",
                resp.rect.width()
            );
        }

        // Click outside the popup to verify clean click-outside dismissal.
        let outside = egui::pos2(900.0, 400.0);
        for (idx, events) in [
            vec![egui::Event::PointerMoved(outside)],
            vec![egui::Event::PointerButton {
                pos: outside,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: outside,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![],
        ]
        .into_iter()
        .enumerate()
        {
            let mut input = egui::RawInput {
                time: Some(1.0 + idx as f64 * 0.05),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(std::mem::take(&mut input), |ui| {
                ui.horizontal(|ui| {
                    let _ = draw_colors_themes_button(
                        ui,
                        &mut theme,
                        &mut wheel,
                        &mut last_tint,
                        Color32::LIGHT_BLUE,
                    );
                });
            });
            out.textures_delta.clear();
        }
        assert!(
            !egui::Popup::is_id_open(&ctx, popup_id),
            "clicking outside should close the Colors / Themes popover"
        );
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "no popup should remain open after clicking outside"
        );
    }

    #[test]
    fn format_system_info_report_includes_all_sections_and_three_tier_topology() {
        let mut snap = SystemSnapshot::new_empty(42, 1_700_000_000_000_000_000);
        let src_cpu = snap.intern_source("macos.cpu.host_processor_info");
        let src_mem = snap.intern_source("macos.memory.host_statistics64");
        let prov_cpu = nexus_core::MetricProvenance {
            source: src_cpu,
            unit_tag: None,
            sampled_at_ns: snap.sampled_at_ns,
            window_ns: 0,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let prov_mem = nexus_core::MetricProvenance {
            source: src_mem,
            unit_tag: None,
            sampled_at_ns: snap.sampled_at_ns,
            window_ns: 0,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        snap.system.cpu_percent = Metric::measured(18.5, prov_cpu);
        snap.system.mem_used_percent = Metric::measured(44.2, prov_mem);
        snap.system.gpu_model = CompactString::from("Apple M6 Pro");
        snap.networks.push(nexus_core::NetworkSnapshot {
            interface: CompactString::from("en0"),
            rx_bytes_total: Metric::measured(1024.0, prov_cpu),
            tx_bytes_total: Metric::measured(512.0, prov_cpu),
            rx_packets_total: Metric::measured(10.0, prov_cpu),
            tx_packets_total: Metric::measured(5.0, prov_cpu),
            rx_bytes_per_sec: Metric::measured(2048.0, prov_cpu),
            tx_bytes_per_sec: Metric::measured(1024.0, prov_cpu),
        });
        let hw = SystemHardwareSummary {
            hostname: CompactString::from("sigmamini"),
            os_name: CompactString::from("macOS"),
            os_version: CompactString::from("26.0"),
            architecture: CompactString::from("arm64"),
            chip_model: CompactString::from("Apple M6 Pro"),
            physical_cores: 12,
            logical_cores: 12,
            p_cores: 6,
            e_cores: 6,
            perf_levels: vec![
                nexus_core::PerfLevelCount {
                    name: CompactString::from("Super"),
                    physical_cores: 2,
                    logical_cores: 2,
                },
                nexus_core::PerfLevelCount {
                    name: CompactString::from("Performance"),
                    physical_cores: 4,
                    logical_cores: 4,
                },
                nexus_core::PerfLevelCount {
                    name: CompactString::from("Efficiency"),
                    physical_cores: 6,
                    logical_cores: 6,
                },
            ],
            l2_cache_kb: 16384,
            l3_cache_kb: 0,
            total_ram_bytes: 32 * 1024 * 1024 * 1024,
            gpu_model: CompactString::from("Apple M6 Pro"),
            gpu_cores: Some(20),
            firmware_version: CompactString::from("Mac16,1"),
        };
        let storage = vec![StorageInspectorEntry {
            bsd_name: CompactString::from("disk0"),
            device_node: CompactString::from("/dev/disk0"),
            model_name: CompactString::from("APPLE SSD AP1024"),
            protocol: CompactString::from("Apple Fabric"),
            smart_status: CompactString::from("Verified"),
            mount_point: Some(CompactString::from("/")),
            volume_name: Some(CompactString::from("Macintosh HD")),
            file_system: Some(CompactString::from("APFS")),
            total_bytes: 1_000_000_000_000,
            available_bytes: 500_000_000_000,
            container_total_bytes: None,
            container_free_bytes: None,
            is_internal: true,
            is_ejectable: false,
        }];

        let report = format_system_info_report(&snap, &hw, &storage, &[]);
        for section in [
            "=== HOST & OS ===",
            "=== PROCESSOR & TOPOLOGY ===",
            "=== MEMORY ===",
            "=== GRAPHICS & ANE ===",
            "=== STORAGE & SMART ===",
            "=== NETWORK ===",
            "=== SENSOR PROVENANCE ===",
        ] {
            assert!(report.contains(section), "missing section {section}");
        }
        assert!(report.contains("2 Super, 4 Performance, 6 Efficiency"));
        assert!(report.contains("APPLE SSD AP1024"));
        assert!(report.contains("en0:"));
        assert!(report.contains("Mach + IOReport"));
        assert!(report.contains("Mach vm_statistics64"));
    }

    #[test]
    fn format_unix_timestamp_utc_formats_known_epoch() {
        assert_eq!(format_unix_timestamp_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(
            format_unix_timestamp_utc(1_700_000_000),
            "2023-11-14 22:13:20 UTC"
        );
    }

    #[test]
    fn sysinfo_categories_groups_and_export_modes_match_spec() {
        assert_eq!(
            SysInfoCategory::default(),
            SysInfoCategory::HardwareOverview
        );
        assert_eq!(SysInfoCategory::ALL.len(), 10);
        assert_eq!(SysInfoGroup::Hardware.categories().len(), 5);
        assert_eq!(SysInfoGroup::Network.categories().len(), 2);
        assert_eq!(SysInfoGroup::Software.categories().len(), 3);
        assert_eq!(WirelessRadarTab::default(), WirelessRadarTab::WifiSpectrum);

        let snap = SystemSnapshot::new_empty(1, 100);
        let hw = SystemHardwareSummary {
            hostname: CompactString::from("sigmamini"),
            os_name: CompactString::from("macOS"),
            os_version: CompactString::from("26.0"),
            architecture: CompactString::from("arm64"),
            chip_model: CompactString::from("Apple M6 Pro"),
            physical_cores: 12,
            logical_cores: 12,
            p_cores: 6,
            e_cores: 6,
            perf_levels: Vec::new(),
            l2_cache_kb: 16384,
            l3_cache_kb: 0,
            total_ram_bytes: 32 * 1024 * 1024 * 1024,
            gpu_model: CompactString::from("Apple M6 Pro"),
            gpu_cores: Some(20),
            firmware_version: CompactString::from("Mac16,1"),
        };
        let cache = PlatformDataCache::default();

        let (sel_body, sel_name) = format_system_info_export(
            SysInfoExportMode::SelectedCategory,
            SysInfoCategory::Memory,
            &snap,
            &hw,
            &[],
            &cache,
        );
        assert_eq!(sel_name, "nexus-sysinfo-memory.txt");
        assert!(sel_body.contains("=== MEMORY ==="));
        assert!(!sel_body.contains("=== STORAGE & SMART ==="));

        let (all_body, all_name) = format_system_info_export(
            SysInfoExportMode::AllCategories,
            SysInfoCategory::HardwareOverview,
            &snap,
            &hw,
            &[],
            &cache,
        );
        assert_eq!(all_name, "nexus-system-info.txt");
        assert!(all_body.contains("=== HOST & OS ==="));
        assert!(all_body.contains("=== STORAGE & SMART ==="));

        let (diag_body, diag_name) = format_system_info_export(
            SysInfoExportMode::NexusDiagnostics,
            SysInfoCategory::HardwareOverview,
            &snap,
            &hw,
            &[],
            &cache,
        );
        assert_eq!(diag_name, "nexus-diagnostics.txt");
        assert!(diag_body.contains("=== HEALTH & BOTTLENECK DIAGNOSTICS ==="));
        assert!(diag_body.contains("Coherence Contract:"));
        assert!(diag_body.contains("=== SENSOR PROVENANCE ==="));
    }

    #[test]
    fn connection_traffic_evicts_after_30s_ttl_and_caps_at_2048() {
        let mk_conn = |port: u16, rx: u64| NetworkConnectionEntry {
            protocol: nexus_core::ConnectionProtocol::Tcp4,
            local_address: CompactString::from("127.0.0.1"),
            local_port: port,
            remote_address: CompactString::from("10.0.0.1"),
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
                .contains_key("TCP4:127.0.0.1:1000->10.0.0.1:443"),
            "port 1000 refreshed at t2 should still be within 30s at t3"
        );
        assert!(
            !cache
                .connection_traffic
                .contains_key("TCP4:127.0.0.1:1001->10.0.0.1:443"),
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
                .contains_key("TCP4:127.0.0.1:1000->10.0.0.1:443"),
            "oldest entry from t2 should be evicted when exceeding 2048"
        );
        assert!(
            cache
                .connection_traffic
                .contains_key("TCP4:127.0.0.1:4699->10.0.0.1:443"),
            "newest entries from t5 should be retained"
        );
    }

    #[test]
    fn evict_reloadable_view_caches_clears_caches_and_preserves_user_state() {
        static HW: SystemHardwareSummary = SystemHardwareSummary {
            hostname: CompactString::const_new("sigmamini"),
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
            username: CompactString::from("josh"),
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
            subnet: CompactString::from("192.168.1.0/24"),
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
    fn settings_search_matches_across_all_four_tabs() {
        let frost = search_settings_entries("frost");
        assert!(
            frost
                .iter()
                .any(|e| e.tab == SettingsTab::Appearance && e.row_id == "hg.frost")
        );

        let popout = search_settings_entries("popout opacity");
        assert!(
            popout
                .iter()
                .any(|e| e.tab == SettingsTab::PopoutAndDisplay && e.row_id == "pop.opacity")
        );

        let quiet = search_settings_entries("quiet");
        assert!(
            quiet.iter().any(
                |e| e.tab == SettingsTab::AutomationAndAlerts && e.row_id == "auto.quiet_hours"
            )
        );

        let bonjour = search_settings_entries("bonjour");
        assert!(
            bonjour
                .iter()
                .any(|e| e.tab == SettingsTab::RemoteAndUpdates && e.row_id == "rem.bonjour")
        );

        assert!(search_settings_entries("   ").is_empty());
        assert!(search_settings_entries("nonexistent-xyzzy-setting").is_empty());
    }

    #[test]
    fn draw_settings_view_renders_wide_and_narrow_strip_layouts() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let mut active_tab = SettingsTab::Appearance;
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

        for width in [960.0_f32, 600.0_f32] {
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
                    let _ = draw_settings_view(
                        ui,
                        &mut active_tab,
                        &mut theme,
                        &mut wheel,
                        &mut custom_presets,
                        &mut preset_json,
                        &mut quiet_hours,
                        &mut autobalance,
                        &mut idle_throttle,
                        &mut automation_auto_execute,
                        &mut cpu_t,
                        &mut mem_t,
                        &mut temp_t,
                        &mut disk_t,
                        &mut webhook,
                        &runtime_state,
                        &mut remote_srv,
                        &mut allow_cgnat,
                        &mut adv_bonjour,
                        &mut sensor_ai,
                        rt.handle(),
                        &mut status,
                        &mut replay_welcome,
                        Color32::from_rgb(10, 132, 255),
                        &mut |_, _| {},
                        &mut |_| {},
                        &mut |_| {},
                    );
                },
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn file_lock_finder_state_transitions_open_report_and_clear() {
        let mut state = FileLockFinderState::default();
        assert!(!state.open);
        assert!(!state.scanning);
        assert!(state.report.is_none());

        let dropped = vec![PathBuf::from("/tmp/locked.db")];
        state.begin_scan(dropped.clone());
        assert!(state.open);
        assert!(state.scanning);
        assert_eq!(state.target_paths, dropped);
        assert!(state.report.is_none());

        let report = FileLockReport {
            target_paths: vec!["/tmp/locked.db".to_string()],
            entries: vec![nexus_core::FileLockEntry {
                pid: 4242,
                process_name: "sqlite3".to_string(),
                matched_path: "/tmp/locked.db".to_string(),
                app_type: "Process".to_string(),
                service_name: None,
                process_key: Some(ProcessKey {
                    pid: 4242,
                    creation_token_us: 99,
                    uid: Some(501),
                }),
            }],
            scanned_files: 1,
            truncated: true,
            privilege_note: Some("Run elevated for root locks.".to_string()),
            warnings: vec!["Sample warning".to_string()],
        };
        state.apply_report(report.clone());
        assert!(state.open);
        assert!(!state.scanning);
        assert_eq!(state.report.as_ref(), Some(&report));

        state.apply_terminate_result(
            4242,
            Err(ActionError::Refused {
                pid: 4242,
                reason: "protected".to_string(),
            }),
        );
        let (ok, msg) = state.entry_feedback.get(&4242).expect("feedback recorded");
        assert!(!ok);
        assert!(msg.contains("Refused"));

        state.clear();
        assert!(state.target_paths.is_empty());
        assert!(state.report.is_none());
        assert!(!state.scanning);
        assert!(state.entry_feedback.is_empty());

        state.close_dialog();
        assert!(!state.open);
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
    fn settings_search_finds_sensors_and_ai_access() {
        assert!(
            search_settings_entries("hwinfo")
                .iter()
                .any(|e| e.tab == SettingsTab::RemoteAndUpdates && e.row_id == "rem.sensors_hwinfo")
        );
        assert!(
            search_settings_entries("librehardwaremonitor")
                .iter()
                .any(|e| e.tab == SettingsTab::RemoteAndUpdates && e.row_id == "rem.sensors_lhm")
        );
        assert!(
            search_settings_entries("mcp")
                .iter()
                .any(|e| e.tab == SettingsTab::RemoteAndUpdates && e.row_id == "rem.ai_mcp")
        );
        assert!(
            search_settings_entries("welcome")
                .iter()
                .any(|e| e.tab == SettingsTab::Appearance && e.row_id == "app.welcome_tour")
        );
    }

    #[test]
    fn welcome_tour_state_transitions_cover_steps_skip_finish_and_replay() {
        let mut tour = WelcomeTourState::new(true);
        assert!(tour.open);
        assert_eq!(tour.step, 0);

        assert!(!tour.advance());
        assert_eq!(tour.step, 1);
        assert!(tour.open);

        assert!(!tour.advance());
        assert_eq!(tour.step, 2);

        tour.prev();
        assert_eq!(tour.step, 1);

        assert!(!tour.advance());
        assert!(!tour.advance());
        assert_eq!(tour.step, 3);
        assert!(tour.open);

        // Advancing from final step (3) finishes and closes.
        assert!(tour.advance());
        assert!(!tour.open);

        // Replay resets to step 0 and reopens.
        tour.replay();
        assert!(tour.open);
        assert_eq!(tour.step, 0);

        // Skip / Esc dismisses immediately.
        tour.advance();
        tour.dismiss();
        assert!(!tour.open);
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
