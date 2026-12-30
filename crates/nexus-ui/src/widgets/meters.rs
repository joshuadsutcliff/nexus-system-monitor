#![forbid(unsafe_code)]

use crate::faces::VfdSegmentedMeterState;
use crate::theme::spacing::{TEXT_CAPTION, TEXT_TITLE};
use crate::theme::{
    ThemeEngine, VfdLitAppearance, vfd_dark_unlit_segment_srgb, vfd_positional_lit_srgb,
    vfd_positional_unlit_srgb,
};
use crate::widgets::cards::ui_style_of;
use crate::widgets::format::{srgb_rgba_to_color32, srgb_to_color32};
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2,
};
use nexus_core::constants;

pub(crate) fn draw_hig_progress_bar(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    frac: f32,
    fill: Color32,
) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width.max(40.0), height), egui::Sense::hover());
    if let Some((spec, tokens)) = ui_style_of(ui.ctx()) {
        // Style meter variant: smooth, gloss, segmented VFD, HUD ticks or hairline.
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

pub fn draw_inline_hbar(ui: &mut egui::Ui, frac: f32, label: &str, accent: Color32) {
    draw_inline_hbar_w(ui, 56.0, frac, label, accent);
}

pub fn draw_inline_hbar_w(ui: &mut egui::Ui, bar_w: f32, frac: f32, label: &str, accent: Color32) {
    ui.horizontal(|ui| {
        draw_hig_progress_bar(ui, bar_w, 8.0, frac, accent);
        ui.label(label);
    });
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

/// Meter-style pickers write the override (the source of truth), then re-sync the cache.
pub(crate) fn set_instrument_style_override(
    theme: &mut ThemeEngine,
    style: nexus_core::InstrumentStyle,
) {
    theme.instrument_style_override = match style {
        nexus_core::InstrumentStyle::Modern => crate::style::InstrumentStyleOverride::Modern,
        nexus_core::InstrumentStyle::RetroVfd => crate::style::InstrumentStyleOverride::RetroVfd,
    };
    theme.sync_instrument_style();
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
    if theme.effective_instrument_style() == nexus_core::InstrumentStyle::Modern {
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_responsive_bar_row(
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

pub(crate) fn draw_stacked_bar(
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
pub(crate) fn draw_gauge_ring(
    ui: &mut egui::Ui,
    frac: Option<f64>,
    text: &str,
    caption: &str,
    col: Color32,
) {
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
