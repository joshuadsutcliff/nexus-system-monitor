//! Non-blocking right-hand Slideover Host docked inside the main content region.
//!
//! Renders no blocking modal backdrop so primary list/table context remains visible and
//! clickable while inspecting records. Provides a compact header, prev/next arrows, close
//! (`X`) button, optional horizontal category tabs, and a critically damped open/close glide
//! salted by `(UiStyle, active_view)`.
#![forbid(unsafe_code)]

use egui::{
    Align, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::style::{ResolvedStyleTokens, StyleSpec};
use crate::style_painters::{SurfacePainter, draw_focus_ring};
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_CAPTION, TEXT_SECTION, font_semibold};
use crate::widgets::kit::{KIT_MIN_TARGET, kit_sub_tab_strip};
use crate::widgets::motion::{salted_motion_id, step_spring_track};

/// Default width of a docked inspector slideover.
pub const DEFAULT_SLIDEOVER_W: f32 = 340.0;

/// Persistent UI state for a slideover inspector instance.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SlideoverState {
    pub open: bool,
    pub active_tab: usize,
    pub anim_progress: f32,
    pub is_animating: bool,
    last_stepped_pass: Option<u64>,
}

/// Configuration for one frame of a non-blocking slideover inspector.
pub struct SlideoverConfig<'a> {
    pub id_salt: egui::Id,
    pub view_key: u64,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub width: f32,
    pub tabs: &'a [&'a str],
    pub can_prev: bool,
    pub can_next: bool,
    pub spec: &'static StyleSpec,
    pub tokens: &'a ResolvedStyleTokens,
    pub reduced_motion: bool,
}

/// Actions and geometry returned by the slideover host.
#[derive(Debug, Clone, Copy)]
pub struct SlideoverResponse {
    pub close_clicked: bool,
    pub prev_clicked: bool,
    pub next_clicked: bool,
    pub tab_changed: Option<usize>,
    pub rect: Rect,
    pub visible: bool,
    pub animating: bool,
}

impl SlideoverResponse {
    fn hidden() -> Self {
        Self {
            close_clicked: false,
            prev_clicked: false,
            next_clicked: false,
            tab_changed: None,
            rect: Rect::NOTHING,
            visible: false,
            animating: false,
        }
    }
}

/// Computes the docked slideover width for a given open progress (`0..=1`) and host width.
#[inline]
pub fn slideover_effective_width(host_w: f32, target_w: f32, progress: f32) -> f32 {
    if !host_w.is_finite() || !target_w.is_finite() || !progress.is_finite() {
        return 0.0;
    }
    let max_w = (host_w * 0.55).max(0.0);
    let desired = target_w.clamp(220.0, max_w.max(220.0)).min(host_w.max(0.0));
    (desired * progress.clamp(0.0, 1.0)).max(0.0)
}

/// Advances the slideover spring in `ctx` temp memory using a style/view-salted ID.
/// Idempotent within the same egui pass so split-rect callers never double-step.
pub fn step_slideover_progress(
    ctx: &egui::Context,
    state: &mut SlideoverState,
    cfg: &SlideoverConfig<'_>,
) -> (f32, bool) {
    let pass = ctx.cumulative_pass_nr();
    if state.last_stepped_pass == Some(pass) {
        return (state.anim_progress, state.is_animating);
    }
    state.last_stepped_pass = Some(pass);
    let target = if state.open { 1.0 } else { 0.0 };
    let id = salted_motion_id(cfg.id_salt, cfg.spec.style, cfg.view_key, "slideover");
    let dt = ctx.input(|i| i.stable_dt);
    let (progress, busy) = step_spring_track(
        ctx,
        id,
        target,
        cfg.spec.manifest.motion_profile.slideover_omega,
        dt,
        cfg.reduced_motion,
    );
    state.anim_progress = progress;
    state.is_animating = busy;
    (progress, busy)
}

