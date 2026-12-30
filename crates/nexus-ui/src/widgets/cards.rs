#![forbid(unsafe_code)]

use crate::theme::spacing::{TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, TEXT_TITLE};
use egui::{Color32, CornerRadius, FontId, RichText, Stroke, Vec2};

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

fn ui_style_id() -> egui::Id {
    egui::Id::NULL.with("nexus_ui_style_tokens")
}

fn card_depth_id() -> egui::Id {
    egui::Id::NULL.with("nexus_hig_card_depth")
}

/// Publishes the active `UiStyle` and its resolved tokens so the shared view helpers
/// ([`hig_card`], [`hig_inner_tile`], meters) restyle every secondary view.
pub fn publish_ui_style(
    ctx: &egui::Context,
    style: crate::style::UiStyle,
    tokens: crate::style::ResolvedStyleTokens,
) {
    ctx.data_mut(|d| d.insert_temp(ui_style_id(), (style, tokens)));
}

/// The published style spec and tokens, or `None` before the first publish.
pub fn ui_style_of(
    ctx: &egui::Context,
) -> Option<(
    &'static crate::style::StyleSpec,
    crate::style::ResolvedStyleTokens,
)> {
    ctx.data(|d| {
        d.get_temp::<(crate::style::UiStyle, crate::style::ResolvedStyleTokens)>(ui_style_id())
    })
    .map(|(style, tokens)| (style.spec(), tokens))
}

/// Styles whose nested cards draw no chrome (no box-in-box).
fn flat_nested_cards(spec: &crate::style::StyleSpec) -> bool {
    spec.surface.flat_nested_cards
}

/// Points the card's text roles at the WCAG-solved tokens for the card surface.
fn apply_card_text_tokens(ui: &mut egui::Ui, tokens: &crate::style::ResolvedStyleTokens) {
    let v = ui.visuals_mut();
    v.widgets.noninteractive.fg_stroke.color = tokens.text_primary;
    v.widgets.active.fg_stroke.color = tokens.text_primary;
    v.weak_text_color = Some(tokens.text_secondary);
}

/// Apple HIG inset grouped card container (`NSBox` / SwiftUI `GroupBox`).
///
/// With a published [`ui_style_of`] style, the card paints the style's own chrome
/// (`draw_styled_card_chrome`: bevels, Aero gloss, Luna header, HUD brackets, CRT bezel)
/// behind its content. Nested cards use `GeometrySpec::inner_radius`, and draw no chrome
/// in ModernGlass and Minimalist.
pub fn hig_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let margin = ui.style().spacing.window_margin;
    let pad_y = f32::from(margin.top) + f32::from(margin.bottom) + 2.0;
    let depth = ui
        .ctx()
        .data(|d| d.get_temp::<u32>(card_depth_id()).unwrap_or(0));
    let styled = ui_style_of(ui.ctx());
    let frame = if styled.is_some() {
        egui::Frame::new()
    } else {
        let fill = ui.visuals().extreme_bg_color;
        let stroke = if ui.visuals().dark_mode {
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 13))
        } else {
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 18))
        };
        egui::Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(12))
    };
    // Reserve the chrome slot now; it is filled once the content height is known.
    let chrome_slot = styled.map(|_| ui.painter().add(egui::Shape::Noop));
    ui.ctx()
        .data_mut(|d| d.insert_temp(card_depth_id(), depth + 1));
    let resp = frame
        // Density card padding (spacing::apply_to_style puts it in window_margin).
        .inner_margin(margin)
        .show(ui, |ui| {
            if let Some((_, tokens)) = &styled {
                apply_card_text_tokens(ui, tokens);
            }
            let start_y = ui.cursor().min.y;
            let res = add_contents(ui);
            if depth > 0 {
                // Nested cards never take part in the equal-height column scope.
                return res;
            }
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
        });
    ui.ctx().data_mut(|d| d.insert_temp(card_depth_id(), depth));
    if let (Some((spec, tokens)), Some(slot)) = (styled, chrome_slot)
        && !(depth > 0 && flat_nested_cards(spec))
    {
        let sp = crate::style_painters::SurfacePainter::new(spec, &tokens);
        let shapes = if depth > 0 {
            sp.inner_tile_shapes(resp.response.rect, f32::from(margin.left))
        } else {
            sp.card_shapes(resp.response.rect, false, false)
        };
        if !shapes.is_empty() {
            ui.painter().set(slot, egui::Shape::Vec(shapes));
        }
    }
    resp
}

/// Small grouped tile inside a card (per-core clusters, stat tiles). Under a published
/// style it uses the card chrome at `GeometrySpec::inner_radius`; ModernGlass and
/// Minimalist draw no box at all (no box-in-box), only the padding.
pub fn hig_inner_tile<R>(
    ui: &mut egui::Ui,
    pad: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let margin = egui::Margin::same(pad.round().clamp(0.0, 127.0) as i8);
    let Some((spec, tokens)) = ui_style_of(ui.ctx()) else {
        return egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(margin)
            .show(ui, add_contents);
    };
    let slot = ui.painter().add(egui::Shape::Noop);
    let resp = egui::Frame::new()
        .inner_margin(margin)
        .show(ui, add_contents);
    let sp = crate::style_painters::SurfacePainter::new(spec, &tokens);
    let shapes = sp.inner_tile_shapes(resp.response.rect, pad);
    if !shapes.is_empty() {
        ui.painter().set(slot, egui::Shape::Vec(shapes));
    }
    resp
}

/// Card title colour: the WCAG-solved `text_accent` on Retro/JARVIS, else the strong text colour.
fn card_title_color(ui: &egui::Ui) -> Color32 {
    match ui_style_of(ui.ctx()) {
        Some((spec, tokens)) if spec.surface.luna_header_gradient => tokens.text_primary,
        Some((spec, tokens))
            if matches!(
                spec.widgets.card_chrome,
                crate::style::CardChrome::RetroCrtBezel
                    | crate::style::CardChrome::JarvisHudBrackets
            ) =>
        {
            tokens.text_accent
        }
        _ => ui.visuals().strong_text_color(),
    }
}

/// Apple HIG card title + plain-English 1-line subtitle.
pub fn hig_card_header(ui: &mut egui::Ui, title: &str, subtitle: &str, _accent: Color32) {
    ui.label(
        RichText::new(title)
            .font(crate::theme::spacing::font_semibold(TEXT_SECTION))
            .color(card_title_color(ui)),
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
                .color(card_title_color(ui)),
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

/// Renders a clean striped two-column key-value table for System Info detail panes.
pub(crate) fn draw_striped_kv_grid(ui: &mut egui::Ui, id_salt: &str, rows: &[(&str, String)]) {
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

pub(crate) fn stepped_control_fill(base: Color32, is_dark: bool) -> Color32 {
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

pub(crate) fn draw_legend_item(ui: &mut egui::Ui, color: Color32, text: &str, font: FontId) {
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

#[cfg(test)]
mod cards_tests {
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
}
