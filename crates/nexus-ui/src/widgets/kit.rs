//! `WidgetKit`: eight unified, style-driven interactive primitives over [`StyleSpec`] and
//! [`ResolvedStyleTokens`] with zero `match spec.style` branches.
//!
//! 1. Toggle (wraps `liquid.rs` capsules for modern styles; native switches for classic/rack/minimal)
//! 2. Slider (wraps `liquid.rs` capsules for modern styles; native tracks with tabular readouts)
//! 3. Button & upgraded `hold_to_confirm_button` (`TEXT_BODY = 14.0 px`, `AccessKit` progress)
//! 4. Horizontal sub-tab strip (critically damped pill glide / underline sweep)
//! 5. Status pill / badge (WCAG `>= 4.5:1` contrast-solved text)
//! 6. Segmented selector (style-aware multi-option control)
//! 7. Scannable table header & row (sticky header, zebra/card framing, max 3 inline actions)
//! 8. Meter & Gauge (`SmoothBar`, `SegmentedVfd`, `GlossBar`, `HudTicks`, `HairlineProgress`,
//!    parameterized `AnalogDial`, and concentric `ArcRing`)
#![forbid(unsafe_code)]

use std::ops::RangeInclusive;

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};

use crate::liquid::{LiquidSliderValue, liquid_slider, liquid_toggle_with_motion};
use crate::style::{
    AmbientChromeAccent, CardChrome, GaugeMetaphor, ResolvedStyleTokens, SliderVariant, StyleSpec,
    TabVariant, ToggleVariant, contrast_ratio, solve_text_contrast,
};
use crate::style_painters::{
    DEFAULT_HOLD_SECS, SurfacePainter, draw_focus_ring, draw_styled_meter, hold_to_confirm_button,
};
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, font_semibold};
use crate::widgets::motion::{salted_motion_id, step_spring_track};

/// Minimum interactive hit-target size in points.
pub const KIT_MIN_TARGET: f32 = 24.0;
/// Hard ceiling on inline icon actions rendered per dense table row.
pub const MAX_INLINE_ROW_ACTIONS: usize = 3;

