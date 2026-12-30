//! Desktop application shell: window chrome, sidebar, toolbar, popout, command palette,
//! screensaver overlay, glass config helpers, and custom wgpu shader callbacks.
#![forbid(unsafe_code)]

pub mod archetypes;
pub mod chrome;
pub mod command_palette;
pub mod gpu_passes;
pub mod popout;
pub mod screensaver;
pub mod slideover;

use crate::theme::{CrystalGlassPreset, Density, ThemePresetMetadata};
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use nexus_core::{DisplayMode, ProviderHealthState, SystemSnapshot};

/// Width reserved at the left of the top toolbar for the macOS traffic lights,
/// which float over the full-size content view.
#[cfg(target_os = "macos")]
pub(crate) const MACOS_TRAFFIC_LIGHT_INSET: f32 = 76.0;

/// Collapsed sidebar icon rail width (outer, including margins).
pub(crate) const SIDEBAR_RAIL_W: f32 = 56.0;
/// Expanded Instrument Console sidebar width (outer).
pub(crate) const SIDEBAR_CONSOLE_W: f32 = 240.0;
/// Expanded Bento Studio sidebar width (outer).
pub(crate) const SIDEBAR_BENTO_W: f32 = 220.0;
/// Instrument Console auto-collapses to the rail below this viewport width.
pub(crate) const SIDEBAR_AUTO_COLLAPSE_BELOW: f32 = 960.0;
/// Below this animated width the sidebar draws rail content (monograms) instead of rows.
pub(crate) const SIDEBAR_RAIL_CONTENT_BELOW: f32 = 150.0;
/// Width spring stiffness: settles in roughly 250 ms.
pub(crate) const SIDEBAR_WIDTH_OMEGA: f32 = 16.0;