/// Renders the non-blocking slideover docked to the right edge of `host_rect` without any
/// modal backdrop. Returns the remaining `content_rect` implicitly via `host_rect.max.x - eff_w`.
pub fn show_slideover_in_rect(
    ui: &mut egui::Ui,
    host_rect: Rect,
    state: &mut SlideoverState,
    cfg: &SlideoverConfig<'_>,
    add_body: impl FnOnce(&mut egui::Ui, usize),
) -> SlideoverResponse {
    if host_rect.width() <= 0.0 || host_rect.height() <= 0.0 {
        return SlideoverResponse::hidden();
    }
    let (progress, animating) = step_slideover_progress(ui.ctx(), state, cfg);
    if !state.open && progress <= 0.001 {
        return SlideoverResponse::hidden();
    }

    let eff_w = slideover_effective_width(host_rect.width(), cfg.width, progress);
    if eff_w < 1.0 {
        return SlideoverResponse::hidden();
    }
    let full_w = slideover_effective_width(host_rect.width(), cfg.width, 1.0).max(1.0);
    // Visible clipped slice on the right side of `host_rect`.
    let visible_rect = Rect::from_min_max(
        Pos2::new(
            (host_rect.right() - eff_w).max(host_rect.left()),
            host_rect.top(),
        ),
        host_rect.max,
    );
    // Full inner panel slides rightward on close without reflowing inner text.
    let panel_rect = Rect::from_min_size(
        Pos2::new(visible_rect.left(), host_rect.top()),
        Vec2::new(full_w, host_rect.height()),
    );

    let sp = SurfacePainter::new(cfg.spec, cfg.tokens);
    let mut panel_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(cfg.id_salt.with("slideover_body"))
            .max_rect(panel_rect)
            .layout(egui::Layout::top_down(Align::Min)),
    );
    panel_ui.set_clip_rect(panel_ui.clip_rect().intersect(visible_rect));

    let painter = panel_ui.painter().clone();
    painter.extend(sp.popover_frame_shapes(panel_rect));
    painter.extend(sp.divider_shapes(
        Rect::from_min_max(
            panel_rect.left_top(),
            Pos2::new(panel_rect.left() + 1.0, panel_rect.bottom()),
        ),
        true,
    ));

    let mut close_clicked = false;
    let mut prev_clicked = false;
    let mut next_clicked = false;
    let mut tab_changed = None;

    let inner_rect = panel_rect.shrink2(Vec2::new(SPACE_SM + 2.0, SPACE_SM));
    let mut body_ui = panel_ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner_rect)
            .layout(egui::Layout::top_down(Align::Min)),
    );
    body_ui.set_clip_rect(body_ui.clip_rect().intersect(visible_rect));

    // Compact header with title, optional subtitle, prev/next arrows, and close (`X`).
    body_ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 96.0).max(60.0));
            ui.add(
                egui::Label::new(
                    RichText::new(cfg.title)
                        .font(font_semibold(TEXT_SECTION))
                        .color(cfg.tokens.text_primary),
                )
                .truncate(),
            );
            if let Some(sub) = cfg.subtitle
                && !sub.is_empty()
            {
                ui.add(
                    egui::Label::new(
                        RichText::new(sub)
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(cfg.tokens.text_secondary),
                    )
                    .truncate(),
                );
            }
        });

        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let close_btn = icon_action_btn(ui, "X", "Close inspector", true, cfg.spec, cfg.tokens);
            if close_btn.clicked() {
                close_clicked = true;
            }
            let next_btn =
                icon_action_btn(ui, ">", "Next record", cfg.can_next, cfg.spec, cfg.tokens);
            if next_btn.clicked() && cfg.can_next {
                next_clicked = true;
            }
            let prev_btn = icon_action_btn(
                ui,
                "<",
                "Previous record",
                cfg.can_prev,
                cfg.spec,
                cfg.tokens,
            );
            if prev_btn.clicked() && cfg.can_prev {
                prev_clicked = true;
            }
        });
    });

    body_ui.add_space(SPACE_XS);
    if !cfg.tabs.is_empty() {
        let prev_tab = state.active_tab;
        if kit_sub_tab_strip(
            &mut body_ui,
            cfg.id_salt.with("slideover_tabs"),
            cfg.view_key,
            cfg.tabs,
            &mut state.active_tab,
            cfg.spec,
            cfg.tokens,
            cfg.reduced_motion,
        ) && state.active_tab != prev_tab
        {
            tab_changed = Some(state.active_tab);
        }
        body_ui.add_space(SPACE_XS);
    }

    let sep_rect = Rect::from_min_size(
        body_ui.cursor().min,
        Vec2::new(body_ui.available_width(), 1.0),
    );
    body_ui.painter().extend(sp.divider_shapes(sep_rect, false));
    body_ui.add_space(SPACE_SM);

    let active_tab = if cfg.tabs.is_empty() {
        0
    } else {
        state.active_tab.min(cfg.tabs.len() - 1)
    };
    add_body(&mut body_ui, active_tab);

    SlideoverResponse {
        close_clicked,
        prev_clicked,
        next_clicked,
        tab_changed,
        rect: visible_rect,
        visible: true,
        animating,
    }
}