#[inline]
fn cr(radius: f32) -> CornerRadius {
    let r = if radius.is_finite() { radius } else { 0.0 };
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

#[inline]
fn paintable(rect: Rect) -> bool {
    rect.min.x.is_finite()
        && rect.min.y.is_finite()
        && rect.max.x.is_finite()
        && rect.max.y.is_finite()
        && rect.width() > 0.0
        && rect.height() > 0.0
}

#[inline]
fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let a = if alpha.is_finite() { alpha } else { 0.0 };
    Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

// ---------------------------------------------------------------------------
// 1. Toggle
// ---------------------------------------------------------------------------

/// Style-driven toggle switch with `>= 24 px` target, focus ring, and `AccessKit` role.
///
/// Uses `liquid.rs` capsule toggles for modern styles (`spec.manifest.uses_liquid_controls`)
/// and style-native switches for `Retro`, `SteamPunk`, `Windows7`, `WindowsVista`, and `Minimalist`.
pub fn kit_toggle(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> egui::Response {
    if spec.manifest.uses_liquid_controls {
        let motion_salt = salted_motion_id(ui.make_persistent_id(label), spec.style, 0, "toggle");
        return liquid_toggle_with_motion(
            ui,
            value,
            label,
            tokens.glass_enabled,
            reduced_motion,
            Some(motion_salt),
        );
    }

    let enabled = ui.is_enabled();
    let size = Vec2::new(46.0, KIT_MIN_TARGET);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() && enabled {
        *value = !*value;
        resp.mark_changed();
    }
    let state_text = if *value { "On" } else { "Off" };
    let a11y_label = if label.trim().is_empty() {
        state_text.to_owned()
    } else {
        format!("{}: {state_text}", label.trim())
    };
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *value, &a11y_label)
    });

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let active_col = if enabled {
            tokens.accent
        } else {
            with_alpha(tokens.border, 0.7)
        };
        match spec.widgets.toggle_variant {
            ToggleVariant::VfdLamp => {
                // Recessed hardware push-switch with machined bevel and glowing amber LED lamp.
                let body = rect.shrink2(Vec2::new(0.0, 2.0));
                let well = Color32::from_rgb(10, 13, 14);
                painter.rect_filled(body, CornerRadius::ZERO, well);
                let top_left = if *value {
                    tokens.bevel_dark
                } else {
                    tokens.bevel_light
                };
                let bot_right = if *value {
                    tokens.bevel_light
                } else {
                    tokens.bevel_dark
                };
                painter.hline(body.x_range(), body.top() + 0.5, Stroke::new(1.0, top_left));
                painter.vline(
                    body.left() + 0.5,
                    body.y_range(),
                    Stroke::new(1.0, top_left),
                );
                painter.hline(
                    body.x_range(),
                    body.bottom() - 0.5,
                    Stroke::new(1.0, bot_right),
                );
                painter.vline(
                    body.right() - 0.5,
                    body.y_range(),
                    Stroke::new(1.0, bot_right),
                );
                painter.rect_stroke(
                    body,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, tokens.border),
                    StrokeKind::Inside,
                );
                let led = Rect::from_center_size(
                    Pos2::new(body.left() + 9.5, body.center().y),
                    Vec2::splat(6.5),
                );
                if *value && enabled {
                    let led_col = tokens.signal_accent;
                    if tokens.scanline_alpha > 0.0 {
                        painter.rect_stroke(
                            led.expand(1.5),
                            CornerRadius::ZERO,
                            Stroke::new(1.5, with_alpha(led_col, 0.35)),
                            StrokeKind::Outside,
                        );
                    }
                    painter.rect_filled(led, CornerRadius::ZERO, led_col);
                } else {
                    painter.rect_filled(led, CornerRadius::ZERO, with_alpha(tokens.border, 0.35));
                    painter.rect_stroke(
                        led,
                        CornerRadius::ZERO,
                        Stroke::new(0.8, with_alpha(tokens.bevel_dark, 0.9)),
                        StrokeKind::Inside,
                    );
                }
                let text = if *value { "ON" } else { "OFF" };
                let text_col = if *value {
                    tokens.text_accent
                } else {
                    tokens.text_muted
                };
                painter.text(
                    Pos2::new(body.left() + 29.0, body.center().y),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::monospace(TEXT_CAPTION),
                    text_col,
                );
            }
            ToggleVariant::MinimalLine => {
                // Flat Swiss hairline rail with Braun signal-orange indicator dot when active.
                let rail_y = rect.center().y;
                let rail_col = if *value {
                    tokens.text_primary
                } else {
                    tokens.border
                };
                painter.hline(
                    (rect.left() + 2.0)..=(rect.right() - 2.0),
                    rail_y,
                    Stroke::new(1.0, rail_col),
                );
                let cx = if *value {
                    rect.right() - 8.0
                } else {
                    rect.left() + 8.0
                };
                let dot_col = if *value && enabled {
                    tokens.signal_accent
                } else if *value {
                    tokens.text_muted
                } else {
                    tokens.card_fill
                };
                let stroke_col = if *value && enabled {
                    tokens.signal_accent
                } else {
                    tokens.text_primary
                };
                painter.circle_filled(Pos2::new(cx, rail_y), 5.5, dot_col);
                painter.circle_stroke(Pos2::new(cx, rail_y), 5.5, Stroke::new(1.0, stroke_col));
            }
            _ => {
                // Classic beveled switch (Aero glass toggle / riveted brass lever).
                let is_brass = spec.widgets.card_chrome == CardChrome::SteamPunkBrassBezel;
                if is_brass {
                    // Tactile Victorian riveted brass toggle lever with warm amber filament pip.
                    let housing = rect.shrink2(Vec2::new(1.0, 2.0));
                    let r = CornerRadius::same(3);
                    painter.rect_filled(housing, r, Color32::from_rgb(24, 19, 16));
                    painter.rect_stroke(
                        housing,
                        r,
                        Stroke::new(1.5, tokens.accent),
                        StrokeKind::Inside,
                    );
                    let pip = Pos2::new(housing.left() + 8.5, housing.center().y);
                    if *value && enabled {
                        painter.circle_filled(pip, 5.0, with_alpha(tokens.signal_accent, 0.30));
                        painter.circle_filled(pip, 3.0, tokens.signal_accent);
                    } else {
                        painter.circle_filled(pip, 2.6, with_alpha(tokens.border, 0.45));
                    }
                    let slot = Rect::from_min_max(
                        Pos2::new(housing.left() + 16.0, housing.center().y - 3.0),
                        Pos2::new(housing.right() - 5.0, housing.center().y + 3.0),
                    );
                    painter.rect_filled(slot, CornerRadius::same(2), Color32::from_rgb(12, 9, 8));
                    painter.rect_stroke(
                        slot,
                        CornerRadius::same(2),
                        Stroke::new(0.8, with_alpha(tokens.accent, 0.65)),
                        StrokeKind::Inside,
                    );
                    let knob_x = if *value {
                        slot.right() - 6.0
                    } else {
                        slot.left() + 6.0
                    };
                    let knob_c = Pos2::new(knob_x, slot.center().y);
                    painter.circle_filled(knob_c, 6.2, tokens.accent);
                    painter.circle_stroke(
                        knob_c,
                        6.2,
                        Stroke::new(1.0, with_alpha(tokens.bevel_dark, 0.9)),
                    );
                    painter.circle_filled(
                        Pos2::new(knob_c.x - 1.5, knob_c.y - 1.5),
                        1.8,
                        Color32::from_rgba_unmultiplied(255, 238, 198, 175),
                    );
                } else {
                    let r = cr(spec.geometry.control_radius);
                    let track = rect.shrink2(Vec2::new(1.0, 3.0));
                    let fill = if *value {
                        with_alpha(active_col, 0.42)
                    } else {
                        with_alpha(tokens.bevel_dark, 0.22)
                    };
                    painter.rect_filled(track, r, fill);
                    if spec.surface.top_specular_alpha >= 0.20 {
                        let t_sheen = Rect::from_min_size(
                            track.min,
                            Vec2::new(track.width(), track.height() * 0.48),
                        );
                        painter.rect_filled(t_sheen, r, with_alpha(Color32::WHITE, 0.16));
                    }
                    painter.rect_stroke(
                        track,
                        r,
                        Stroke::new(1.0, tokens.border),
                        StrokeKind::Inside,
                    );
                    let thumb_w = 18.0;
                    let x = if *value {
                        track.right() - thumb_w - 2.0
                    } else {
                        track.left() + 2.0
                    };
                    let thumb = Rect::from_min_size(
                        Pos2::new(x, track.top() + 2.0),
                        Vec2::new(thumb_w, (track.height() - 4.0).max(4.0)),
                    );
                    let thumb_fill = if *value {
                        active_col
                    } else {
                        tokens.elevated_fill
                    };
                    painter.rect_filled(thumb, r, thumb_fill);
                    if spec.surface.top_specular_alpha > 0.0 {
                        let sheen = Rect::from_min_size(
                            thumb.min,
                            Vec2::new(thumb.width(), thumb.height() * 0.48),
                        );
                        painter.rect_filled(sheen, r, with_alpha(Color32::WHITE, 0.36));
                    }
                    painter.rect_stroke(
                        thumb,
                        r,
                        Stroke::new(1.0, tokens.border),
                        StrokeKind::Inside,
                    );
                    if spec.surface.top_specular_alpha >= 0.20 {
                        painter.rect_stroke(
                            thumb.shrink(1.0),
                            cr((spec.geometry.control_radius - 1.0).max(0.0)),
                            Stroke::new(1.0, with_alpha(Color32::WHITE, 0.55)),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
        }
        if resp.has_focus() {
            draw_focus_ring(painter, rect, spec.geometry.control_radius, tokens);
        }
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ---------------------------------------------------------------------------
// 2. Slider
// ---------------------------------------------------------------------------

/// Style-driven slider with tabular monospace value readout and keyboard stepping.
///
/// Wraps `liquid_slider` for modern styles and renders native tracks for classic/rack/minimal.
pub fn kit_slider<T: LiquidSliderValue>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: RangeInclusive<T>,
    suffix: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    _reduced_motion: bool,
) -> egui::Response {
    if spec.manifest.uses_liquid_controls {
        return liquid_slider(ui, value, range, suffix, tokens.glass_enabled);
    }

    let enabled = ui.is_enabled();
    let min_v = range.start().to_f64();
    let max_v = range.end().to_f64().max(min_v + f64::EPSILON);

    ui.horizontal(|ui| {
        let track_box_w = (ui.available_width() - 56.0).clamp(96.0, 200.0);
        let (rect, mut resp) = ui.allocate_exact_size(
            Vec2::new(track_box_w, KIT_MIN_TARGET),
            Sense::click_and_drag(),
        );
        let pad_x = 8.0;
        let track_left = rect.left() + pad_x;
        let track_right = (rect.right() - pad_x).max(track_left + 1.0);
        let track_w = track_right - track_left;

        if enabled
            && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let frac = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let next = T::from_f64((min_v + f64::from(frac) * (max_v - min_v)).clamp(min_v, max_v));
            if next != *value {
                *value = next;
                resp.mark_changed();
            }
        }
        if enabled && resp.has_focus() {
            let (left, right, shift, home, end) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown),
                    i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp),
                    i.modifiers.shift,
                    i.key_pressed(egui::Key::Home),
                    i.key_pressed(egui::Key::End),
                )
            });
            let step = if shift {
                (*value).big_step()
            } else {
                (*value).small_step()
            };
            let cur = value.to_f64();
            let next_f = if home {
                Some(min_v)
            } else if end {
                Some(max_v)
            } else if left {
                Some((cur - step).clamp(min_v, max_v))
            } else if right {
                Some((cur + step).clamp(min_v, max_v))
            } else {
                None
            };
            if let Some(nf) = next_f {
                let next = T::from_f64(nf);
                if next != *value {
                    *value = next;
                    resp.mark_changed();
                }
            }
        }

        let frac = ((value.to_f64() - min_v) / (max_v - min_v)).clamp(0.0, 1.0) as f32;
        let thumb_cx = track_left + frac * track_w;
        let readout = value.format_readout(suffix);
        resp.widget_info(|| egui::WidgetInfo::slider(enabled, value.to_f64(), &readout));

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let active_col = if enabled {
                tokens.accent
            } else {
                with_alpha(tokens.border, 0.7)
            };
            match spec.widgets.slider_variant {
                SliderVariant::VfdSegments => {
                    let well = Rect::from_min_max(
                        Pos2::new(track_left - 4.0, rect.center().y - 8.0),
                        Pos2::new(track_right + 4.0, rect.center().y + 8.0),
                    );
                    painter.rect_filled(well, CornerRadius::ZERO, Color32::from_rgb(10, 13, 14));
                    painter.rect_stroke(
                        well,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, tokens.border),
                        StrokeKind::Inside,
                    );
                    let segs = 12usize;
                    let gap = 2.0;
                    let seg_w = ((track_w - gap * (segs as f32 - 1.0)) / segs as f32).max(2.0);
                    let lit = (frac * segs as f32).round() as usize;
                    let unlit = Color32::from_rgb(22, 30, 28);
                    for i in 0..segs {
                        let x = track_left + i as f32 * (seg_w + gap);
                        let seg = Rect::from_center_size(
                            Pos2::new(x + seg_w * 0.5, rect.center().y),
                            Vec2::new(seg_w, 10.0),
                        );
                        if i < lit {
                            painter.rect_filled(seg, CornerRadius::ZERO, active_col);
                            painter.hline(
                                seg.x_range(),
                                seg.top() + 0.5,
                                Stroke::new(1.0, with_alpha(Color32::WHITE, 0.35)),
                            );
                        } else {
                            painter.rect_filled(seg, CornerRadius::ZERO, unlit);
                        }
                    }
                }
                SliderVariant::HairlineRail => {
                    let y = rect.center().y;
                    let thumb_col = if resp.has_focus() && enabled {
                        tokens.signal_accent
                    } else {
                        active_col
                    };
                    painter.hline(track_left..=track_right, y, Stroke::new(1.0, tokens.border));
                    painter.hline(track_left..=thumb_cx, y, Stroke::new(2.0, active_col));
                    painter.vline(thumb_cx, (y - 7.0)..=(y + 7.0), Stroke::new(2.0, thumb_col));
                }
                _ => {
                    let is_brass = spec.widgets.card_chrome == CardChrome::SteamPunkBrassBezel;
                    if is_brass {
                        // Brass sight-glass tube slider with glowing amber fluid and riveted brass thumb.
                        let groove = Rect::from_min_size(
                            Pos2::new(track_left, rect.center().y - 4.5),
                            Vec2::new(track_w, 9.0),
                        );
                        painter.rect_filled(
                            groove,
                            CornerRadius::same(4),
                            Color32::from_rgb(18, 15, 13),
                        );
                        let fluid_col = if enabled {
                            tokens.signal_accent
                        } else {
                            with_alpha(tokens.border, 0.65)
                        };
                        let fill = Rect::from_min_size(groove.min, Vec2::new(track_w * frac, 9.0));
                        painter.rect_filled(fill, CornerRadius::same(4), fluid_col);
                        if fill.width() > 4.0 {
                            painter.hline(
                                (fill.left() + 2.0)..=(fill.right() - 2.0),
                                fill.top() + 2.0,
                                Stroke::new(
                                    1.0,
                                    Color32::from_rgba_unmultiplied(255, 240, 208, 115),
                                ),
                            );
                        }
                        painter.rect_stroke(
                            groove,
                            CornerRadius::same(4),
                            Stroke::new(1.2, tokens.accent),
                            StrokeKind::Inside,
                        );
                        for cap_x in [groove.left(), groove.right() - 4.0] {
                            let cap = Rect::from_min_size(
                                Pos2::new(cap_x, groove.top() - 1.0),
                                Vec2::new(4.0, groove.height() + 2.0),
                            );
                            painter.rect_filled(cap, CornerRadius::same(1), tokens.accent);
                        }
                        let thumb = Rect::from_center_size(
                            Pos2::new(thumb_cx, rect.center().y),
                            Vec2::new(12.0, 18.0),
                        );
                        painter.rect_filled(thumb, CornerRadius::same(3), tokens.accent);
                        painter.rect_stroke(
                            thumb,
                            CornerRadius::same(3),
                            Stroke::new(1.0, tokens.bevel_dark),
                            StrokeKind::Inside,
                        );
                        painter.circle_filled(
                            thumb.center(),
                            1.8,
                            Color32::from_rgb(255, 238, 198),
                        );
                    } else {
                        let groove = Rect::from_min_size(
                            Pos2::new(track_left, rect.center().y - 3.0),
                            Vec2::new(track_w, 6.0),
                        );
                        let r = cr(spec.geometry.control_radius);
                        painter.rect_filled(groove, r, with_alpha(tokens.border, 0.38));
                        let fill = Rect::from_min_size(groove.min, Vec2::new(track_w * frac, 6.0));
                        painter.rect_filled(fill, r, active_col);
                        if spec.surface.top_specular_alpha >= 0.20 && fill.width() > 2.0 {
                            let sheen = Rect::from_min_size(
                                fill.min,
                                Vec2::new(fill.width(), fill.height() * 0.48),
                            );
                            painter.rect_filled(sheen, r, with_alpha(Color32::WHITE, 0.36));
                        }
                        painter.rect_stroke(
                            groove,
                            r,
                            Stroke::new(1.0, tokens.border),
                            StrokeKind::Inside,
                        );
                        let thumb = Rect::from_center_size(
                            Pos2::new(thumb_cx, rect.center().y),
                            Vec2::new(11.0, 17.0),
                        );
                        painter.rect_filled(thumb, r, tokens.elevated_fill);
                        if spec.surface.top_specular_alpha >= 0.20 {
                            let t_sheen = Rect::from_min_size(
                                thumb.min,
                                Vec2::new(thumb.width(), thumb.height() * 0.48),
                            );
                            painter.rect_filled(t_sheen, r, with_alpha(Color32::WHITE, 0.32));
                        }
                        painter.rect_stroke(
                            thumb,
                            r,
                            Stroke::new(1.0, active_col),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
            if resp.has_focus() {
                draw_focus_ring(painter, rect, spec.geometry.control_radius, tokens);
            }
        }
        if enabled && (resp.hovered() || resp.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            Vec2::new(48.0, KIT_MIN_TARGET),
            egui::Layout::right_to_left(Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(readout)
                            .font(FontId::monospace(TEXT_CAPTION))
                            .strong()
                            .color(if enabled {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }),
                    )
                    .selectable(false),
                );
            },
        );
        resp
    })
    .inner
}