/// Top toolbar height per workspace layout (outer, including margins).
pub(crate) fn toolbar_height(layout: crate::style::WorkspaceLayout) -> f32 {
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
pub(crate) fn sidebar_target_width(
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
pub(crate) fn sidebar_section_title(ui: &mut egui::Ui, title: &str) {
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
pub(crate) struct SidebarRowStyle<'a> {
    pub(crate) spec: &'a crate::style::StyleSpec,
    pub(crate) tokens: &'a crate::style::ResolvedStyleTokens,
    /// Row corner radius (`inner_radius(panel_radius, pad)` inside a floating panel).
    pub(crate) radius: f32,
    /// Draw as a compact icon-rail row.
    pub(crate) rail: bool,
}

/// One sidebar row. Expanded: 14 px icon + label. Rail: >= 28x28 monogram tile with a tooltip.
/// The active row uses the optical row highlight; keyboard focus draws a 2 px ring.
pub(crate) fn sidebar_nav_row(
    ui: &mut egui::Ui,
    title: &str,
    icon: crate::rail_icons::RailIcon,
    selected: bool,
    accent: Color32,
    row: SidebarRowStyle<'_>,
) -> egui::Response {
    let is_dark = ui.visuals().dark_mode;
    let h = if row.rail { 32.0 } else { 27.0 };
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
        let active_accent = row.tokens.chrome_accent;
        let bleed = if row.rail {
            0.0
        } else {
            row.spec.geometry.active_pill_bleed
        };
        let is_rack_btn =
            row.spec.widgets.nav_indicator == crate::style::NavIndicatorStyle::RackLedButton;
        if is_rack_btn && !row.rail {
            crate::style_painters::draw_rack_button_housing_for_spec(
                painter,
                rect,
                selected,
                resp.hovered(),
                row.spec,
                row.tokens,
            );
        } else if selected {
            let hl_painter = if bleed > 0.0 {
                painter.with_clip_rect(ui.clip_rect().expand2(Vec2::new(bleed, 0.0)))
            } else {
                painter.clone()
            };
            crate::style_painters::draw_optical_row_highlight(
                &hl_painter,
                rect,
                row.spec,
                row.tokens,
                bleed,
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
        let _ = accent;
        let icon_color = if selected && row.spec.widgets.nav_indicator.tints_active_icon() {
            active_accent
        } else {
            color
        };
        if row.rail {
            crate::rail_icons::paint_rail_icon(painter, icon, rect.center(), icon_color);
        } else if is_rack_btn {
            let font = if selected {
                crate::theme::spacing::font_semibold(14.0)
            } else {
                FontId::proportional(14.0)
            };
            let is_brass =
                row.spec.manifest.ambient_accent == crate::style::AmbientChromeAccent::BrassRivets;
            let display = if is_brass && !selected {
                title.to_string()
            } else {
                title.to_ascii_uppercase()
            };
            let fg = if selected {
                row.tokens.text_primary
            } else {
                row.tokens.text_secondary
            };
            let galley = painter.layout_no_wrap(display, font, fg);
            let pos = Pos2::new(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0);
            painter.with_clip_rect(rect).galley(pos, galley, fg);
        } else {
            let leading = if row.spec.widgets.nav_indicator
                == crate::style::NavIndicatorStyle::MinimalistDot
            {
                6.0
            } else {
                0.0
            };
            let icon_center = Pos2::new(rect.left() + 16.0 + leading, rect.center().y);
            crate::rail_icons::paint_rail_icon(painter, icon, icon_center, icon_color);
            let font = if selected {
                crate::theme::spacing::font_semibold(14.0)
            } else {
                FontId::proportional(14.0)
            };
            let galley = painter.layout_no_wrap(title.to_string(), font, color);
            let pos = Pos2::new(
                rect.left() + 34.0 + leading,
                rect.center().y - galley.size().y / 2.0,
            );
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
pub(crate) fn metric_value(m: &nexus_core::Metric<f64>) -> Option<f64> {
    match m.reading {
        nexus_core::MetricReading::Measured { value, .. } => Some(value),
        nexus_core::MetricReading::Unavailable(_) => None,
    }
}

/// Bento Studio load pill text, e.g. "CPU 33% · MEM 77%" ("--" when unavailable).
/// Monospace rendering supplies the slashed zero.
pub(crate) fn toolbar_load_text(cpu: Option<f64>, mem: Option<f64>) -> String {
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
pub(crate) fn toolbar_temp_text(temp_c: Option<f64>) -> Option<String> {
    temp_c
        .filter(|t| t.is_finite() && *t > 0.0)
        .map(|t| crate::style_painters::format_slashed_zero_telemetry(&format!("{t:.0}°C")))
}

/// A compact clickable monospace telemetry pill (>= 24 px tall, 2 px focus ring).
/// Text uses the contrast-solved `pill_fg` on `pill_bg`.
pub(crate) fn telemetry_pill(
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
pub(crate) fn paint_sidebar_toggle_glyph(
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

#[derive(Clone, PartialEq)]
pub(crate) struct CachedThemeSignature {
    pub(crate) display_mode: DisplayMode,
    pub(crate) instrument_style: nexus_core::InstrumentStyle,
    pub(crate) glass_preset: CrystalGlassPreset,
    pub(crate) custom_preset: Option<ThemePresetMetadata>,
    pub(crate) nexusglass_enabled: bool,
    pub(crate) display_saturation_bits: u32,
    pub(crate) system_is_dark: bool,
    pub(crate) density: Density,
    pub(crate) text_size_percent: u16,
    pub(crate) glass_alpha: u8,
    pub(crate) nexusglass_surface_wash: u8,
    pub(crate) accent: Color32,
    /// Wallpaper opacity floor quantized to 8 bits (`round(clamp(floor) * 255)`).
    pub(crate) opacity_floor_q: u8,
    pub(crate) ui_style: crate::style::UiStyle,
    pub(crate) workspace_layout: crate::style::WorkspaceLayout,
    pub(crate) instrument_style_override: crate::style::InstrumentStyleOverride,
    pub(crate) os_reduced_motion: bool,
    pub(crate) os_reduced_transparency: bool,
    pub(crate) on_battery: bool,
    pub(crate) window_focused: bool,
}

/// Quantizes the wallpaper opacity floor to the 8-bit value used for painting and caching.
pub(crate) fn quantize_opacity_floor(floor: f64) -> u8 {
    if floor.is_finite() {
        (floor.clamp(0.0, 1.0) * 255.0).round() as u8
    } else {
        0
    }
}

/// Native material hint matching a style's `GlassPreference`.
pub(crate) fn glass_material_hint(
    pref: crate::style::GlassPreference,
) -> nexus_glass::GlassMaterialHint {
    use crate::style::GlassPreference;
    use nexus_glass::GlassMaterialHint;
    match pref {
        GlassPreference::Preferred => GlassMaterialHint::Default,
        GlassPreference::Subtle => GlassMaterialHint::Sidebar,
        GlassPreference::AeroGloss => GlassMaterialHint::HudWindow,
        GlassPreference::Opaque => GlassMaterialHint::Opaque,
    }
}

/// Pure native glass configuration resolver used by runtime and unit tests.
///
/// Returns `GlassMaterialHint::Opaque` whenever the style demands opaque surfaces,
/// NexusGlass is disabled in user preferences, or OS Reduced Transparency is active,
/// ensuring `nexus-glass` shuts off capture and blur completely when glass is inactive.
pub(crate) fn glass_config_for_state(
    spec: &crate::style::StyleSpec,
    nexusglass_enabled: bool,
    reduced_transparency: bool,
) -> nexus_glass::GlassConfig {
    let material_hint = if spec.surface.glass_preference == crate::style::GlassPreference::Opaque
        || !nexusglass_enabled
        || reduced_transparency
    {
        nexus_glass::GlassMaterialHint::Opaque
    } else {
        glass_material_hint(spec.surface.glass_preference)
    };
    nexus_glass::GlassConfig {
        corner_radius: Some(spec.geometry.window_radius),
        material_hint,
    }
}

/// Native glass configuration for the active `UiStyle` and theme state.
pub(crate) fn glass_config_for_theme(
    theme: &crate::theme::ThemeEngine,
) -> nexus_glass::GlassConfig {
    let reduced = theme.os_reduced_transparency || crate::theme::os_prefers_reduced_transparency();
    glass_config_for_state(theme.ui_style.spec(), theme.nexusglass_enabled, reduced)
}

/// Resolves contrast-safe style tokens from the theme state and the environment inputs.
/// Every input read here must also be part of `CachedThemeSignature`.
pub(crate) fn resolve_theme_tokens(
    theme: &crate::theme::ThemeEngine,
    floor_q: u8,
    reduced_motion: bool,
    on_battery: bool,
    window_focused: bool,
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
        window_focused,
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

/// Requests from the Settings chrome card that need `&mut self` on the app.
pub(crate) enum ChromeAction {
    SetRate(u64),
    ToggleGaming,
    TogglePopout,
    ResetPopoutPosition,
    ResetConfirmations,
}

/// Formats the quiet single-line bottom health strip.
pub(crate) fn format_status_bar_text(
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

#[cfg(test)]
mod toolbar_sidebar_tests {
    use super::*;
    use crate::style::{StyleCategory, UiStyle, WorkspaceLayout};
    use crate::views::{Destination, GuiView};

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
        assert_eq!(seen.len(), 13);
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
                StyleCategory::Custom
            ]
        );
    }

    #[test]
    fn glass_config_for_theme_uses_opaque_when_style_disabled_or_reduced_transparency() {
        use nexus_glass::GlassMaterialHint;

        // Opaque styles always resolve to GlassMaterialHint::Opaque even when glass is enabled.
        for opaque_style in [
            UiStyle::Retro,
            UiStyle::SteamOs,
            UiStyle::Anime,
            UiStyle::Minimalist,
            UiStyle::SteamPunk,
        ] {
            let cfg = glass_config_for_state(opaque_style.spec(), true, false);
            assert_eq!(
                cfg.material_hint,
                GlassMaterialHint::Opaque,
                "{opaque_style:?} must force Opaque material hint"
            );
            assert_eq!(
                cfg.corner_radius,
                Some(opaque_style.spec().geometry.window_radius)
            );
        }

        // Disabled NexusGlass or reduced transparency forces Opaque on glass-capable styles.
        for glass_style in [
            UiStyle::MacOs27,
            UiStyle::Windows11,
            UiStyle::KdePlasma68,
            UiStyle::NexusModern,
            UiStyle::Windows7,
            UiStyle::WindowsVista,
            UiStyle::Jarvis,
            UiStyle::Sakura,
        ] {
            let off_cfg = glass_config_for_state(glass_style.spec(), false, false);
            assert_eq!(
                off_cfg.material_hint,
                GlassMaterialHint::Opaque,
                "{glass_style:?} with glass disabled must force Opaque"
            );
            let rt_cfg = glass_config_for_state(glass_style.spec(), true, true);
            assert_eq!(
                rt_cfg.material_hint,
                GlassMaterialHint::Opaque,
                "{glass_style:?} with reduced transparency must force Opaque"
            );
            let on_cfg = glass_config_for_state(glass_style.spec(), true, false);
            assert_ne!(
                on_cfg.material_hint,
                GlassMaterialHint::Opaque,
                "{glass_style:?} with active glass must select a translucent material hint"
            );
        }

        // ThemeEngine integration: disabled glass and os_reduced_transparency yield Opaque.
        let mut theme = crate::theme::ThemeEngine::new();
        theme.ui_style = UiStyle::NexusModern;
        theme.nexusglass_enabled = false;
        theme.os_reduced_transparency = false;
        assert_eq!(
            glass_config_for_theme(&theme).material_hint,
            GlassMaterialHint::Opaque
        );
        theme.nexusglass_enabled = true;
        theme.os_reduced_transparency = true;
        assert_eq!(
            glass_config_for_theme(&theme).material_hint,
            GlassMaterialHint::Opaque
        );
        theme.ui_style = UiStyle::Minimalist;
        theme.os_reduced_transparency = false;
        assert_eq!(
            glass_config_for_theme(&theme).material_hint,
            GlassMaterialHint::Opaque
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
            crate::rail_icons::rail_icon_for_view(GuiView::Dest(Destination::Summary)),
            crate::rail_icons::RailIcon::Dashboard
        );
        assert_eq!(
            crate::rail_icons::rail_icon_for_view(GuiView::Dest(Destination::Settings)),
            crate::rail_icons::RailIcon::Settings
        );
    }
}
