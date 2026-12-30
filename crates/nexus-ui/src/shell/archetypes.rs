//! `ShellChrome`: five reusable frame layout engines driven purely by `StyleManifest`
//! and `ResolvedStyleTokens` (zero `match spec.style` branches).
//!
//! Archetypes:
//! - `FloatingSidebar`: `MacOs27`, `NexusModern`, `Sakura`
//! - `DockedSidebar`: `Windows11`, `KdePlasma68`, `Windows7`, `WindowsVista`, `Minimalist`
//! - `TopConsoleNav`: `SteamOs`, `Jarvis` (4 hub tabs + secondary sub-tab strip)
//! - `HardwareRack`: `Retro`, `SteamPunk`
//! - `AngledDeck`: `Anime`
#![forbid(unsafe_code)]

use egui::{Align, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::rail_icons::{paint_rail_icon, rail_icon_for_view};
use crate::style::{
    AmbientChromeAccent, NavIndicatorStyle, ResolvedStyleTokens, SettingsEntryStyle,
    ShellArchetype, StyleSpec,
};
use crate::style_painters::{SurfacePainter, draw_focus_ring};
use crate::theme::spacing::{SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, font_semibold};
use crate::views::{Destination, GuiView};
use crate::widgets::kit::kit_sub_tab_strip;
use crate::widgets::motion::view_motion_key;

/// Collapsed icon-rail width for all sidebar archetypes below [`SHELL_AUTO_COLLAPSE_BELOW`].
pub const ARCHETYPE_RAIL_W: f32 = 58.0;
/// Viewport width threshold below which sidebar archetypes collapse to a 58 px icon rail.
pub const SHELL_AUTO_COLLAPSE_BELOW: f32 = 960.0;
/// Height of the bottom status/utility bar.
pub const UTILITY_STATUS_BAR_H: f32 = 28.0;
/// Height of the secondary sub-tab strip used by `TopConsoleNav`.
pub const TOP_SUB_NAV_H: f32 = 34.0;

/// Inputs required to compute one frame's shell geometry without reading global state.
#[derive(Debug, Clone, Copy)]
pub struct ShellFrameRequest {
    pub spec: &'static StyleSpec,
    pub active_view: GuiView,
    pub viewport_rect: Rect,
    pub sidebar_collapsed: bool,
    pub slideover_width: f32,
}

/// Frame geometry produced by [`compute_shell_layout`].
#[derive(Debug, Clone, Copy)]
pub struct ShellFrameLayout {
    pub archetype: ShellArchetype,
    pub nav_rect: Rect,
    pub sub_nav_rect: Option<Rect>,
    pub utility_bar_rect: Rect,
    pub content_rect: Rect,
    pub collapsed_to_rail: bool,
    pub rail_width: f32,
}

/// Returns `Some(hub_idx)` (`0..4`) in `GuiView::SIDEBAR_SECTIONS` containing `view`,
/// or `None` for out-of-hub destinations such as `Settings` or `Honesty`.
pub fn active_hub_for_view(view: GuiView) -> Option<usize> {
    for (hub_idx, (_, views)) in GuiView::SIDEBAR_SECTIONS.iter().enumerate() {
        if views.contains(&view) {
            return Some(hub_idx);
        }
    }
    None
}

/// Computes pure frame rects for any of the 5 `ShellArchetype`s.
pub fn compute_shell_layout(req: &ShellFrameRequest) -> ShellFrameLayout {
    let vp = req.viewport_rect;
    let archetype = req.spec.manifest.shell_archetype;
    let top_h = req
        .spec
        .geometry
        .top_bar_height
        .max(32.0)
        .min(vp.height() * 0.25);
    let util_h = UTILITY_STATUS_BAR_H.min(vp.height() * 0.15);

    let top_bar_rect = Rect::from_min_max(vp.min, Pos2::new(vp.right(), vp.top() + top_h));
    let utility_bar_rect = Rect::from_min_max(
        Pos2::new(vp.left(), (vp.bottom() - util_h).max(top_bar_rect.bottom())),
        vp.max,
    );
    let body_top = top_bar_rect.bottom();
    let body_bottom = utility_bar_rect.top();

    let (nav_rect, sub_nav_rect, main_rect, collapsed_to_rail) = match archetype {
        ShellArchetype::TopConsoleNav => {
            let sub_h = TOP_SUB_NAV_H.min((body_bottom - body_top).max(0.0));
            let sub_rect = Rect::from_min_max(
                Pos2::new(vp.left(), body_top),
                Pos2::new(vp.right(), body_top + sub_h),
            );
            let main = Rect::from_min_max(
                Pos2::new(vp.left(), sub_rect.bottom()),
                Pos2::new(vp.right(), body_bottom),
            );
            (top_bar_rect, Some(sub_rect), main, false)
        }
        ShellArchetype::FloatingSidebar
        | ShellArchetype::DockedSidebar
        | ShellArchetype::HardwareRack
        | ShellArchetype::AngledDeck => {
            let narrow = vp.width() < SHELL_AUTO_COLLAPSE_BELOW;
            let is_settings = req.active_view == GuiView::Dest(Destination::Settings);
            let collapsed = narrow || req.sidebar_collapsed || is_settings;
            let side_w = if collapsed {
                ARCHETYPE_RAIL_W
            } else {
                req.spec
                    .geometry
                    .sidebar_width
                    .clamp(ARCHETYPE_RAIL_W, (vp.width() * 0.35).max(ARCHETYPE_RAIL_W))
            };
            let inset = if archetype == ShellArchetype::FloatingSidebar && !collapsed {
                req.spec.geometry.sidebar_inset.max(6.0)
            } else {
                0.0
            };
            let outer_side_right = (vp.left() + side_w + inset * 2.0).min(vp.right());
            let nav = Rect::from_min_max(
                Pos2::new(vp.left() + inset, body_top + inset),
                Pos2::new(
                    (vp.left() + side_w + inset).min(vp.right()),
                    (body_bottom - inset).max(body_top + inset),
                ),
            );
            let main = Rect::from_min_max(
                Pos2::new(outer_side_right, body_top),
                Pos2::new(vp.right(), body_bottom),
            );
            (nav, None, main, collapsed)
        }
    };

    let content_rect = if req.slideover_width > 1.0 && main_rect.width() > 160.0 {
        let sw = req
            .slideover_width
            .clamp(0.0, (main_rect.width() * 0.55).max(0.0));
        let split_x = (main_rect.right() - sw).max(main_rect.left());
        Rect::from_min_max(main_rect.min, Pos2::new(split_x, main_rect.bottom()))
    } else {
        main_rect
    };

    ShellFrameLayout {
        archetype,
        nav_rect,
        sub_nav_rect,
        utility_bar_rect,
        content_rect,
        collapsed_to_rail,
        rail_width: ARCHETYPE_RAIL_W,
    }
}

/// Paints the static archetype frame accents behind a sidebar panel via `SurfacePainter`.
/// Zero `match spec.style` branches and zero continuous repaint loops.
pub fn paint_sidebar_archetype_chrome(
    painter: &egui::Painter,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    let sp = SurfacePainter::new(spec, tokens);
    painter.extend(sp.ambient_accent_shapes(rect));
    match spec.manifest.shell_archetype {
        ShellArchetype::FloatingSidebar => {}
        ShellArchetype::DockedSidebar => {
            let rule = Rect::from_min_max(Pos2::new(rect.right() - 1.0, rect.top()), rect.max);
            painter.extend(sp.divider_shapes(rule, true));
        }
        ShellArchetype::HardwareRack => {
            let bevel_rect =
                Rect::from_min_max(Pos2::new(rect.right() - 2.0, rect.top()), rect.max);
            if spec.manifest.ambient_accent == AmbientChromeAccent::BrassRivets {
                painter.rect_filled(bevel_rect, CornerRadius::ZERO, tokens.accent);
                painter.hline(
                    rect.x_range(),
                    rect.top() + 1.0,
                    Stroke::new(1.0, Color32::from_rgb(168, 100, 60)),
                );
            } else {
                painter.rect_filled(bevel_rect, CornerRadius::ZERO, tokens.bevel_dark);
                painter.hline(
                    rect.x_range(),
                    rect.top() + 1.0,
                    Stroke::new(1.0, tokens.bevel_light),
                );
            }
        }
        ShellArchetype::AngledDeck => {
            let edge = Rect::from_min_max(Pos2::new(rect.right() - 2.5, rect.top()), rect.max);
            painter.rect_filled(edge, CornerRadius::ZERO, tokens.accent);
            if rect.height() >= 80.0 {
                let slash = Rect::from_min_size(
                    Pos2::new(rect.right() - 3.5, rect.top() + 16.0),
                    Vec2::new(3.5, 24.0),
                );
                painter.rect_filled(slash, CornerRadius::ZERO, tokens.signal_accent);
            }
        }
        ShellArchetype::TopConsoleNav => {}
    }
}

/// Renders the `Settings` footer entry obeying `spec.manifest.settings_entry`.
///
/// - `IconPlusAppMenu` (`MacOs27`, `TopConsoleNav`): compact icon button (paired with App Menu and `Cmd/Ctrl+,`).
/// - `PinnedLabeledRow`: labeled pinned `Settings` row on sidebar OS and rack styles.
pub fn render_settings_entry_button(
    ui: &mut egui::Ui,
    selected: bool,
    compact_icon_only: bool,
    accent: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let icon_only =
        compact_icon_only || spec.manifest.settings_entry == SettingsEntryStyle::IconPlusAppMenu;
    let size = if icon_only {
        Vec2::new(ui.available_width().clamp(28.0, 42.0), 30.0)
    } else {
        Vec2::new(ui.available_width().max(28.0), 28.0)
    };
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open Settings");
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, "Settings"));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let is_rack_btn = spec.widgets.nav_indicator == NavIndicatorStyle::RackLedButton;
        if is_rack_btn && !icon_only {
            crate::style_painters::draw_rack_button_housing_for_spec(
                painter,
                rect,
                selected,
                resp.hovered(),
                spec,
                tokens,
            );
        } else if selected {
            let sp = SurfacePainter::new(spec, tokens);
            let bleed = if icon_only {
                0.0
            } else {
                spec.geometry.active_pill_bleed
            };
            let hl_painter = if bleed > 0.0 {
                painter.with_clip_rect(ui.clip_rect().expand2(Vec2::new(bleed, 0.0)))
            } else {
                painter.clone()
            };
            hl_painter.extend(sp.active_pill_bleed_shapes(rect, bleed));
        } else if resp.hovered() {
            painter.rect_filled(
                rect,
                CornerRadius::same(spec.geometry.control_radius.round().clamp(0.0, 255.0) as u8),
                Color32::from_rgba_unmultiplied(
                    tokens.border.r(),
                    tokens.border.g(),
                    tokens.border.b(),
                    45,
                ),
            );
        }
        let fg = if selected && spec.widgets.nav_indicator.tints_active_icon() {
            accent
        } else {
            tokens.text_primary
        };
        let icon = rail_icon_for_view(GuiView::Dest(Destination::Settings));
        if icon_only {
            paint_rail_icon(painter, icon, rect.center(), fg);
        } else if is_rack_btn {
            let is_brass = spec.manifest.ambient_accent == AmbientChromeAccent::BrassRivets;
            let lbl = if is_brass && !selected {
                "Settings"
            } else {
                "SETTINGS"
            };
            painter.text(
                Pos2::new(rect.left() + 26.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                lbl,
                if selected {
                    font_semibold(TEXT_BODY)
                } else {
                    FontId::proportional(TEXT_BODY)
                },
                if selected {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
            );
        } else {
            let leading = if spec.widgets.nav_indicator == NavIndicatorStyle::MinimalistDot {
                6.0
            } else {
                0.0
            };
            let icon_center = Pos2::new(rect.left() + 16.0 + leading, rect.center().y);
            paint_rail_icon(painter, icon, icon_center, fg);
            painter.text(
                Pos2::new(rect.left() + 34.0 + leading, rect.center().y),
                egui::Align2::LEFT_CENTER,
                "Settings",
                if selected {
                    font_semibold(TEXT_BODY)
                } else {
                    FontId::proportional(TEXT_BODY)
                },
                tokens.text_primary,
            );
        }
        if resp.has_focus() {
            draw_focus_ring(painter, rect, spec.geometry.control_radius, tokens);
        }
    }
    resp
}