fn icon_action_btn(
    ui: &mut egui::Ui,
    glyph: &str,
    tooltip: &str,
    enabled: bool,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(KIT_MIN_TARGET), Sense::click());
    let resp = resp.on_hover_text(tooltip);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    if ui.is_rect_visible(rect) {
        let r = CornerRadius::same(spec.geometry.control_radius.round().clamp(0.0, 255.0) as u8);
        let fill = if enabled && resp.hovered() {
            Color32::from_rgba_unmultiplied(
                tokens.accent.r(),
                tokens.accent.g(),
                tokens.accent.b(),
                48,
            )
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, r, fill);
        }
        ui.painter().rect_stroke(
            rect,
            r,
            Stroke::new(
                1.0,
                if enabled {
                    tokens.border
                } else {
                    Color32::from_rgba_unmultiplied(
                        tokens.border.r(),
                        tokens.border.g(),
                        tokens.border.b(),
                        110,
                    )
                },
            ),
            StrokeKind::Inside,
        );
        let fg = if enabled {
            tokens.text_primary
        } else {
            tokens.text_muted
        };
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            FontId::monospace(12.0),
            fg,
        );
        if resp.has_focus() {
            draw_focus_ring(ui.painter(), rect, spec.geometry.control_radius, tokens);
        }
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
    use nexus_core::DisplayMode;

    fn sample_tokens(style: UiStyle) -> (&'static StyleSpec, ResolvedStyleTokens) {
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        (style.spec(), tokens)
    }

    #[test]
    fn slideover_open_close_prev_next_and_non_blocking_click() {
        let ctx = egui::Context::default();
        let (spec, tokens) = sample_tokens(UiStyle::MacOs27);
        let host = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let mut state = SlideoverState {
            open: true,
            active_tab: 0,
            ..Default::default()
        };
        let mut list_clicked = false;
        let cfg = SlideoverConfig {
            id_salt: egui::Id::unique("test_slideover"),
            view_key: 42,
            title: "Process Inspector",
            subtitle: Some("PID 1234"),
            width: 340.0,
            tabs: &["Overview", "Metrics", "Controls"],
            can_prev: true,
            can_next: true,
            spec,
            tokens: &tokens,
            reduced_motion: true,
        };

        // First frame opens immediately (seeded settled at target) without modal backdrop.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(host),
                ..Default::default()
            },
            |ui| {
                let list_rect = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(120.0, 32.0));
                let list_resp =
                    ui.interact(list_rect, egui::Id::unique("main_list_btn"), Sense::click());
                if list_resp.clicked() {
                    list_clicked = true;
                }
                let res = show_slideover_in_rect(ui, host, &mut state, &cfg, |ui, tab| {
                    ui.label(format!("Tab {tab}"));
                });
                assert!(res.visible);
                assert!(!res.animating);
                assert!((res.rect.width() - 340.0).abs() < 1.0);
                // Main list area stays strictly to the left of the docked slideover.
                assert!(list_rect.right() < res.rect.left());
            },
        );
        out.textures_delta.clear();

        // Click inside the main list region while the slideover is open: non-blocking.
        let click_pos = Pos2::new(50.0, 36.0);
        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(host),
                    events: vec![
                        egui::Event::PointerMoved(click_pos),
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| {
                    let list_rect =
                        Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::new(120.0, 32.0));
                    if ui
                        .interact(list_rect, egui::Id::unique("main_list_btn"), Sense::click())
                        .clicked()
                    {
                        list_clicked = true;
                    }
                    let _ = show_slideover_in_rect(ui, host, &mut state, &cfg, |ui, tab| {
                        ui.label(format!("Tab {tab}"));
                    });
                },
            );
            out.textures_delta.clear();
        }
        assert!(
            list_clicked,
            "slideover must not block clicks on main content"
        );

        // Close button (`X`) click sits near top-right corner of the slideover.
        let close_pos = Pos2::new(host.right() - 22.0, host.top() + 20.0);
        let mut saw_close = false;
        let mut saw_prev = false;
        let mut saw_next = false;
        for (pos, flag) in [
            (close_pos, &mut saw_close),
            (
                Pos2::new(host.right() - 50.0, host.top() + 20.0),
                &mut saw_next,
            ),
            (
                Pos2::new(host.right() - 78.0, host.top() + 20.0),
                &mut saw_prev,
            ),
        ] {
            for pressed in [true, false] {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(host),
                        events: vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ui| {
                        let r = show_slideover_in_rect(ui, host, &mut state, &cfg, |ui, _| {
                            ui.label("Body");
                        });
                        if r.close_clicked {
                            *flag = true;
                        }
                        if r.next_clicked {
                            *flag = true;
                        }
                        if r.prev_clicked {
                            *flag = true;
                        }
                    },
                );
                out.textures_delta.clear();
            }
        }
        assert!(saw_close, "close X button must respond");
        assert!(saw_next, "next record arrow must respond");
        assert!(saw_prev, "prev record arrow must respond");

        // Closing drains cleanly to hidden under reduced_motion.
        state.open = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(host),
                ..Default::default()
            },
            |ui| {
                let r = show_slideover_in_rect(ui, host, &mut state, &cfg, |ui, _| {
                    ui.label("Body");
                });
                assert!(!r.visible);
                assert!(!r.animating);
            },
        );
        out.textures_delta.clear();
    }
}