// ---------------------------------------------------------------------------
// 3. Button + upgraded hold_to_confirm_button
// ---------------------------------------------------------------------------

/// Visual emphasis tier for [`kit_button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KitButtonKind {
    Primary,
    Secondary,
    Destructive,
    Ghost,
}

/// Single-line button (`TEXT_BODY = 14.0 px`, `>= 24 px` height, fixed width option, focus ring).
pub fn kit_button(
    ui: &mut egui::Ui,
    label: &str,
    kind: KitButtonKind,
    min_width: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let font = FontId::proportional(TEXT_BODY);
    let (bg, fg, border) = match kind {
        KitButtonKind::Primary => (tokens.pill_bg, tokens.pill_fg, tokens.pill_bg),
        KitButtonKind::Secondary => (tokens.elevated_fill, tokens.text_primary, tokens.border),
        KitButtonKind::Destructive => {
            let red = Color32::from_rgb(176, 36, 36);
            (red, Color32::WHITE, red)
        }
        KitButtonKind::Ghost => (
            Color32::TRANSPARENT,
            tokens.text_primary,
            Color32::TRANSPARENT,
        ),
    };
    let fg = if enabled { fg } else { tokens.text_muted };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let size = Vec2::new(
        (galley.size().x + 22.0).max(min_width).max(KIT_MIN_TARGET),
        (galley.size().y + 10.0).max(KIT_MIN_TARGET),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let r = cr(spec.geometry.control_radius);
        let fill = if resp.hovered() && enabled {
            if kind == KitButtonKind::Ghost {
                with_alpha(tokens.border, 0.25)
            } else {
                with_alpha(bg, 0.92)
            }
        } else {
            bg
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, r, fill);
        }
        if border != Color32::TRANSPARENT {
            painter.rect_stroke(rect, r, Stroke::new(1.0, border), StrokeKind::Inside);
        }
        if kind == KitButtonKind::Primary && spec.surface.top_specular_alpha > 0.0 {
            painter.hline(
                (rect.left() + 4.0)..=(rect.right() - 4.0).max(rect.left() + 4.0),
                rect.top() + 0.5,
                Stroke::new(
                    1.0,
                    with_alpha(tokens.specular, spec.surface.top_specular_alpha),
                ),
            );
        }
        painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
        if resp.has_focus() {
            draw_focus_ring(painter, rect, spec.geometry.control_radius, tokens);
        }
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Delegates to the upgraded `style_painters::hold_to_confirm_button` (`700 ms`, `TEXT_BODY`,
/// pointer + Space/Enter hold, and `AccessKit` progress reporting).
pub fn kit_hold_to_confirm_button(
    ui: &mut egui::Ui,
    label: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> (egui::Response, bool) {
    hold_to_confirm_button(ui, label, DEFAULT_HOLD_SECS, spec, tokens, reduced_motion)
}

// ---------------------------------------------------------------------------
// 4. Horizontal sub-tab strip
// ---------------------------------------------------------------------------

/// Compact horizontal sub-tab strip with critically damped active pill glide / underline sweep.
///
/// State IDs are salted by `(spec.style, view_key, id_salt)` so switching styles or views never
/// inherits stale velocity. Returns `true` when `selected` changed.
#[allow(clippy::too_many_arguments)]
pub fn kit_sub_tab_strip(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    view_key: u64,
    tabs: &[&str],
    selected: &mut usize,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> bool {
    if tabs.is_empty() {
        return false;
    }
    *selected = (*selected).min(tabs.len() - 1);
    let mut changed = false;
    let pad_x = 12.0;
    let height = 28.0_f32.max(KIT_MIN_TARGET);
    let font = FontId::proportional(TEXT_BODY);

    let widths: Vec<f32> = tabs
        .iter()
        .map(|lbl| {
            ui.painter()
                .layout_no_wrap((*lbl).to_owned(), font.clone(), tokens.text_primary)
                .size()
                .x
                + pad_x * 2.0
        })
        .collect();
    let total_w: f32 = widths.iter().sum::<f32>() + 4.0;
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    let track_id = salted_motion_id(
        ui.make_persistent_id(&id_salt),
        spec.style,
        view_key,
        "sub_tab_glide",
    );
    let mut tab_rects = Vec::with_capacity(tabs.len());
    let mut cursor_x = bar_rect.left() + 2.0;
    for w in &widths {
        tab_rects.push(Rect::from_min_size(
            Pos2::new(cursor_x, bar_rect.top() + 2.0),
            Vec2::new(*w, (height - 4.0).max(20.0)),
        ));
        cursor_x += *w;
    }

    let dt = ui.input(|i| i.stable_dt);
    let (glide_idx, _) = step_spring_track(
        ui.ctx(),
        track_id,
        *selected as f32,
        spec.manifest.motion_profile.tab_glide_omega,
        dt,
        reduced_motion,
    );
    let clamped = glide_idx.clamp(0.0, (tabs.len() - 1) as f32);
    let lo = clamped.floor() as usize;
    let hi = (lo + 1).min(tabs.len() - 1);
    let frac = clamped - lo as f32;
    let active_rect = Rect::from_min_max(
        Pos2::new(
            tab_rects[lo].left() + (tab_rects[hi].left() - tab_rects[lo].left()) * frac,
            tab_rects[lo].top(),
        ),
        Pos2::new(
            tab_rects[lo].right() + (tab_rects[hi].right() - tab_rects[lo].right()) * frac,
            tab_rects[lo].bottom(),
        ),
    );

    if ui.is_rect_visible(bar_rect) {
        let painter = ui.painter();
        let r = cr(spec.geometry.control_radius);
        match spec.widgets.tab_variant {
            TabVariant::UnderlineSweep | TabVariant::MinimalRule => {
                painter.hline(
                    bar_rect.x_range(),
                    bar_rect.bottom() - 0.5,
                    Stroke::new(1.0, with_alpha(tokens.border, 0.7)),
                );
                painter.hline(
                    active_rect.x_range(),
                    bar_rect.bottom() - 1.5,
                    Stroke::new(2.0, tokens.accent),
                );
            }
            TabVariant::BracketRail => {
                painter.rect_filled(bar_rect, r, with_alpha(tokens.window_fill, 0.72));
                painter.rect_stroke(
                    bar_rect,
                    r,
                    Stroke::new(1.0, with_alpha(tokens.border, 0.85)),
                    StrokeKind::Inside,
                );
                painter.rect_filled(active_rect, r, with_alpha(tokens.accent, 0.22));
                painter.rect_stroke(
                    active_rect,
                    r,
                    Stroke::new(1.0, with_alpha(tokens.accent, 0.70)),
                    StrokeKind::Inside,
                );
                if spec.manifest.ambient_accent == AmbientChromeAccent::HudCornerBrackets {
                    let bl = 6.0_f32.min(active_rect.height() * 0.35);
                    let st = Stroke::new(1.75, tokens.accent);
                    for (c, dx, dy) in [
                        (active_rect.left_top(), 1.0, 1.0),
                        (active_rect.right_top(), -1.0, 1.0),
                        (active_rect.left_bottom(), 1.0, -1.0),
                        (active_rect.right_bottom(), -1.0, -1.0),
                    ] {
                        painter.line_segment([c, Pos2::new(c.x + dx * bl, c.y)], st);
                        painter.line_segment([c, Pos2::new(c.x, c.y + dy * bl)], st);
                    }
                }
            }
            TabVariant::TabFolder => {
                // Classic beveled Aero folder tabs: rounded top, square bottom seated on baseline.
                let tr = spec
                    .geometry
                    .control_radius
                    .max(3.0)
                    .round()
                    .clamp(0.0, 8.0) as u8;
                let folder_r = CornerRadius {
                    nw: tr,
                    ne: tr,
                    sw: 0,
                    se: 0,
                };
                painter.hline(
                    bar_rect.x_range(),
                    bar_rect.bottom() - 0.5,
                    Stroke::new(1.0, tokens.border),
                );
                let active_tab = Rect::from_min_max(
                    active_rect.min,
                    Pos2::new(active_rect.right(), bar_rect.bottom()),
                );
                let is_brass_tab = spec.manifest.ambient_accent == AmbientChromeAccent::BrassRivets;
                let tab_border = if is_brass_tab {
                    tokens.accent
                } else {
                    tokens.border
                };
                painter.rect_filled(active_tab, folder_r, tokens.card_fill);
                let sheen = Rect::from_min_size(
                    active_tab.min,
                    Vec2::new(active_tab.width(), active_tab.height() * 0.45),
                );
                painter.rect_filled(
                    sheen,
                    folder_r,
                    with_alpha(
                        Color32::WHITE,
                        if spec.surface.aero_jewel_sheen {
                            0.14
                        } else if is_brass_tab {
                            0.08
                        } else {
                            0.45
                        },
                    ),
                );
                painter.rect_stroke(
                    active_tab,
                    folder_r,
                    Stroke::new(if is_brass_tab { 1.25 } else { 1.0 }, tab_border),
                    StrokeKind::Inside,
                );
                // Erase bottom line under active tab so it connects cleanly with content below.
                painter.hline(
                    (active_tab.left() + 1.0)
                        ..=(active_tab.right() - 1.0).max(active_tab.left() + 1.0),
                    bar_rect.bottom() - 0.5,
                    Stroke::new(1.5, tokens.card_fill),
                );
            }
            TabVariant::SegmentedPill => {
                if spec.manifest.ambient_accent == AmbientChromeAccent::ConsoleFocusFrame {
                    let pill_r = cr(height * 0.5);
                    painter.rect_filled(bar_rect, pill_r, with_alpha(tokens.window_fill, 0.55));
                    painter.rect_filled(active_rect, pill_r, tokens.pill_bg);
                    painter.rect_stroke(
                        active_rect.expand(1.0),
                        cr(height * 0.5 + 1.0),
                        Stroke::new(2.0, tokens.focus_ring),
                        StrokeKind::Outside,
                    );
                } else {
                    painter.rect_filled(bar_rect, r, with_alpha(tokens.border, 0.28));
                    painter.rect_filled(active_rect, r, tokens.elevated_fill);
                    painter.rect_stroke(
                        active_rect,
                        r,
                        Stroke::new(1.0, with_alpha(tokens.border, 0.9)),
                        StrokeKind::Inside,
                    );
                }
            }
        }
    }

    let console_active_pill = spec.widgets.tab_variant == TabVariant::SegmentedPill
        && spec.manifest.ambient_accent == AmbientChromeAccent::ConsoleFocusFrame;
    for (idx, (label, rect)) in tabs.iter().zip(tab_rects.iter()).enumerate() {
        let id = ui.make_persistent_id((&id_salt, idx));
        let resp = ui.interact(*rect, id, Sense::click());
        let is_selected = idx == *selected;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, is_selected, *label));
        if resp.clicked() && !is_selected {
            *selected = idx;
            changed = true;
        }
        if ui.is_rect_visible(*rect) {
            let fg = if is_selected && console_active_pill {
                tokens.pill_fg
            } else if is_selected {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            let tab_font = if is_selected {
                font_semibold(TEXT_BODY)
            } else {
                font.clone()
            };
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, *label, tab_font, fg);
            if resp.has_focus() {
                draw_focus_ring(ui.painter(), *rect, spec.geometry.control_radius, tokens);
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }

    changed
}

// ---------------------------------------------------------------------------
// 5. Status pill / badge
// ---------------------------------------------------------------------------

/// Semantic status tone for [`kit_status_pill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Info,
    Healthy,
    Warning,
    Critical,
    Accent,
}

impl StatusTone {
    pub const ALL: [Self; 6] = [
        Self::Neutral,
        Self::Info,
        Self::Healthy,
        Self::Warning,
        Self::Critical,
        Self::Accent,
    ];
}

/// Computes `(background, foreground, border)` for a status pill with guaranteed `>= 4.5:1` text contrast.
pub fn resolve_status_pill_colors(
    tone: StatusTone,
    tokens: &ResolvedStyleTokens,
) -> (Color32, Color32, Color32) {
    let base = match tone {
        StatusTone::Neutral => tokens.elevated_fill,
        StatusTone::Info => Color32::from_rgb(24, 98, 178),
        StatusTone::Healthy => Color32::from_rgb(22, 118, 68),
        StatusTone::Warning => Color32::from_rgb(168, 98, 12),
        StatusTone::Critical => Color32::from_rgb(176, 36, 36),
        StatusTone::Accent => tokens.pill_bg,
    };
    let fg_seed =
        if contrast_ratio(tokens.text_primary, base) >= contrast_ratio(Color32::WHITE, base) {
            tokens.text_primary
        } else {
            Color32::WHITE
        };
    let fg = solve_text_contrast(
        [
            f32::from(fg_seed.r()) / 255.0,
            f32::from(fg_seed.g()) / 255.0,
            f32::from(fg_seed.b()) / 255.0,
        ],
        &[base],
        4.5,
    );
    let border = if tone == StatusTone::Neutral {
        tokens.border
    } else {
        with_alpha(fg, 0.35)
    };
    (base, fg, border)
}

/// WCAG-safe semantic status badge respecting `spec.geometry.pill_radius`.
pub fn kit_status_pill(
    ui: &mut egui::Ui,
    text: &str,
    tone: StatusTone,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let (bg, fg, border) = resolve_status_pill_colors(tone, tokens);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font_semibold(TEXT_CAPTION), fg);
    let pad = Vec2::new(8.0, 3.0);
    let size = galley.size() + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = cr(spec.geometry.pill_radius.min(rect.height() * 0.5));
        let painter = ui.painter();
        painter.rect_filled(rect, radius, bg);
        if spec.surface.top_specular_alpha >= 0.20 && rect.width() > 8.0 {
            let inset = (rect.height() * 0.45).min(6.0);
            painter.hline(
                (rect.left() + inset)..=(rect.right() - inset).max(rect.left() + inset),
                rect.top() + 1.5,
                Stroke::new(1.0, with_alpha(Color32::WHITE, 0.42)),
            );
        }
        painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
        painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
    }
    resp
}

// ---------------------------------------------------------------------------
// 6. Segmented selector
// ---------------------------------------------------------------------------

/// Style-aware multi-option segmented selector with critically damped capsule glide.
#[allow(clippy::too_many_arguments)]
pub fn kit_segmented_selector(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    view_key: u64,
    options: &[&str],
    selected: &mut usize,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> bool {
    if options.is_empty() {
        return false;
    }
    *selected = (*selected).min(options.len() - 1);
    let mut changed = false;
    let font = FontId::proportional(TEXT_BODY);
    let height = 28.0_f32.max(KIT_MIN_TARGET);
    let widths: Vec<f32> = options
        .iter()
        .map(|opt| {
            ui.painter()
                .layout_no_wrap((*opt).to_owned(), font.clone(), tokens.text_primary)
                .size()
                .x
                + 20.0
        })
        .collect();
    let total_w: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    let track_id = salted_motion_id(
        ui.make_persistent_id(&id_salt),
        spec.style,
        view_key,
        "seg_selector",
    );
    let dt = ui.input(|i| i.stable_dt);
    let (pos_f, _) = step_spring_track(
        ui.ctx(),
        track_id,
        *selected as f32,
        spec.manifest.motion_profile.tab_glide_omega,
        dt,
        reduced_motion,
    );
    let mut seg_rects = Vec::with_capacity(options.len());
    let mut cx = rect.left() + 2.0;
    for w in &widths {
        seg_rects.push(Rect::from_min_size(
            Pos2::new(cx, rect.top() + 2.0),
            Vec2::new(*w, (height - 4.0).max(20.0)),
        ));
        cx += *w;
    }
    let clamped = pos_f.clamp(0.0, (options.len() - 1) as f32);
    let lo = clamped.floor() as usize;
    let hi = (lo + 1).min(options.len() - 1);
    let frac = clamped - lo as f32;
    let pill = Rect::from_min_max(
        Pos2::new(
            seg_rects[lo].left() + (seg_rects[hi].left() - seg_rects[lo].left()) * frac,
            seg_rects[lo].top(),
        ),
        Pos2::new(
            seg_rects[lo].right() + (seg_rects[hi].right() - seg_rects[lo].right()) * frac,
            seg_rects[lo].bottom(),
        ),
    );
    if ui.is_rect_visible(rect) {
        let r = cr(spec.geometry.control_radius);
        let painter = ui.painter();
        painter.rect_filled(rect, r, with_alpha(tokens.border, 0.25));
        painter.rect_stroke(
            rect,
            r,
            Stroke::new(1.0, with_alpha(tokens.border, 0.85)),
            StrokeKind::Inside,
        );
        painter.rect_filled(pill, r, tokens.pill_bg);
    }

    for (idx, (opt, seg_rect)) in options.iter().zip(seg_rects.iter()).enumerate() {
        let resp = ui.interact(
            *seg_rect,
            ui.make_persistent_id((&id_salt, idx)),
            Sense::click(),
        );
        let is_sel = idx == *selected;
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, is_sel, *opt)
        });
        if resp.clicked() && !is_sel {
            *selected = idx;
            changed = true;
        }
        if ui.is_rect_visible(*seg_rect) {
            let fg = if is_sel {
                tokens.pill_fg
            } else {
                tokens.text_primary
            };
            ui.painter().text(
                seg_rect.center(),
                Align2::CENTER_CENTER,
                *opt,
                font.clone(),
                fg,
            );
            if resp.has_focus() {
                draw_focus_ring(
                    ui.painter(),
                    *seg_rect,
                    spec.geometry.control_radius,
                    tokens,
                );
            }
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// 7. Scannable table header & row
// ---------------------------------------------------------------------------

/// Column definition for [`kit_table_header`].
#[derive(Debug, Clone, Copy)]
pub struct KitTableColumn<'a> {
    pub label: &'a str,
    pub width: f32,
    pub align: Align,
}

/// Inline row icon action rendered in [`kit_table_row`] (capped at [`MAX_INLINE_ROW_ACTIONS`]).
#[derive(Debug, Clone, Copy)]
pub struct KitRowAction<'a> {
    pub label: &'a str,
    pub tooltip: &'a str,
}