/// Renders the two-tier `TopConsoleNav` hub strip (4 hubs from `GuiView::SIDEBAR_SECTIONS`)
/// plus its compact secondary sub-tab strip so 17 views never overflow at `1024-1280 px`.
///
/// Returns `Some(view)` when the user selects a new destination.
pub fn render_top_console_nav(
    ui: &mut egui::Ui,
    active_view: GuiView,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> Option<GuiView> {
    let mut selected_view = None;
    let active_hub_opt = active_hub_for_view(active_view);
    let view_key = view_motion_key(active_view);

    let hub_labels: [&str; 4] = [
        GuiView::SIDEBAR_SECTIONS[0].0,
        GuiView::SIDEBAR_SECTIONS[1].0,
        GuiView::SIDEBAR_SECTIONS[2].0,
        GuiView::SIDEBAR_SECTIONS[3].0,
    ];
    let mut chosen_hub = active_hub_opt.unwrap_or(0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = SPACE_SM;
        if let Some(_hub) = active_hub_opt {
            if kit_sub_tab_strip(
                ui,
                "top_console_hubs",
                view_key,
                &hub_labels,
                &mut chosen_hub,
                spec,
                tokens,
                reduced_motion,
            ) && let Some(&first_view) = GuiView::SIDEBAR_SECTIONS[chosen_hub].1.first()
            {
                selected_view = Some(first_view);
            }
        } else {
            // Out-of-hub view (e.g. Settings): render all 4 hubs unselected so clicking any hub
            // (including Hub 0) returns cleanly to that hub without kicking the user out on idle.
            for (idx, hub_lbl) in hub_labels.iter().enumerate() {
                if crate::widgets::kit::kit_button(
                    ui,
                    hub_lbl,
                    crate::widgets::kit::KitButtonKind::Ghost,
                    0.0,
                    spec,
                    tokens,
                )
                .clicked()
                    && let Some(&first_view) = GuiView::SIDEBAR_SECTIONS[idx].1.first()
                {
                    selected_view = Some(first_view);
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let settings_sel = active_view == GuiView::Dest(Destination::Settings);
            if render_settings_entry_button(
                ui,
                settings_sel,
                true,
                tokens.chrome_accent,
                spec,
                tokens,
            )
            .clicked()
            {
                selected_view = Some(GuiView::Dest(Destination::Settings));
            }
        });
    });

    if active_hub_opt.is_some() {
        ui.add_space(SPACE_XS);
        let hub_views = GuiView::SIDEBAR_SECTIONS[chosen_hub].1;
        let sub_labels: Vec<&str> = hub_views.iter().map(|v| v.title()).collect();
        let mut chosen_sub = hub_views
            .iter()
            .position(|&v| v == active_view)
            .unwrap_or(0);
        ui.horizontal(|ui| {
            let sub_changed = kit_sub_tab_strip(
                ui,
                ("top_console_sub", chosen_hub),
                view_key,
                &sub_labels,
                &mut chosen_sub,
                spec,
                tokens,
                reduced_motion,
            );
            if sub_changed
                && selected_view.is_none()
                && let Some(&v) = hub_views.get(chosen_sub)
                && v != active_view
            {
                selected_view = Some(v);
            }
        });
    }
    selected_view
}

fn draw_shortcut_hint_pill(
    ui: &mut egui::Ui,
    keycap: &str,
    label: &str,
    console_style: bool,
    tokens: &ResolvedStyleTokens,
) {
    let key_fg = if console_style {
        tokens.window_fill
    } else {
        tokens.text_accent
    };
    let key_bg = if console_style {
        tokens.focus_ring
    } else {
        Color32::from_rgba_unmultiplied(tokens.accent.r(), tokens.accent.g(), tokens.accent.b(), 36)
    };
    let key_border = if console_style {
        tokens.focus_ring
    } else {
        tokens.accent
    };
    let radius = if console_style {
        CornerRadius::same(99)
    } else {
        CornerRadius::same(2)
    };
    let key_galley =
        ui.painter()
            .layout_no_wrap(keycap.to_owned(), FontId::monospace(TEXT_CAPTION), key_fg);
    let lbl_galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        font_semibold(TEXT_CAPTION),
        tokens.text_secondary,
    );
    let pad = Vec2::new(6.0, 2.0);
    let pill_sz = key_galley.size() + pad * 2.0;
    let gap = 5.0;
    let total_sz = Vec2::new(
        pill_sz.x + gap + lbl_galley.size().x,
        pill_sz.y.max(lbl_galley.size().y),
    );
    let (row_rect, _) = ui.allocate_exact_size(total_sz, Sense::hover());
    if ui.is_rect_visible(row_rect) {
        let pill_rect = Rect::from_min_size(
            Pos2::new(row_rect.left(), row_rect.center().y - pill_sz.y * 0.5),
            pill_sz,
        );
        ui.painter().rect_filled(pill_rect, radius, key_bg);
        ui.painter().rect_stroke(
            pill_rect,
            radius,
            Stroke::new(1.0, key_border),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(
            pill_rect.center() - key_galley.size() * 0.5,
            key_galley,
            key_fg,
        );
        let lbl_pos = Pos2::new(
            pill_rect.right() + gap,
            row_rect.center().y - lbl_galley.size().y * 0.5,
        );
        ui.painter()
            .galley(lbl_pos, lbl_galley, tokens.text_secondary);
    }
}

/// Renders the utility/status bar slot with optional shortcut hint glyphs on `TopConsoleNav`.
pub fn render_shell_utility_bar(
    ui: &mut egui::Ui,
    status_text: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    ui.horizontal(|ui| {
        ui.add_space(SPACE_MD);
        ui.add(
            egui::Label::new(
                RichText::new(status_text)
                    .font(FontId::proportional(TEXT_BODY))
                    .color(tokens.text_secondary),
            )
            .truncate(),
        );
        if spec.manifest.shell_archetype == ShellArchetype::TopConsoleNav {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(SPACE_MD);
                let (k_search, k_settings) = if cfg!(target_os = "macos") {
                    ("Cmd+K", "Cmd+,")
                } else {
                    ("Ctrl+K", "Ctrl+,")
                };
                match spec.manifest.ambient_accent {
                    AmbientChromeAccent::ConsoleFocusFrame => {
                        draw_shortcut_hint_pill(ui, k_settings, "Settings", true, tokens);
                        ui.add_space(SPACE_SM);
                        draw_shortcut_hint_pill(ui, k_search, "Search", true, tokens);
                    }
                    AmbientChromeAccent::HudCornerBrackets => {
                        draw_shortcut_hint_pill(ui, k_settings, "SETTINGS", false, tokens);
                        ui.add_space(SPACE_SM);
                        draw_shortcut_hint_pill(ui, k_search, "SEARCH", false, tokens);
                    }
                    _ => {
                        let hint = format!("{k_search} Search · {k_settings} Settings");
                        ui.label(
                            RichText::new(hint)
                                .font(font_semibold(TEXT_CAPTION))
                                .color(tokens.text_muted),
                        );
                    }
                }
            });
        }
    });
}