/// Interaction output of one [`kit_table_row`] invocation.
#[derive(Debug, Clone)]
pub struct KitTableRowResponse {
    pub row_response: egui::Response,
    pub inline_clicked: Option<usize>,
    pub overflow_clicked: Option<usize>,
    pub rendered_inline_count: usize,
    pub overflow_count: usize,
}

/// Sticky-style elevated table header band without boxed cell borders.
pub fn kit_table_header(
    ui: &mut egui::Ui,
    columns: &[KitTableColumn<'_>],
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let height = 28.0_f32.max(KIT_MIN_TARGET);
    let width = ui.available_width().max(64.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let sp = SurfacePainter::new(spec, tokens);
        ui.painter().extend(sp.header_band_shapes(rect));
        let div_rect = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 1.0), rect.max);
        ui.painter().extend(sp.divider_shapes(div_rect, false));
        let mut x = rect.left() + SPACE_SM;
        for col in columns {
            let cell = Rect::from_min_size(
                Pos2::new(x, rect.top()),
                Vec2::new(col.width.max(24.0), height),
            );
            let pos = match col.align {
                Align::Max => Pos2::new(cell.right() - 4.0, cell.center().y),
                Align::Center => cell.center(),
                Align::Min => Pos2::new(cell.left() + 4.0, cell.center().y),
            };
            let align2 = match col.align {
                Align::Max => Align2::RIGHT_CENTER,
                Align::Center => Align2::CENTER_CENTER,
                Align::Min => Align2::LEFT_CENTER,
            };
            ui.painter().with_clip_rect(cell).text(
                pos,
                align2,
                col.label,
                font_semibold(TEXT_CAPTION),
                tokens.classic_header_fg,
            );
            x += col.width.max(24.0);
        }
    }
    resp
}

/// Inline progress slot sized for scannable table rows.
pub fn kit_table_inline_progress(
    ui: &mut egui::Ui,
    width: f32,
    fraction: f32,
    color: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    kit_meter(ui, width, 6.0, fraction, color, spec, tokens);
}

/// Scannable zebra/card table row enforcing at most [`MAX_INLINE_ROW_ACTIONS`] inline actions.
/// Any additional actions beyond 3 are automatically moved into the overflow `...` menu.
#[allow(clippy::too_many_arguments)]
pub fn kit_table_row(
    ui: &mut egui::Ui,
    row_index: usize,
    selected: bool,
    height: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    inline_actions: &[KitRowAction<'_>],
    overflow_actions: &[&str],
    add_cells: impl FnOnce(&mut egui::Ui),
) -> KitTableRowResponse {
    let row_h = height.max(KIT_MIN_TARGET);
    let width = ui.available_width().max(80.0);
    let (rect, row_resp) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());

    let inline_cap = inline_actions.len().min(MAX_INLINE_ROW_ACTIONS);
    let extra_inline = &inline_actions[inline_cap..];
    let total_overflow = extra_inline.len() + overflow_actions.len();

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let r = cr(spec.geometry.control_radius);
        if selected {
            let sp = SurfacePainter::new(spec, tokens);
            painter.extend(sp.active_pill_bleed_shapes(rect, 0.0));
        } else if row_index % 2 == 1 {
            painter.rect_filled(rect, r, with_alpha(tokens.border, 0.14));
        } else if row_resp.hovered() {
            painter.rect_filled(rect, r, with_alpha(tokens.accent, 0.08));
        }
    }

    let action_slot_w = if total_overflow > 0 {
        (inline_cap as f32 + 1.0) * 28.0 + SPACE_XS
    } else if inline_cap > 0 {
        inline_cap as f32 * 28.0 + SPACE_XS
    } else {
        0.0
    };
    let cells_rect = Rect::from_min_max(
        Pos2::new(rect.left() + SPACE_SM, rect.top()),
        Pos2::new(
            (rect.right() - action_slot_w - SPACE_XS).max(rect.left() + 40.0),
            rect.bottom(),
        ),
    );
    let mut cell_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(cells_rect)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    cell_ui.shrink_clip_rect(cells_rect);
    add_cells(&mut cell_ui);

    let mut inline_clicked = None;
    let mut overflow_clicked = None;
    if action_slot_w > 0.0 {
        let actions_rect = Rect::from_min_max(
            Pos2::new((rect.right() - action_slot_w).max(rect.left()), rect.top()),
            rect.max,
        );
        let mut act_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(actions_rect)
                .layout(egui::Layout::right_to_left(Align::Center)),
        );
        if total_overflow > 0 {
            let menu_btn = act_ui.add(
                egui::Button::new(RichText::new("...").font(font_semibold(TEXT_CAPTION)))
                    .min_size(Vec2::splat(KIT_MIN_TARGET)),
            );
            menu_btn.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "More row actions")
            });
            egui::Popup::menu(&menu_btn).show(|ui| {
                for (i, act) in extra_inline.iter().enumerate() {
                    if ui.button(act.label).on_hover_text(act.tooltip).clicked() {
                        inline_clicked = Some(inline_cap + i);
                        ui.close();
                    }
                }
                for (j, lbl) in overflow_actions.iter().enumerate() {
                    if ui.button(*lbl).clicked() {
                        overflow_clicked = Some(j);
                        ui.close();
                    }
                }
            });
        }
        for (idx, act) in inline_actions[..inline_cap].iter().enumerate().rev() {
            let btn = act_ui
                .add(
                    egui::Button::new(
                        RichText::new(act.label).font(FontId::proportional(TEXT_CAPTION)),
                    )
                    .min_size(Vec2::splat(KIT_MIN_TARGET)),
                )
                .on_hover_text(act.tooltip);
            btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, act.tooltip));
            if btn.clicked() {
                inline_clicked = Some(idx);
            }
        }
    }

    if row_resp.has_focus() && ui.is_rect_visible(rect) {
        draw_focus_ring(ui.painter(), rect, spec.geometry.control_radius, tokens);
    }

    KitTableRowResponse {
        row_response: row_resp,
        inline_clicked,
        overflow_clicked,
        rendered_inline_count: inline_cap,
        overflow_count: total_overflow,
    }
}