/// Renders custom Windows/Linux frameless caption controls inside the top-bar slot.
/// On macOS, native traffic lights remain owned by the OS and this returns `None`.
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub fn render_caption_controls(
    ui: &mut egui::Ui,
    maximized: bool,
    dark_mode: bool,
    icon_color: Color32,
    close_tip: &str,
) -> (egui::Response, egui::Response, egui::Response) {
    use crate::frameless_chrome::{CaptionKind, draw_caption_button};
    let prev_gap = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    let close_resp =
        draw_caption_button(ui, CaptionKind::Close, dark_mode, icon_color).on_hover_text(close_tip);
    let max_resp = draw_caption_button(
        ui,
        CaptionKind::Maximize { maximized },
        dark_mode,
        icon_color,
    )
    .on_hover_text(if maximized { "Restore" } else { "Maximize" });
    let min_resp = draw_caption_button(ui, CaptionKind::Minimize, dark_mode, icon_color)
        .on_hover_text("Minimize");
    ui.spacing_mut().item_spacing.x = prev_gap;
    (min_resp, max_resp, close_resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
    use nexus_core::DisplayMode;

    fn sample_style_for(archetype: ShellArchetype) -> UiStyle {
        match archetype {
            ShellArchetype::FloatingSidebar => UiStyle::MacOs27,
            ShellArchetype::DockedSidebar => UiStyle::Windows11,
            ShellArchetype::TopConsoleNav => UiStyle::SteamOs,
            ShellArchetype::HardwareRack => UiStyle::Retro,
            ShellArchetype::AngledDeck => UiStyle::Anime,
        }
    }

    fn tokens_for(style: UiStyle) -> (&'static StyleSpec, ResolvedStyleTokens) {
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        (style.spec(), tokens)
    }

    #[test]
    fn all_five_shell_archetypes_render_at_1280x800_and_900x700_narrow_collapse() {
        let ctx = egui::Context::default();
        for archetype in ShellArchetype::ALL {
            let style = sample_style_for(archetype);
            let (spec, tokens) = tokens_for(style);

            for (w, h, expect_narrow_rail) in [(1280.0, 800.0, false), (900.0, 700.0, true)] {
                let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
                let req = ShellFrameRequest {
                    spec,
                    active_view: GuiView::Dest(Destination::Processes),
                    viewport_rect: vp,
                    sidebar_collapsed: false,
                    slideover_width: 0.0,
                };
                let layout = compute_shell_layout(&req);
                assert_eq!(layout.archetype, archetype);
                assert!(layout.content_rect.width() > 200.0);
                assert!(layout.content_rect.height() > 200.0);
                assert!(layout.utility_bar_rect.height() >= UTILITY_STATUS_BAR_H);

                if archetype == ShellArchetype::TopConsoleNav {
                    assert!(layout.sub_nav_rect.is_some());
                    assert!(!layout.collapsed_to_rail);
                } else {
                    assert!(layout.sub_nav_rect.is_none());
                    assert_eq!(layout.collapsed_to_rail, expect_narrow_rail);
                    if expect_narrow_rail {
                        assert!((layout.nav_rect.width() - ARCHETYPE_RAIL_W).abs() < 1e-3);
                    }
                }

                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(vp),
                        ..Default::default()
                    },
                    |ui| {
                        if archetype == ShellArchetype::TopConsoleNav {
                            let _ =
                                render_top_console_nav(ui, req.active_view, spec, &tokens, true);
                        } else {
                            paint_sidebar_archetype_chrome(
                                ui.painter(),
                                layout.nav_rect,
                                spec,
                                &tokens,
                            );
                            let _ = render_settings_entry_button(
                                ui,
                                false,
                                layout.collapsed_to_rail,
                                tokens.accent,
                                spec,
                                &tokens,
                            );
                        }
                        render_shell_utility_bar(ui, "Native providers healthy", spec, &tokens);
                    },
                );
                out.textures_delta.clear();
            }
        }
    }

    #[test]
    fn top_console_nav_hubs_never_overflow_at_1024_or_1280() {
        let ctx = egui::Context::default();
        for style in [UiStyle::SteamOs, UiStyle::Jarvis] {
            let (spec, tokens) = tokens_for(style);
            for width in [1024.0_f32, 1280.0_f32] {
                let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 768.0));
                for (_, views) in GuiView::SIDEBAR_SECTIONS {
                    let view = views[0];
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(vp),
                            ..Default::default()
                        },
                        |ui| {
                            let inner = ui.scope(|ui| {
                                let _ = render_top_console_nav(ui, view, spec, &tokens, true);
                            });
                            assert!(
                                inner.response.rect.width() <= width + 1.0,
                                "{style:?} overflowed at {width}px: {}",
                                inner.response.rect.width()
                            );
                        },
                    );
                    out.textures_delta.clear();
                }
            }
        }
    }

    #[test]
    fn top_console_nav_stays_on_settings_without_redirect() {
        let ctx = egui::Context::default();
        let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 768.0));
        for style in [UiStyle::SteamOs, UiStyle::Jarvis] {
            let (spec, tokens) = tokens_for(style);
            assert_eq!(
                active_hub_for_view(GuiView::Dest(Destination::Settings)),
                None
            );
            let mut nav_out = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(vp),
                    ..Default::default()
                },
                |ui| {
                    nav_out = render_top_console_nav(
                        ui,
                        GuiView::Dest(Destination::Settings),
                        spec,
                        &tokens,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            assert_eq!(
                nav_out, None,
                "{style:?} must stay on Settings without auto-redirecting to hub 0"
            );
        }
    }

    #[test]
    fn settings_entry_parity_matches_manifest() {
        assert_eq!(
            UiStyle::MacOs27.manifest().settings_entry,
            SettingsEntryStyle::IconPlusAppMenu
        );
        assert_eq!(
            UiStyle::SteamOs.manifest().settings_entry,
            SettingsEntryStyle::IconPlusAppMenu
        );
        assert_eq!(
            UiStyle::Jarvis.manifest().settings_entry,
            SettingsEntryStyle::IconPlusAppMenu
        );
        for style in [
            UiStyle::Windows11,
            UiStyle::KdePlasma68,
            UiStyle::NexusModern,
            UiStyle::Windows7,
            UiStyle::WindowsVista,
            UiStyle::Retro,
            UiStyle::Anime,
            UiStyle::Minimalist,
            UiStyle::Sakura,
            UiStyle::SteamPunk,
        ] {
            assert_eq!(
                style.manifest().settings_entry,
                SettingsEntryStyle::PinnedLabeledRow,
                "{style:?}"
            );
        }
    }

    #[test]
    fn batch_c_glass_hints_and_archetype_chrome() {
        use crate::shell::glass_config_for_state;
        use nexus_glass::GlassMaterialHint;

        assert_eq!(
            glass_config_for_state(UiStyle::Anime.spec(), true, false).material_hint,
            GlassMaterialHint::Opaque
        );
        assert_eq!(
            glass_config_for_state(UiStyle::SteamPunk.spec(), true, false).material_hint,
            GlassMaterialHint::Opaque
        );
        assert_ne!(
            glass_config_for_state(UiStyle::Sakura.spec(), true, false).material_hint,
            GlassMaterialHint::Opaque
        );
        assert_eq!(
            glass_config_for_state(UiStyle::Sakura.spec(), true, true).material_hint,
            GlassMaterialHint::Opaque
        );
    }

    #[test]
    fn five_archetypes_full_18_view_sweep_at_1280x800() {
        use crate::settings_views::{SettingsTab, SettingsViewCtx, draw_settings_view};
        use crate::theme::ThemeEngine;
        use crate::views::connections::draw_connections_view;
        use crate::views::dashboard::{DashInputs, draw_dashboard_blueprint_body};
        use crate::views::drivers::draw_drivers_view;
        use crate::views::installed_apps::draw_installed_apps_view;
        use crate::views::platform_cache::{
            PlatformDataCache, SensorAndAiSettings, SysInfoCategory,
        };
        use crate::views::power::draw_power_and_freq_view;
        use crate::views::sensors::render_hardware_architecture_view_for_platform;
        use crate::views::services::draw_services_view;
        use crate::views::startup::draw_startup_view;
        use crate::views::system_info::draw_system_info_and_health_view;
        use crate::views::users::draw_users_view;
        use crate::views::wireless_radar::draw_wireless_radar_view;
        use crate::widgets::kit::{
            KitRowAction, KitTableColumn, kit_sub_tab_strip, kit_table_header, kit_table_row,
        };
        use nexus_automation::{
            AutoBalanceService, IdleThrottleService, PerformanceProfileService, QuietHoursService,
        };
        use nexus_core::{
            ConnectionProtocol, DriverEntry, DriverKind, DriverScope, DriverState, HostPlatform,
            InstalledAppEntry, LanRadarReport, Metric, MetricProvenance, MetricQuality,
            NetworkConnectionEntry, ServiceEntry, ServiceStartType, ServiceState, SourceId,
            StartupItem, StartupItemType, SystemHardwareSummary, SystemSnapshot, TcpState,
            UserSessionEntry, VolumeSpaceSummary, WirelessScanReport,
        };
        use std::sync::{Arc, Mutex};

        let reps = [
            UiStyle::MacOs27,   // FloatingSidebar
            UiStyle::Windows11, // DockedSidebar
            UiStyle::SteamOs,   // TopConsoleNav
            UiStyle::Retro,     // HardwareRack
            UiStyle::Anime,     // AngledDeck
        ];
        assert_eq!(reps.len(), ShellArchetype::ALL.len());

        let mut all_views: Vec<GuiView> = GuiView::ALL_SIDEBAR.to_vec();
        all_views.push(GuiView::Dest(Destination::Settings));
        assert_eq!(all_views.len(), 18);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let now_ns = 1_000_000_000;
        let prov = MetricProvenance {
            source: SourceId(1),
            unit_tag: None,
            sampled_at_ns: now_ns,
            window_ns: 1_000_000_000,
            quality: MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let mut snap = SystemSnapshot::new_empty(1, now_ns);
        snap.system.cpu_percent = Metric::measured(24.0, prov);
        snap.system.mem_used_percent = Metric::measured(57.5, prov);
        snap.system.mem_used_bytes = Metric::measured(18.4 * 1024.0 * 1024.0 * 1024.0, prov);
        snap.system.mem_total_bytes = Metric::measured(32.0 * 1024.0 * 1024.0 * 1024.0, prov);
        let cpu_hist = crate::faces::CompressedHistoryGraph::new(32);
        let mem_hist = crate::faces::CompressedHistoryGraph::new(32);
        let wifi_slot: Arc<Mutex<Option<WirelessScanReport>>> = Arc::new(Mutex::new(None));
        let lan_slot: Arc<Mutex<Option<LanRadarReport>>> = Arc::new(Mutex::new(None));

        for style in reps {
            let (spec, tokens) = tokens_for(style);
            let ctx = egui::Context::default();
            ctx.set_visuals(if style.manifest().paired_preset.metadata().is_dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            crate::desktop_views::publish_ui_style(&ctx, style, tokens);

            let mut cache = PlatformDataCache::new();
            cache.apps_loading = true;
            cache.drivers_loading = true;
            cache.wifi_scanning = true;
            cache.lan_scanning = true;
            cache.services.push(ServiceEntry {
                name: "com.nexus.test".into(),
                display_name: "Nexus Test".into(),
                description: "Synthetic service".into(),
                state: ServiceState::Running,
                start_type: ServiceStartType::Automatic,
                pid: Some(1234),
                binary_path: "/usr/bin/true".into(),
                user_account: "tester".into(),
            });
            cache.startup_items.push(StartupItem {
                name: "TestAgent".into(),
                command: "/Applications/Test.app".into(),
                publisher: "Nexus".into(),
                location: "User".into(),
                is_enabled: true,
                run_at_load: true,
                item_type: StartupItemType::LaunchAgent,
                user_writable: true,
            });
            cache.connections.push(NetworkConnectionEntry {
                protocol: ConnectionProtocol::Tcp4,
                local_address: "127.0.0.1".into(),
                local_port: 8080,
                remote_address: "192.0.2.1".into(),
                remote_port: 443,
                state: TcpState::Established,
                pid: Some(101),
                process_key: None,
                process_name: "nexus".into(),
                rx_bytes: Some(1024),
                tx_bytes: Some(512),
            });
            cache.users.push(UserSessionEntry {
                username: "tester".into(),
                tty: "console".into(),
                host: "local".into(),
                login_time: "09:00".into(),
                state: "Active".into(),
                pid: Some(100),
            });
            cache.installed_apps.push(InstalledAppEntry {
                name: "Nexus Test".into(),
                version: "1.0".into(),
                bundle_id: "com.nexus.test".into(),
                path: "/Applications/Nexus.app".into(),
                size_bytes: Some(1024 * 1024),
            });
            cache.drivers.push(DriverEntry {
                index: 1,
                name: "com.apple.driver.test".into(),
                version: "1.0".into(),
                loaded: true,
                address: "0x0".into(),
                size_bytes: 4096,
                kind: DriverKind::KernelExtension,
                scope: DriverScope::AppleSystem,
                state: DriverState::Loaded,
                uuid: None,
                dependencies: Vec::new(),
                bundle_path: None,
            });
            cache.volumes.push(VolumeSpaceSummary {
                mount_point: "/".into(),
                filesystem: "APFS".into(),
                total_bytes: Metric::measured(1_000_000_000_000.0, prov),
                used_bytes: Metric::measured(420_000_000_000.0, prov),
                available_bytes: Metric::measured(580_000_000_000.0, prov),
                used_percent: Metric::measured(42.0, prov),
            });
            let hw = SystemHardwareSummary {
                hostname: "sweep-host".into(),
                os_name: "macOS".into(),
                os_version: "15.0".into(),
                architecture: "arm64".into(),
                chip_model: "Apple Silicon".into(),
                physical_cores: 10,
                logical_cores: 10,
                p_cores: 6,
                e_cores: 4,
                perf_levels: Vec::new(),
                l2_cache_kb: 16384,
                l3_cache_kb: 0,
                total_ram_bytes: 32 * 1024 * 1024 * 1024,
                gpu_model: "Integrated GPU".into(),
                gpu_cores: Some(16),
                firmware_version: "1.0".into(),
            };
            cache.hardware = Some(std::borrow::Cow::Owned(hw.clone()));

            let mut theme = ThemeEngine::new();
            theme.ui_style = style;
            theme.glass_preset = style.manifest().paired_preset;
            theme.sync_instrument_style();
            let mut active_tab = SettingsTab::GlassAndEffects;
            let mut wheel = crate::desktop_views::ColorWheelState::new();
            let mut custom_presets = Vec::new();
            let mut preset_json = String::new();
            let mut quiet_hours = QuietHoursService::default();
            let mut autobalance = AutoBalanceService::default();
            let mut idle_throttle = IdleThrottleService::default();
            let mut auto_exec = false;
            let mut cpu_t = 95.0;
            let mut mem_t = 90.0;
            let mut temp_t = 105.0;
            let mut disk_t = 95.0;
            let mut webhook = String::new();
            let rt_state = crate::desktop_views::AutomationRuntimeState::default();
            let mut remote_srv = None;
            let mut allow_cgnat = false;
            let mut adv_bonjour = false;
            let mut sensor_ai = SensorAndAiSettings::default();
            let mut status = String::new();
            let mut replay_welcome = false;
            let mut sleep_preventing = false;
            let mut perf_profiles = PerformanceProfileService::default();
            let mut sysinfo_cat = SysInfoCategory::default();

            for &view in &all_views {
                let req = ShellFrameRequest {
                    spec,
                    active_view: view,
                    viewport_rect: vp,
                    sidebar_collapsed: false,
                    slideover_width: 0.0,
                };
                let layout = compute_shell_layout(&req);
                assert!(layout.content_rect.width() > 400.0);
                assert!(layout.content_rect.height() > 400.0);

                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(vp),
                        ..Default::default()
                    },
                    |ui| {
                        // Frame shell chrome matching the active archetype.
                        if layout.archetype == ShellArchetype::TopConsoleNav {
                            egui::Panel::top("sweep_top").show(ui, |ui| {
                                let _ = render_top_console_nav(ui, view, spec, &tokens, true);
                            });
                        } else {
                            egui::Panel::left("sweep_side")
                                .exact_size(layout.nav_rect.width().max(ARCHETYPE_RAIL_W))
                                .show(ui, |ui| {
                                    paint_sidebar_archetype_chrome(
                                        ui.painter(),
                                        ui.max_rect(),
                                        spec,
                                        &tokens,
                                    );
                                    let _ = render_settings_entry_button(
                                        ui,
                                        view == GuiView::Dest(Destination::Settings),
                                        layout.collapsed_to_rail,
                                        tokens.chrome_accent,
                                        spec,
                                        &tokens,
                                    );
                                });
                        }
                        egui::Panel::bottom("sweep_util")
                            .exact_size(UTILITY_STATUS_BAR_H)
                            .show(ui, |ui| {
                                render_shell_utility_bar(ui, "Sweep OK", spec, &tokens);
                            });
                        egui::CentralPanel::default().show(ui, |ui| match view {
                            GuiView::Dest(Destination::Summary) => {
                                let inp = DashInputs {
                                    snap: &snap,
                                    cpu_history: &cpu_hist,
                                    mem_history: &mem_hist,
                                    spec,
                                    tokens: &tokens,
                                    instrument: crate::style::InstrumentStyleOverride::Auto
                                        .resolve(style),
                                    instrument_override:
                                        crate::style::InstrumentStyleOverride::Auto,
                                    reduced_motion: true,
                                    accent: tokens.chrome_accent,
                                    top_cpu: &[],
                                    volume: Some((1000.0e9, 580.0e9)),
                                    on_battery: false,
                                    npu_label: "NPU",
                                    health_score: Some(96.0),
                                    health_level: Some(nexus_core::HealthLevel::Excellent),
                                    host_summary: "Sweep Host",
                                };
                                let _ = draw_dashboard_blueprint_body(ui, &inp);
                            }
                            GuiView::Dest(Destination::Services) => {
                                draw_services_view(ui, &mut cache, &mut status, tokens.accent);
                            }
                            GuiView::Dest(Destination::Startup) => {
                                draw_startup_view(ui, &mut cache, &mut status, tokens.accent);
                            }
                            GuiView::Dest(Destination::Connections) => {
                                draw_connections_view(
                                    ui,
                                    &mut cache,
                                    tokens.accent,
                                    spec,
                                    &tokens,
                                    true,
                                );
                            }
                            GuiView::WirelessRadar => {
                                draw_wireless_radar_view(
                                    ui,
                                    &mut cache,
                                    &wifi_slot,
                                    &lan_slot,
                                    tokens.accent,
                                    spec,
                                    &tokens,
                                    true,
                                );
                            }
                            GuiView::Dest(Destination::AppleSilicon) => {
                                render_hardware_architecture_view_for_platform(
                                    ui,
                                    &snap,
                                    Some(&hw),
                                    HostPlatform::current(),
                                    tokens.accent,
                                );
                            }
                            GuiView::Dest(Destination::SystemInfo) => {
                                let _ = draw_system_info_and_health_view(
                                    ui,
                                    &snap,
                                    &mut cache,
                                    &[],
                                    &mut sysinfo_cat,
                                    &wifi_slot,
                                    tokens.accent,
                                );
                            }
                            GuiView::Dest(Destination::Users) => {
                                draw_users_view(ui, &mut cache, tokens.accent);
                            }
                            GuiView::Dest(Destination::InstalledApps) => {
                                let _ = draw_installed_apps_view(ui, &mut cache, tokens.accent);
                            }
                            GuiView::Dest(Destination::Drivers) => {
                                draw_drivers_view(ui, &mut cache, tokens.accent);
                            }
                            GuiView::Dest(Destination::PowerAndFreq) => {
                                draw_power_and_freq_view(
                                    ui,
                                    &snap,
                                    &mut sleep_preventing,
                                    &mut perf_profiles,
                                    &mut status,
                                    tokens.accent,
                                    spec,
                                    &tokens,
                                    true,
                                );
                            }
                            GuiView::Dest(Destination::Settings) => {
                                let mut c = SettingsViewCtx {
                                    active_tab: &mut active_tab,
                                    theme: &mut theme,
                                    color_wheel: &mut wheel,
                                    saved_custom_presets: &mut custom_presets,
                                    preset_json_buf: &mut preset_json,
                                    quiet_hours: &mut quiet_hours,
                                    autobalance: &mut autobalance,
                                    idle_throttle: &mut idle_throttle,
                                    automation_auto_execute: &mut auto_exec,
                                    alerts_cpu_thresh: &mut cpu_t,
                                    alerts_mem_thresh: &mut mem_t,
                                    alerts_temp_thresh: &mut temp_t,
                                    alerts_disk_thresh: &mut disk_t,
                                    alerts_webhook_buf: &mut webhook,
                                    runtime_state: &rt_state,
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
                            }
                            // The remaining 6 views require &mut GuiApp for full state; verify
                            // their shell frame + shared WidgetKit strip/table primitives render cleanly.
                            GuiView::Dest(Destination::Performance)
                            | GuiView::Dest(Destination::Processes)
                            | GuiView::Dest(Destination::DiskSpace)
                            | GuiView::Dest(Destination::FlightRecorder)
                            | GuiView::Dest(Destination::Benchmarks)
                            | GuiView::Honesty => {
                                let mut tab = 0usize;
                                let _ = kit_sub_tab_strip(
                                    ui,
                                    ("sweep_sub", view.slug()),
                                    view_motion_key(view),
                                    &["Overview", "Details", "History"],
                                    &mut tab,
                                    spec,
                                    &tokens,
                                    true,
                                );
                                let cols = [
                                    KitTableColumn {
                                        label: "Name",
                                        width: 180.0,
                                        align: Align::Min,
                                    },
                                    KitTableColumn {
                                        label: "Value",
                                        width: 100.0,
                                        align: Align::Max,
                                    },
                                ];
                                let _ = kit_table_header(ui, &cols, spec, &tokens);
                                let _ = kit_table_row(
                                    ui,
                                    0,
                                    false,
                                    28.0,
                                    spec,
                                    &tokens,
                                    &[KitRowAction {
                                        label: "Info",
                                        tooltip: "Inspect",
                                    }],
                                    &[],
                                    |ui| {
                                        ui.label(view.title());
                                    },
                                );
                            }
                        });
                    },
                );
                out.textures_delta.clear();
                assert!(
                    !out.shapes.is_empty(),
                    "{style:?} / {view:?} emitted zero shapes"
                );
                for cs in &out.shapes {
                    let b = cs.shape.visual_bounding_rect();
                    if b.is_positive() {
                        assert!(
                            b.min.x.is_finite()
                                && b.min.y.is_finite()
                                && b.max.x.is_finite()
                                && b.max.y.is_finite(),
                            "{style:?} / {view:?} emitted non-finite rect {b:?}"
                        );
                    }
                }
            }
        }
    }
}