// ---------------------------------------------------------------------------
// 8. Meter & Gauge (SmoothBar, SegmentedVfd, GlossBar, HudTicks, HairlineProgress, AnalogDial, ArcRing)
// ---------------------------------------------------------------------------

/// Linear meter dispatching directly to `style_painters::draw_styled_meter`.
pub fn kit_meter(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    fraction: f32,
    color: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let w = if width.is_finite() {
        width.max(8.0)
    } else {
        80.0
    };
    let h = if height.is_finite() {
        height.max(4.0)
    } else {
        8.0
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    draw_styled_meter(ui.painter(), rect, fraction, spec, tokens, color);
    resp
}

/// Parameterized circular analog dial gauge with bezel, ticks, needle, and tabular readout.
/// Used natively by `WindowsVista` (glass dome) and `SteamPunk` (brass bezel & crimson needle).
pub fn kit_analog_dial(
    ui: &mut egui::Ui,
    size: f32,
    fraction: f32,
    label: &str,
    value_text: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let s = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(s), Sense::hover());
    if !paintable(rect) || s < 24.0 {
        return resp;
    }
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = (s * 0.5 - 3.0).max(8.0);
    let is_brass = spec.widgets.card_chrome == CardChrome::SteamPunkBrassBezel;

    let (face_fill, rim_col, needle_col, ink) = if is_brass {
        (
            Color32::from_rgb(243, 232, 210),
            Color32::from_rgb(200, 155, 84),
            Color32::from_rgb(176, 36, 36),
            Color32::from_rgb(30, 21, 16),
        )
    } else if spec.surface.aero_jewel_sheen {
        // Glass-domed Vista Aero gadget dial: deep smoked obsidian face + aurora teal bezel & cyan needle.
        let face = Color32::from_rgb(10, 20, 26);
        let ink = solve_text_contrast([0.94, 0.99, 1.0], &[face], 4.5);
        let needle = Color32::from_rgb(103, 232, 249);
        (face, tokens.chrome_accent, needle, ink)
    } else {
        let face = tokens.card_fill;
        let ink = solve_text_contrast(
            [
                f32::from(tokens.text_primary.r()) / 255.0,
                f32::from(tokens.text_primary.g()) / 255.0,
                f32::from(tokens.text_primary.b()) / 255.0,
            ],
            &[face],
            4.5,
        );
        (face, tokens.accent, tokens.text_accent, ink)
    };

    if spec.surface.aero_jewel_sheen && !is_brass {
        // Subtle outer aurora glow ring around the glass gadget bezel.
        painter.circle_stroke(
            center,
            radius + 1.0,
            Stroke::new(2.0, with_alpha(rim_col, 0.28)),
        );
    }
    painter.circle_filled(center, radius, face_fill);
    if is_brass {
        // Double brushed antique brass bezel with inner glass-well shadow ring.
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(3.2, Color32::from_rgb(140, 102, 46)),
        );
        painter.circle_stroke(
            center,
            (radius - 1.4).max(4.0),
            Stroke::new(1.4, Color32::from_rgb(218, 178, 108)),
        );
        painter.circle_stroke(
            center,
            (radius - 3.6).max(4.0),
            Stroke::new(1.2, with_alpha(ink, 0.25)),
        );
    } else {
        painter.circle_stroke(center, radius, Stroke::new(2.6, rim_col));
        painter.circle_stroke(
            center,
            (radius - 2.6).max(4.0),
            Stroke::new(
                1.0,
                if spec.surface.aero_jewel_sheen {
                    with_alpha(Color32::WHITE, 0.28)
                } else {
                    with_alpha(tokens.bevel_dark, 0.55)
                },
            ),
        );
    }
    if spec.surface.aero_jewel_sheen && !is_brass && radius > 16.0 {
        painter.circle_stroke(
            center,
            radius - 4.0,
            Stroke::new(1.0, with_alpha(tokens.chrome_accent, 0.22)),
        );
    }

    // 240-degree sweep from 150 deg (bottom-left) clockwise to 390 deg (bottom-right).
    let start_ang = 150.0_f32.to_radians();
    let sweep = 240.0_f32.to_radians();
    let tick_count = 10usize;
    for i in 0..=tick_count {
        let t = i as f32 / tick_count as f32;
        let ang = start_ang + sweep * t;
        let major = i % 2 == 0;
        let r_outer = radius - 6.0;
        let r_inner = r_outer - if major { 6.5 } else { 3.5 };
        let p0 = Pos2::new(
            center.x + ang.cos() * r_inner,
            center.y + ang.sin() * r_inner,
        );
        let p1 = Pos2::new(
            center.x + ang.cos() * r_outer,
            center.y + ang.sin() * r_outer,
        );
        let col = if t >= 0.8 {
            if is_brass {
                Color32::from_rgb(176, 36, 36)
            } else {
                Color32::from_rgb(220, 68, 68)
            }
        } else {
            with_alpha(ink, if major { 0.88 } else { 0.48 })
        };
        painter.line_segment([p0, p1], Stroke::new(if major { 1.6 } else { 1.0 }, col));
    }
    if is_brass && s >= 116.0 {
        for (frac_lbl, txt) in [(0.0_f32, "0"), (0.5_f32, "50"), (1.0_f32, "100")] {
            let ang = start_ang + sweep * frac_lbl;
            let nr = (radius - 26.5).max(12.0);
            painter.text(
                Pos2::new(center.x + ang.cos() * nr, center.y + ang.sin() * nr),
                Align2::CENTER_CENTER,
                txt,
                FontId::monospace(TEXT_CAPTION),
                with_alpha(ink, 0.82),
            );
        }
    }

    // Needle (with soft aurora glow halo on Vista glass-domed dials or drop offset on brass dials).
    let needle_ang = start_ang + sweep * f;
    let tip = Pos2::new(
        center.x + needle_ang.cos() * (radius - 9.0),
        center.y + needle_ang.sin() * (radius - 9.0),
    );
    if is_brass {
        let shadow_off = Vec2::new(1.0, 1.5);
        painter.line_segment(
            [center + shadow_off, tip + shadow_off],
            Stroke::new(2.2, with_alpha(ink, 0.22)),
        );
    } else if spec.surface.aero_jewel_sheen {
        painter.line_segment(
            [center, tip],
            Stroke::new(4.5, with_alpha(needle_col, 0.28)),
        );
    }
    painter.line_segment([center, tip], Stroke::new(2.2, needle_col));
    painter.circle_filled(center, if is_brass { 4.8 } else { 4.0 }, rim_col);
    painter.circle_filled(center, 2.0, ink);

    // Curved top-half glass dome specular crescent (static, zero repaint loop).
    if spec.surface.top_specular_alpha > 0.0 && radius >= 14.0 {
        let dome_r = (radius - 3.5).max(8.0);
        let segs = 12usize;
        let mut pts = Vec::with_capacity(segs + 2);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let ang = std::f32::consts::PI * (1.08 + 0.84 * t);
            pts.push(Pos2::new(
                center.x + ang.cos() * dome_r,
                center.y + ang.sin() * dome_r,
            ));
        }
        // Subtle inward-curved lower horizon of the glass dome reflection.
        pts.push(Pos2::new(center.x, center.y - dome_r * 0.08));
        painter.add(Shape::convex_polygon(
            pts,
            with_alpha(
                Color32::WHITE,
                if spec.surface.aero_jewel_sheen {
                    0.18
                } else {
                    0.14
                },
            ),
            Stroke::NONE,
        ));
    }

    // Tabular readout + label.
    let readout_y = center.y + radius * 0.38;
    painter.text(
        Pos2::new(center.x, readout_y),
        Align2::CENTER_CENTER,
        value_text,
        FontId::monospace(TEXT_CAPTION),
        ink,
    );
    if s >= 92.0 && !label.is_empty() {
        painter.text(
            Pos2::new(center.x, readout_y + 14.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(TEXT_CAPTION),
            with_alpha(ink, 0.85),
        );
    }
    resp
}

/// Parameterized concentric segmented radial telemetry ring (`Jarvis` arc-reactor style).
pub fn kit_arc_ring(
    ui: &mut egui::Ui,
    size: f32,
    rings: &[(f32, Color32)],
    label: &str,
    value_text: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    let s = if size.is_finite() { size.max(0.0) } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(s), Sense::hover());
    if !paintable(rect) || s < 24.0 {
        return resp;
    }
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let max_r = (s * 0.5 - 3.0).max(8.0);
    let ring_step = (max_r * 0.19).clamp(4.5, 9.5);
    let stroke_w = (ring_step * 0.58).clamp(2.5, 5.2);
    let track_col = with_alpha(tokens.border, 0.34);
    let bloom = spec.surface.phosphor_bloom;

    // Fine outer calibration ticks (48 divisions + cardinal crosshairs).
    let tick_count = if s >= 80.0 { 48usize } else { 24usize };
    let cardinal_step = tick_count / 4;
    for i in 0..tick_count {
        let ang = (i as f32 / tick_count as f32) * std::f32::consts::TAU;
        let is_cardinal = i % cardinal_step == 0;
        let is_major = i % (cardinal_step / 2).max(1) == 0;
        let tick_len = if is_cardinal {
            5.5
        } else if is_major {
            3.8
        } else {
            2.2
        };
        let p0 = Pos2::new(
            center.x + ang.cos() * (max_r - tick_len),
            center.y + ang.sin() * (max_r - tick_len),
        );
        let p1 = Pos2::new(center.x + ang.cos() * max_r, center.y + ang.sin() * max_r);
        let col = if is_cardinal {
            with_alpha(tokens.accent, 0.85)
        } else if is_major {
            with_alpha(tokens.accent, 0.55)
        } else {
            with_alpha(tokens.accent, 0.28)
        };
        painter.line_segment(
            [p0, p1],
            Stroke::new(if is_cardinal { 1.4 } else { 0.9 }, col),
        );
    }

    // Thin outer guide circle separating ticks from segmented arc bands.
    painter.circle_stroke(
        center,
        (max_r - 6.0).max(5.0),
        Stroke::new(0.8, with_alpha(tokens.accent, 0.24)),
    );

    let segs = 24usize;
    let gap = 0.055_f32;
    let seg_span = (std::f32::consts::TAU / segs as f32) - gap;
    for (ring_idx, &(frac_raw, col)) in rings.iter().take(3).enumerate() {
        let r = (max_r - 10.5 - ring_idx as f32 * ring_step).max(6.0);
        painter.circle_stroke(center, r, Stroke::new(stroke_w, track_col));
        let frac = if frac_raw.is_finite() {
            frac_raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if frac > 0.01 {
            let lit_segs = (frac * segs as f32).ceil().clamp(1.0, segs as f32) as usize;
            let steps = 3usize;
            for seg in 0..lit_segs {
                let a0 = -std::f32::consts::FRAC_PI_2 + seg as f32 * (seg_span + gap);
                let mut pts = Vec::with_capacity(steps + 1);
                for k in 0..=steps {
                    let a = a0 + seg_span * (k as f32 / steps as f32);
                    pts.push(Pos2::new(center.x + a.cos() * r, center.y + a.sin() * r));
                }
                if bloom {
                    painter.add(Shape::line(
                        pts.clone(),
                        Stroke::new(stroke_w + 2.4, with_alpha(col, 0.18)),
                    ));
                }
                painter.add(Shape::line(pts, Stroke::new(stroke_w, col)));
            }
        }
    }

    // Crisp inner reticle ring framing the bright white tabular readout.
    let inner_r = (max_r - 10.5 - rings.len().min(3) as f32 * ring_step - 2.0).max(4.0);
    if inner_r >= 10.0 {
        painter.circle_stroke(
            center,
            inner_r,
            Stroke::new(0.8, with_alpha(tokens.accent, 0.30)),
        );
    }

    let val_size = if s >= 108.0 {
        16.0
    } else if s >= 86.0 {
        14.0
    } else {
        TEXT_CAPTION
    };
    let show_label = s >= 84.0 && !label.is_empty();
    let val_y = if show_label { center.y - 6.0 } else { center.y };
    painter.text(
        Pos2::new(center.x, val_y),
        Align2::CENTER_CENTER,
        value_text,
        FontId::monospace(val_size),
        tokens.text_primary,
    );
    if show_label {
        painter.text(
            center + Vec2::new(0.0, 10.0),
            Align2::CENTER_CENTER,
            label.to_ascii_uppercase(),
            FontId::proportional(TEXT_CAPTION),
            tokens.text_secondary,
        );
    }
    resp
}

/// Renders the style's primary hero gauge metaphor declared in `spec.manifest.primary_gauge`.
pub fn kit_primary_gauge(
    ui: &mut egui::Ui,
    size: f32,
    fraction: f32,
    label: &str,
    value_text: &str,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> egui::Response {
    match spec.manifest.primary_gauge {
        GaugeMetaphor::AnalogDial => {
            kit_analog_dial(ui, size, fraction, label, value_text, spec, tokens)
        }
        GaugeMetaphor::ArcRing => {
            let rings = [
                (fraction, tokens.accent),
                (
                    (fraction * 0.72).clamp(0.0, 1.0),
                    with_alpha(tokens.text_accent, 0.78),
                ),
            ];
            kit_arc_ring(ui, size, &rings, label, value_text, spec, tokens)
        }
        GaugeMetaphor::SmoothBar
        | GaugeMetaphor::GlossBar
        | GaugeMetaphor::SegmentedVfd
        | GaugeMetaphor::HairlineBar => {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).font(FontId::proportional(TEXT_BODY)));
                    ui.label(
                        RichText::new(value_text)
                            .font(FontId::monospace(TEXT_BODY))
                            .color(tokens.text_primary),
                    );
                });
                kit_meter(
                    ui,
                    size.max(80.0),
                    10.0,
                    fraction,
                    tokens.accent,
                    spec,
                    tokens,
                )
            })
            .inner
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
    use crate::theme::CrystalGlassPreset;
    use nexus_core::DisplayMode;

    fn tokens_for(style: UiStyle) -> (&'static StyleSpec, ResolvedStyleTokens) {
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        (style.spec(), tokens)
    }

    #[test]
    fn widget_kit_13_styles_x_8_primitives_headless_matrix() {
        let ctx = egui::Context::default();
        let mut rendered = 0usize;
        for style in UiStyle::ALL {
            let (spec, tokens) = tokens_for(style);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
                    ..Default::default()
                },
                |ui| {
                    ui.vertical(|ui| {
                        // 1. Toggle
                        let mut on = true;
                        let r = kit_toggle(ui, &mut on, "Bloom", spec, &tokens, false);
                        assert!(r.rect.height() >= KIT_MIN_TARGET);
                        rendered += 1;

                        // 2. Slider
                        let mut val = 42.0_f64;
                        let r = kit_slider(ui, &mut val, 0.0..=100.0, "%", spec, &tokens, false);
                        assert!(r.rect.height() >= KIT_MIN_TARGET);
                        rendered += 1;

                        // 3. Button + Hold-to-confirm
                        let b =
                            kit_button(ui, "Apply", KitButtonKind::Primary, 96.0, spec, &tokens);
                        assert!(b.rect.height() >= KIT_MIN_TARGET);
                        let (hb, confirmed) =
                            kit_hold_to_confirm_button(ui, "Hold to Quit", spec, &tokens, false);
                        assert!(hb.rect.height() >= KIT_MIN_TARGET);
                        assert!(!confirmed);
                        rendered += 1;

                        // 4. Horizontal sub-tab strip
                        let mut tab = 1usize;
                        let _ = kit_sub_tab_strip(
                            ui,
                            ("subtab", style),
                            1,
                            &["CPU", "Memory", "Disks"],
                            &mut tab,
                            spec,
                            &tokens,
                            false,
                        );
                        rendered += 1;

                        // 5. Status pill
                        let p = kit_status_pill(ui, "Healthy", StatusTone::Healthy, spec, &tokens);
                        assert!(p.rect.width() > 0.0 && p.rect.height() > 0.0);
                        rendered += 1;

                        // 6. Segmented selector
                        let mut seg = 0usize;
                        let _ = kit_segmented_selector(
                            ui,
                            ("seg", style),
                            1,
                            &["List", "Tree", "Group"],
                            &mut seg,
                            spec,
                            &tokens,
                            false,
                        );
                        rendered += 1;

                        // 7. Scannable table header & row (5 actions passed -> 3 inline + 2 overflow)
                        let cols = [
                            KitTableColumn {
                                label: "Name",
                                width: 180.0,
                                align: Align::Min,
                            },
                            KitTableColumn {
                                label: "CPU",
                                width: 80.0,
                                align: Align::Max,
                            },
                        ];
                        let hdr = kit_table_header(ui, &cols, spec, &tokens);
                        assert!(hdr.rect.height() >= KIT_MIN_TARGET);
                        let actions = [
                            KitRowAction {
                                label: "I",
                                tooltip: "Inspect",
                            },
                            KitRowAction {
                                label: "P",
                                tooltip: "Pause",
                            },
                            KitRowAction {
                                label: "R",
                                tooltip: "Resume",
                            },
                            KitRowAction {
                                label: "Q",
                                tooltip: "Quit",
                            },
                            KitRowAction {
                                label: "F",
                                tooltip: "Force Quit",
                            },
                        ];
                        let row_res = kit_table_row(
                            ui,
                            1,
                            false,
                            28.0,
                            spec,
                            &tokens,
                            &actions,
                            &["Copy PID"],
                            |ui| {
                                ui.label("kernel_task");
                                kit_table_inline_progress(
                                    ui,
                                    60.0,
                                    0.42,
                                    tokens.accent,
                                    spec,
                                    &tokens,
                                );
                            },
                        );
                        assert_eq!(row_res.rendered_inline_count, MAX_INLINE_ROW_ACTIONS);
                        assert_eq!(row_res.overflow_count, 3);
                        rendered += 1;

                        // 8. Meter & Gauge (linear + AnalogDial + ArcRing + primary)
                        let m = kit_meter(ui, 120.0, 8.0, 0.65, tokens.accent, spec, &tokens);
                        assert!(m.rect.width() > 0.0);
                        let d = kit_analog_dial(ui, 96.0, 0.55, "CPU", "55%", spec, &tokens);
                        assert!(d.rect.width() >= 96.0);
                        let a = kit_arc_ring(
                            ui,
                            96.0,
                            &[(0.72, tokens.accent), (0.40, tokens.text_accent)],
                            "ARC",
                            "72%",
                            spec,
                            &tokens,
                        );
                        assert!(a.rect.width() >= 96.0);
                        let pg = kit_primary_gauge(ui, 96.0, 0.62, "Load", "62%", spec, &tokens);
                        assert!(pg.rect.width() > 0.0);
                        rendered += 1;
                    });
                },
            );
            out.textures_delta.clear();
        }
        assert_eq!(rendered, 13 * 8);
    }

    #[test]
    fn status_pill_contrast_clears_wcag_aa_across_all_styles_and_tones() {
        for style in UiStyle::ALL {
            for preset in [
                CrystalGlassPreset::NexusDefault,
                CrystalGlassPreset::CleanLight,
                CrystalGlassPreset::Minimalist,
                CrystalGlassPreset::CherryBlossom,
            ] {
                let meta = preset.metadata();
                let tokens = resolve_surface_tokens(
                    style,
                    &meta,
                    DisplayMode::Color,
                    1.0,
                    EnvFlags::default(),
                );
                for tone in StatusTone::ALL {
                    let (bg, fg, _) = resolve_status_pill_colors(tone, &tokens);
                    let r = contrast_ratio(fg, bg);
                    assert!(
                        r >= 4.5,
                        "{style:?} x {preset:?} x {tone:?}: contrast {r:.2}:1 < 4.5"
                    );
                }
            }
        }
    }

    #[test]
    fn gauges_survive_zero_size_empty_and_nan_inputs() {
        let ctx = egui::Context::default();
        let (spec, tokens) = tokens_for(UiStyle::Jarvis);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let _ = kit_analog_dial(ui, 0.0, f32::NAN, "", "", spec, &tokens);
            let _ = kit_analog_dial(ui, 96.0, f32::NAN, "T", "--", spec, &tokens);
            let _ = kit_arc_ring(ui, 0.0, &[], "", "", spec, &tokens);
            let _ = kit_arc_ring(
                ui,
                96.0,
                &[(f32::INFINITY, tokens.accent)],
                "R",
                "--",
                spec,
                &tokens,
            );
            let _ = kit_meter(
                ui,
                f32::NAN,
                f32::NAN,
                f32::NAN,
                tokens.accent,
                spec,
                &tokens,
            );
        });
        out.textures_delta.clear();
    }

    #[test]
    fn vista_analog_dial_emits_glass_dome_and_aurora_bezel_shapes() {
        let ctx = egui::Context::default();
        let (spec, tokens) = tokens_for(UiStyle::WindowsVista);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(240.0, 240.0))),
                ..Default::default()
            },
            |ui| {
                let r = kit_primary_gauge(ui, 96.0, 0.68, "CPU", "68%", spec, &tokens);
                assert!(r.rect.width() >= 96.0 && r.rect.height() >= 96.0);
            },
        );
        out.textures_delta.clear();
        let has_dial_circles = out
            .shapes
            .iter()
            .filter(|cs| matches!(cs.shape, Shape::Circle(_)))
            .count()
            >= 5;
        assert!(
            has_dial_circles,
            "Vista AnalogDial must emit outer aurora ring, face, bevels, and hub"
        );
        let has_dome_reflection = out
            .shapes
            .iter()
            .any(|cs| matches!(cs.shape, Shape::Mesh(_) | Shape::Path(_)));
        assert!(
            has_dome_reflection,
            "Vista AnalogDial must emit curved glass dome specular reflection"
        );
    }

    #[test]
    fn batch_a_native_controls_render_distinctly() {
        let ctx = egui::Context::default();
        for style in [
            UiStyle::Windows7,
            UiStyle::WindowsVista,
            UiStyle::Minimalist,
        ] {
            let (spec, tokens) = tokens_for(style);
            let mut on = true;
            let mut slider_v = 55.0_f64;
            let mut tab = 1usize;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 240.0))),
                    ..Default::default()
                },
                |ui| {
                    let _ = kit_toggle(ui, &mut on, "Option", spec, &tokens, true);
                    let _ = kit_slider(ui, &mut slider_v, 0.0..=100.0, "%", spec, &tokens, true);
                    let _ = kit_sub_tab_strip(
                        ui,
                        ("batch_a_tab", style),
                        1,
                        &["Overview", "Details", "History"],
                        &mut tab,
                        spec,
                        &tokens,
                        true,
                    );
                    let _ = kit_status_pill(ui, "Healthy", StatusTone::Healthy, spec, &tokens);
                },
            );
            out.textures_delta.clear();
            assert!(
                !out.shapes.is_empty(),
                "{style:?} native controls emitted no shapes"
            );
        }
    }

    #[test]
    fn batch_c_steampunk_analog_dial_and_tactile_controls() {
        let ctx = egui::Context::default();
        let (spec, tokens) = tokens_for(UiStyle::SteamPunk);
        let parchment = Color32::from_rgb(243, 232, 210);
        let brass = Color32::from_rgb(200, 155, 84);
        let crimson = Color32::from_rgb(176, 36, 36);
        let espresso = Color32::from_rgb(30, 21, 16);
        assert!(contrast_ratio(espresso, parchment) >= 4.5);

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
                ..Default::default()
            },
            |ui| {
                let dial_resp =
                    kit_primary_gauge(ui, 120.0, 0.62, "PRESSURE", "62%", spec, &tokens);
                assert!(dial_resp.rect.width() >= 119.0);
                let mut on = true;
                let tog_resp = kit_toggle(ui, &mut on, "Valve", spec, &tokens, true);
                assert!(tog_resp.rect.height() >= KIT_MIN_TARGET);
                let mut val = 48.0_f64;
                let sld_resp = kit_slider(ui, &mut val, 0.0..=100.0, "%", spec, &tokens, true);
                assert!(sld_resp.rect.height() >= KIT_MIN_TARGET);
            },
        );
        out.textures_delta.clear();

        let has_parchment = out
            .shapes
            .iter()
            .any(|cs| matches!(cs.shape, Shape::Circle(c) if c.fill == parchment));
        let has_brass_rim = out
            .shapes
            .iter()
            .any(|cs| matches!(cs.shape, Shape::Circle(c) if c.fill == brass));
        let has_crimson_needle = out.shapes.iter().any(
            |cs| matches!(cs.shape, Shape::LineSegment { stroke, .. } if stroke.color == crimson),
        );
        assert!(
            has_parchment,
            "SteamPunk dial must render warm parchment face"
        );
        assert!(
            has_brass_rim,
            "SteamPunk dial/controls must render antique brass"
        );
        assert!(
            has_crimson_needle,
            "SteamPunk dial must render crimson pressure needle"
        );
    }
}
