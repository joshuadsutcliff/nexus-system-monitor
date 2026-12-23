//! Pure, zero-unsafe egui painters and motion helpers driven by [`StyleSpec`] and
//! [`ResolvedStyleTokens`].
//!
//! Every motion helper takes `reduced_motion` as a parameter. Nothing here calls the OS.
//! Painters never panic on zero-size, negative-size or non-finite rects: they return early.
#![forbid(unsafe_code)]

use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::style::{CardChrome, MeterVariant, ResolvedStyleTokens, StyleSpec, UiStyle};

/// Minimum interactive target edge, in points.
const MIN_TARGET: f32 = 24.0;
/// Focus ring stroke width, in points.
const FOCUS_RING_WIDTH: f32 = 2.0;
/// Destructive-action red; white label text on it reaches at least 4.5:1.
const DANGER_RED: Color32 = Color32::from_rgb(176, 36, 36);
/// Default hold duration for destructive confirmation, in seconds (~700 ms).
pub const DEFAULT_HOLD_SECS: f32 = 0.7;
/// Release drain runs this many times faster than the rise.
const HOLD_DRAIN_FACTOR: f32 = 4.0;
/// Hold progress older than this (widget not drawn) resets to zero, in seconds.
const HOLD_STALE_SECS: f64 = 0.25;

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
fn cr(radius: f32) -> CornerRadius {
    let r = if radius.is_finite() { radius } else { 0.0 };
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// Opaque colour `c` with 8-bit opacity `alpha` in `[0, 1]`.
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
// Pure motion helpers
// ---------------------------------------------------------------------------

/// Critically damped spring step (zeta = 1) using the exact closed-form solution.
///
/// Returns the new position and updates `velocity`. The result never crosses `target`:
/// if the closed form would cross it (only possible with an initial velocity pointing
/// through the target), the value snaps to `target` with velocity 0. With
/// `reduced_motion`, or a non-positive `omega`, the value snaps immediately.
pub fn critically_damped_step(
    current: f32,
    velocity: &mut f32,
    target: f32,
    dt: f32,
    omega: f32,
    reduced_motion: bool,
) -> f32 {
    if reduced_motion
        || omega.is_nan()
        || omega <= 0.0
        || !current.is_finite()
        || !target.is_finite()
    {
        *velocity = 0.0;
        return target;
    }
    if dt <= 0.0 || !dt.is_finite() {
        return current;
    }
    let d0 = f64::from(current) - f64::from(target);
    let v0 = if velocity.is_finite() {
        f64::from(*velocity)
    } else {
        0.0
    };
    let w = f64::from(omega);
    let t = f64::from(dt);
    let b = v0 + w * d0;
    let decay = (-w * t).exp();
    let d1 = (d0 + b * t) * decay;
    let v1 = (b - w * (d0 + b * t)) * decay;
    let crossed = d0 != 0.0 && d1 * d0 < 0.0;
    if crossed || !d1.is_finite() || !v1.is_finite() {
        *velocity = 0.0;
        return target;
    }
    *velocity = v1 as f32;
    (f64::from(target) + d1) as f32
}

/// Advances hold-to-confirm progress in `[0, 1]`.
///
/// Rises at `1 / hold_secs` per second while `held`. Drains four times faster once
/// released. With `reduced_motion` the value snaps to 0 on release (the hold itself
/// still takes `hold_secs`, because it is the safety interlock).
pub fn advance_hold_progress(
    progress: f32,
    held: bool,
    dt: f32,
    hold_secs: f32,
    reduced_motion: bool,
) -> f32 {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if !held && reduced_motion {
        return 0.0;
    }
    let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
    let secs = if hold_secs.is_finite() && hold_secs > 0.0 {
        hold_secs
    } else {
        DEFAULT_HOLD_SECS
    };
    let rate = 1.0 / secs;
    let next = if held {
        p + rate * dt
    } else {
        p - rate * HOLD_DRAIN_FACTOR * dt
    };
    next.clamp(0.0, 1.0)
}

/// Slashed-zero telemetry formatting.
///
/// The text keeps ASCII `0`. The slash comes from the glyph itself: telemetry readouts
/// render in `FontFamily::Monospace`, which is the bundled JetBrains Mono (slashed/dotted
/// zero). Substituting `Ø` (U+00D8) would corrupt copy/paste and screen-reader output.
pub fn format_slashed_zero_telemetry(text: &str) -> String {
    text.to_owned()
}

/// Rolling odometer value: moves `displayed` toward `target` with a critically damped
/// spring ([`critically_damped_step`], zero bounce). `rate` is the spring `omega` (1/s).
///
/// Never overshoots. Snaps to `target` (velocity 0) when `reduced_motion`, when
/// `rate`/values are not usable, or when within a 0.001 relative epsilon.
pub fn rolling_odometer_value(
    displayed: f32,
    velocity: &mut f32,
    target: f32,
    dt: f32,
    rate: f32,
    reduced_motion: bool,
) -> f32 {
    if reduced_motion || !displayed.is_finite() || !target.is_finite() {
        *velocity = 0.0;
        return target;
    }
    if dt <= 0.0 || !dt.is_finite() {
        return displayed;
    }
    let next = critically_damped_step(displayed, velocity, target, dt, rate, false);
    let eps = 0.001 * target.abs().max(1.0);
    if (target - next).abs() <= eps {
        *velocity = 0.0;
        target
    } else {
        next
    }
}

/// Per-digit odometer transition for decimal `place` (0 = ones) of a non-negative
/// `displayed` value. Returns `(from_digit, to_digit, fraction)`; `fraction` in `[0, 1)`
/// is how far `from_digit` has slid up and out. Higher places only roll while every
/// lower place is in its last step (the mechanical carry). With `reduced_motion` the
/// fraction is always 0 (instant snap).
pub fn odometer_digit_transition(
    displayed: f32,
    place: u32,
    reduced_motion: bool,
) -> (u8, u8, f32) {
    let v = if displayed.is_finite() {
        f64::from(displayed).max(0.0)
    } else {
        0.0
    };
    let scale = 10f64.powi(place.min(30) as i32);
    let whole = (v / scale).floor();
    let from = (whole % 10.0) as u8;
    let to = (from + 1) % 10;
    if reduced_motion {
        return (from, to, 0.0);
    }
    // Position within the lower places, in units of the ones place.
    let lower = v - whole * scale;
    let frac = (lower - (scale - 1.0)).clamp(0.0, 1.0);
    let frac = if frac >= 1.0 { 0.0 } else { frac as f32 };
    (from, to, frac)
}

/// Paints `displayed` as a rolling odometer of `digits` monospace digits in `rect`.
/// Changing digits slide vertically inside a clip rect. With `reduced_motion` every
/// digit snaps with zero offset.
pub fn paint_rolling_odometer(
    painter: &Painter,
    rect: Rect,
    displayed: f32,
    digits: u32,
    font: FontId,
    color: Color32,
    reduced_motion: bool,
) {
    if !paintable(rect) || digits == 0 {
        return;
    }
    let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let cell_w = rect.width() / digits as f32;
    let h = rect.height();
    for i in 0..digits {
        let place = digits - 1 - i;
        let (from, to, frac) = odometer_digit_transition(displayed, place, reduced_motion);
        let cell = Rect::from_min_size(
            Pos2::new(rect.min.x + cell_w * i as f32, rect.min.y),
            Vec2::new(cell_w, h),
        );
        let offset = frac * h;
        let center = cell.center();
        clipped.text(
            Pos2::new(center.x, center.y - offset),
            egui::Align2::CENTER_CENTER,
            char::from(b'0' + from),
            font.clone(),
            color,
        );
        if frac > 0.0 {
            clipped.text(
                Pos2::new(center.x, center.y - offset + h),
                egui::Align2::CENTER_CENTER,
                char::from(b'0' + to),
                font.clone(),
                color,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Painters
// ---------------------------------------------------------------------------

/// 2.0 px focus ring on `rect.expand(2.0)`.
pub fn draw_focus_ring(painter: &Painter, rect: Rect, rounding: f32, tokens: &ResolvedStyleTokens) {
    draw_focus_ring_color(painter, rect, rounding, tokens.focus_ring);
}

/// 2.0 px focus ring on `rect.expand(2.0)` in an explicit `color`.
pub fn draw_focus_ring_color(painter: &Painter, rect: Rect, rounding: f32, color: Color32) {
    if !paintable(rect) {
        return;
    }
    painter.rect_stroke(
        rect.expand(FOCUS_RING_WIDTH),
        cr(rounding + FOCUS_RING_WIDTH),
        Stroke::new(FOCUS_RING_WIDTH, color),
        StrokeKind::Outside,
    );
}

/// Returns `accent` if it reaches 3:1 against `surface`, else black or white,
/// whichever contrasts more with `surface`.
pub fn solve_focus_ring_color(accent: Color32, surface: Color32) -> Color32 {
    if crate::style::contrast_ratio(accent, surface) >= 3.0 {
        return accent;
    }
    let black = crate::style::contrast_ratio(Color32::BLACK, surface);
    let white = crate::style::contrast_ratio(Color32::WHITE, surface);
    if black >= white {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Collects shapes with the subset of the `Painter` API the card chrome uses, so the
/// chrome can fill a slot reserved behind content laid out later.
struct ShapeSink(std::cell::RefCell<Vec<egui::Shape>>);

impl ShapeSink {
    fn new() -> Self {
        Self(std::cell::RefCell::new(Vec::new()))
    }

    fn add(&self, shape: egui::Shape) {
        self.0.borrow_mut().push(shape);
    }

    fn rect_filled(&self, rect: Rect, corner: CornerRadius, color: Color32) {
        self.add(egui::Shape::rect_filled(rect, corner, color));
    }

    fn rect_stroke(&self, rect: Rect, corner: CornerRadius, stroke: Stroke, kind: StrokeKind) {
        self.add(egui::Shape::rect_stroke(rect, corner, stroke, kind));
    }

    fn hline(&self, x: impl Into<egui::Rangef>, y: f32, stroke: Stroke) {
        self.add(egui::Shape::hline(x, y, stroke));
    }

    fn line_segment(&self, points: [Pos2; 2], stroke: Stroke) {
        self.add(egui::Shape::line_segment(points, stroke));
    }

    fn into_shapes(self) -> Vec<egui::Shape> {
        self.0.into_inner()
    }
}

fn draw_scanlines(painter: &ShapeSink, rect: Rect, alpha: f32, color: Color32) {
    let mut step = 3.0_f32;
    while rect.height() / step > 512.0 {
        step *= 2.0;
    }
    let col = with_alpha(color, alpha);
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        painter.hline(rect.x_range(), y, Stroke::new(1.0, col));
        y += step;
    }
}

fn draw_brackets(painter: &ShapeSink, rect: Rect, len: f32, stroke: Stroke) {
    let l = len.min(rect.width().min(rect.height()) * 0.5).max(0.0);
    let (tl, tr, bl, br) = (
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    );
    for (c, dx, dy) in [
        (tl, 1.0, 1.0),
        (tr, -1.0, 1.0),
        (bl, 1.0, -1.0),
        (br, -1.0, -1.0),
    ] {
        painter.line_segment([c, Pos2::new(c.x + dx * l, c.y)], stroke);
        painter.line_segment([c, Pos2::new(c.x, c.y + dy * l)], stroke);
    }
}

/// Paints the style's card chrome (11 treatments, selected by `spec.widgets.card_chrome`).
pub fn draw_styled_card_chrome(
    painter: &Painter,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    hovered: bool,
    selected: bool,
) {
    painter.extend(styled_card_chrome_shapes(
        rect, spec, tokens, hovered, selected,
    ));
}

/// The shapes [`draw_styled_card_chrome`] paints. Use it to fill a `Shape::Noop` slot
/// reserved before the card content, so the chrome sits behind content of unknown height.
pub fn styled_card_chrome_shapes(
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    hovered: bool,
    selected: bool,
) -> Vec<egui::Shape> {
    let sink = ShapeSink::new();
    card_chrome_into(&sink, rect, spec, tokens, hovered, selected);
    sink.into_shapes()
}

fn card_chrome_into(
    painter: &ShapeSink,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    hovered: bool,
    selected: bool,
) {
    if !paintable(rect) {
        return;
    }
    let radius = spec.geometry.card_radius;
    let hair = spec.geometry.hairline_width.max(0.5);
    let corner = cr(radius);
    let fill = with_alpha(tokens.card_fill, tokens.card_alpha);
    let hover_boost = if hovered { 1.0 } else { 0.0 };
    let border = if selected {
        tokens.accent
    } else {
        tokens.border
    };
    let border_w = if selected { hair + 1.0 } else { hair };
    let border_stroke = Stroke::new(border_w, border);
    let spec_a = spec.surface.top_specular_alpha + 0.06 * hover_boost;
    let top_edge = |inset: f32| {
        painter.hline(
            (rect.left() + inset)..=(rect.right() - inset).max(rect.left() + inset),
            rect.top() + 0.5,
            Stroke::new(1.0, with_alpha(tokens.specular, spec_a)),
        );
    };

    match spec.widgets.card_chrome {
        CardChrome::ModernGlassSpecular => {
            painter.rect_filled(rect, corner, fill);
            top_edge(radius * 0.6);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
        }
        CardChrome::MacOsOpticalRim => {
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
            painter.rect_stroke(
                rect.shrink(spec.surface.inner_rim_width.max(0.5)),
                cr(radius - spec.surface.inner_rim_width),
                Stroke::new(1.0, with_alpha(tokens.specular, spec_a * 0.7)),
                StrokeKind::Inside,
            );
        }
        CardChrome::KdeBreezeFrame => {
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
            let rail = Rect::from_min_max(
                rect.left_top(),
                Pos2::new((rect.left() + 3.0).min(rect.right()), rect.bottom()),
            );
            painter.rect_filled(rail, cr(radius.min(2.0)), tokens.accent);
        }
        CardChrome::Windows11Mica => {
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(hair, with_alpha(tokens.border, 0.8)),
                StrokeKind::Inside,
            );
            top_edge(radius);
        }
        CardChrome::Windows7AeroGloss => {
            painter.rect_filled(rect, corner, fill);
            let half = Rect::from_min_max(
                rect.left_top(),
                Pos2::new(rect.right(), rect.top() + rect.height() * 0.5),
            );
            painter.rect_filled(
                half.shrink2(Vec2::new(1.0, 1.0).min(half.size() * 0.5)),
                cr(radius - 1.0),
                with_alpha(tokens.specular, spec.surface.top_specular_alpha * 0.5),
            );
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(1.0, tokens.bevel_dark),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(1.0),
                cr(radius - 1.0),
                Stroke::new(
                    1.0,
                    with_alpha(tokens.bevel_light, spec.surface.bevel_light_alpha),
                ),
                StrokeKind::Inside,
            );
        }
        CardChrome::VistaJewelRim => {
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(1.5, tokens.bevel_dark),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(1.5),
                cr(radius - 1.5),
                Stroke::new(
                    1.0,
                    with_alpha(tokens.bevel_light, spec.surface.bevel_light_alpha),
                ),
                StrokeKind::Inside,
            );
            top_edge(radius);
        }
        CardChrome::XpLunaGradient => {
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(2.0, tokens.bevel_dark),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(2.0),
                cr(radius - 2.0),
                Stroke::new(
                    1.0,
                    with_alpha(tokens.bevel_light, spec.surface.bevel_light_alpha),
                ),
                StrokeKind::Inside,
            );
            // Crisp 5 px Luna blue -> sky accent strip, flush on the top inner edge.
            let inner = rect.shrink(2.0);
            if paintable(inner) {
                let h = LUNA_STRIP_HEIGHT.min(inner.height());
                let strip = Rect::from_min_size(inner.min, Vec2::new(inner.width(), h));
                let mut mesh = egui::Mesh::default();
                let i = mesh.vertices.len() as u32;
                for (p, c) in [
                    (strip.left_top(), LUNA_STRIP_TOP),
                    (strip.right_top(), LUNA_STRIP_TOP),
                    (strip.right_bottom(), LUNA_STRIP_BOTTOM),
                    (strip.left_bottom(), LUNA_STRIP_BOTTOM),
                ] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: p,
                        uv: egui::epaint::WHITE_UV,
                        color: c,
                    });
                }
                mesh.indices
                    .extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
                painter.add(egui::Shape::mesh(mesh));
            }
        }
        CardChrome::RetroCrtBezel => {
            painter.rect_filled(rect, cr(radius.min(2.0)), fill);
            painter.rect_stroke(
                rect,
                cr(radius.min(2.0)),
                Stroke::new(2.0, tokens.border),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(3.0),
                CornerRadius::ZERO,
                Stroke::new(1.0, with_alpha(tokens.bevel_dark, 0.8)),
                StrokeKind::Inside,
            );
            if tokens.scanline_alpha > 0.0 {
                draw_scanlines(
                    painter,
                    rect.shrink(1.0),
                    tokens.scanline_alpha,
                    tokens.text_accent,
                );
            }
        }
        CardChrome::FuturisticBrackets => {
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(hair, with_alpha(tokens.accent, 0.35 + 0.2 * hover_boost)),
                StrokeKind::Inside,
            );
            draw_brackets(
                painter,
                rect,
                spec.geometry.corner_bracket_len,
                Stroke::new(1.5, tokens.accent),
            );
        }
        CardChrome::MinimalistRule => {
            painter.rect_filled(rect, CornerRadius::ZERO, fill);
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(hair, border),
            );
        }
        CardChrome::FancyLayered => {
            let shadow = rect.translate(Vec2::new(0.0, 2.0 + 2.0 * hover_boost));
            painter.rect_filled(shadow, corner, with_alpha(tokens.bevel_dark, 0.25));
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
            painter.rect_stroke(
                rect.shrink(spec.surface.inner_rim_width.max(0.5)),
                cr(radius - spec.surface.inner_rim_width),
                Stroke::new(1.0, with_alpha(tokens.specular, spec_a)),
                StrokeKind::Inside,
            );
        }
    }
    if selected {
        painter.rect_stroke(
            rect,
            corner,
            Stroke::new(1.0, with_alpha(tokens.accent, 0.5)),
            StrokeKind::Outside,
        );
    }
}

/// Extra high-contrast cues so every style thumbnail reads clearly at picker size.
fn paint_mini_card_contrast(
    painter: &Painter,
    card: Rect,
    style: UiStyle,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    scale: f32,
) {
    if !paintable(card) {
        return;
    }
    let radius = cr(spec.geometry.card_radius * scale);
    // Mini card outline (the Minimalist hairline rule is drawn separately below).
    if style != UiStyle::Minimalist {
        painter.rect_stroke(
            card,
            radius,
            Stroke::new(1.0, with_alpha(tokens.text_secondary, 0.65)),
            StrokeKind::Inside,
        );
    }
    let sink = ShapeSink::new();
    match style {
        UiStyle::Futuristic => {
            let len = (spec.geometry.corner_bracket_len * scale).max(6.0);
            draw_brackets(&sink, card, len, Stroke::new(2.0, tokens.text_accent));
        }
        UiStyle::Windows7 | UiStyle::WindowsVista => {
            let gloss = Rect::from_min_size(
                card.min + Vec2::splat(1.0),
                Vec2::new(
                    (card.width() - 2.0).max(0.0),
                    (card.height() * 0.45 - 1.0).max(0.0),
                ),
            );
            sink.rect_filled(gloss, radius, Color32::from_white_alpha(110));
        }
        UiStyle::WindowsXp => {
            let h = (5.0 * scale).clamp(4.0, card.height() * 0.5);
            let bar = Rect::from_min_size(card.min, Vec2::new(card.width(), h));
            sink.rect_filled(bar, CornerRadius::ZERO, LUNA_STRIP_TOP);
            sink.hline(
                bar.x_range(),
                bar.bottom() - 0.5,
                Stroke::new(1.0, LUNA_STRIP_BOTTOM),
            );
        }
        UiStyle::Retro => {
            draw_scanlines(&sink, card.shrink(1.0), 0.45, tokens.text_accent);
        }
        UiStyle::Minimalist => {
            sink.hline(
                card.x_range(),
                card.bottom() - 0.5,
                Stroke::new(1.0, tokens.text_primary),
            );
        }
        _ => {}
    }
    painter.extend(sink.into_shapes());
}

/// Scaled vector mini preview for the Settings style picker.
pub fn draw_style_mini_preview(
    ui: &mut egui::Ui,
    rect: Rect,
    style: UiStyle,
    tokens: &ResolvedStyleTokens,
) {
    if !paintable(rect) {
        return;
    }
    let spec = style.spec();
    let painter = ui.painter();
    let scale = (rect.width() / 160.0).clamp(0.2, 2.0);
    painter.rect_filled(
        rect,
        cr(spec.geometry.window_radius * scale),
        with_alpha(tokens.window_fill, tokens.window_alpha.max(0.9)),
    );
    let pad = 6.0 * scale;
    let side_w = (spec.geometry.sidebar_width * scale * 0.25).clamp(4.0, rect.width() * 0.3);
    let side = Rect::from_min_size(
        rect.min + Vec2::splat(pad),
        Vec2::new(side_w, (rect.height() - 2.0 * pad).max(0.0)),
    );
    painter.rect_filled(
        side,
        cr(spec.geometry.panel_radius * scale),
        with_alpha(tokens.sidebar_fill, tokens.sidebar_alpha.max(0.9)),
    );
    // High-contrast mini sidebar: outline plus accent nav ticks.
    painter.rect_stroke(
        side,
        cr(spec.geometry.panel_radius * scale),
        Stroke::new(1.0, with_alpha(tokens.text_secondary, 0.7)),
        StrokeKind::Inside,
    );
    for k in 0..3 {
        let y = side.top() + (5.0 + 7.0 * k as f32) * scale;
        let tick = Rect::from_min_size(
            Pos2::new(side.left() + 3.0 * scale, y),
            Vec2::new(
                (side.width() - 6.0 * scale).max(1.0),
                (2.5 * scale).max(1.5),
            ),
        );
        if tick.bottom() < side.bottom() {
            let a = if k == 0 { 1.0 } else { 0.6 };
            painter.rect_filled(tick, CornerRadius::ZERO, with_alpha(tokens.text_accent, a));
        }
    }
    let body = Rect::from_min_max(
        Pos2::new(side.right() + pad, rect.top() + pad),
        Pos2::new(rect.right() - pad, rect.bottom() - pad),
    );
    if paintable(body) {
        let card = Rect::from_min_size(body.min, Vec2::new(body.width(), body.height() * 0.6));
        draw_styled_card_chrome(painter, card, spec, tokens, false, false);
        paint_mini_card_contrast(painter, card, style, spec, tokens, scale);
        let bar = Rect::from_min_size(
            Pos2::new(body.left(), card.bottom() + pad),
            Vec2::new(body.width(), (body.height() * 0.15).max(2.0)),
        );
        if paintable(bar) && bar.bottom() <= rect.bottom() {
            draw_styled_meter(painter, bar, 0.65, spec, tokens, tokens.accent);
        }
    }
}

/// Luna accent strip stops: Luna blue (top) -> sky (bottom).
const LUNA_STRIP_TOP: Color32 = Color32::from_rgb(0x1C, 0x57, 0xC9);
const LUNA_STRIP_BOTTOM: Color32 = Color32::from_rgb(0x6F, 0xB4, 0xF2);
/// Filled bar height of the Futuristic `HudTicks` meter.
const HUD_BAR_HEIGHT: f32 = 5.0;
/// Height of the Luna card accent strip (XP).
const LUNA_STRIP_HEIGHT: f32 = 5.0;

/// Paints a meter for `spec.widgets.meter_variant`. `fraction` is clamped to `[0, 1]`.
pub fn draw_styled_meter(
    painter: &Painter,
    rect: Rect,
    fraction: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    color: Color32,
) {
    if !paintable(rect) {
        return;
    }
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let track = with_alpha(tokens.border, 0.35);
    let r = cr(spec.geometry.control_radius.min(rect.height() * 0.5));
    let fill_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width() * f, rect.height()));
    match spec.widgets.meter_variant {
        MeterVariant::SmoothBar => {
            painter.rect_filled(rect, r, track);
            if f > 0.0 {
                painter.rect_filled(fill_rect, r, color);
            }
        }
        MeterVariant::SegmentedVfd => {
            let seg_w = 4.0;
            let gap = 2.0;
            let n = ((rect.width() + gap) / (seg_w + gap))
                .floor()
                .clamp(1.0, 256.0) as usize;
            let lit = (f * n as f32).round() as usize;
            for i in 0..n {
                let x = rect.left() + i as f32 * (seg_w + gap);
                let seg =
                    Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(seg_w, rect.height()));
                painter.rect_filled(seg, CornerRadius::ZERO, if i < lit { color } else { track });
            }
        }
        MeterVariant::GlossBar => {
            painter.rect_filled(rect, r, track);
            if f > 0.0 {
                painter.rect_filled(fill_rect, r, color);
                let gloss = Rect::from_min_size(
                    fill_rect.min,
                    Vec2::new(fill_rect.width(), fill_rect.height() * 0.5),
                );
                painter.rect_filled(gloss, r, with_alpha(tokens.specular, 0.35));
            }
            painter.rect_stroke(rect, r, Stroke::new(1.0, tokens.border), StrokeKind::Inside);
        }
        MeterVariant::HudTicks => {
            // Crisp 5 px filled bar centred in the rect, with a subtle outer glow along the
            // filled fraction, then precision tick notches over the track.
            let n = 20usize;
            let bar_h = HUD_BAR_HEIGHT.min(rect.height());
            let bar = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), bar_h));
            painter.rect_filled(bar, CornerRadius::ZERO, track);
            if f > 0.0 {
                let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * f, bar.height()));
                painter.rect_stroke(
                    fill.expand(1.0),
                    CornerRadius::ZERO,
                    Stroke::new(1.5, with_alpha(color, 0.30)),
                    StrokeKind::Outside,
                );
                painter.rect_filled(fill, CornerRadius::ZERO, color);
            }
            let notch = with_alpha(tokens.text_secondary, 0.85);
            for i in 0..=n {
                let x = (rect.left() + rect.width() * i as f32 / n as f32)
                    .clamp(rect.left() + 0.5, rect.right() - 0.5);
                let major = i % 5 == 0;
                let h = if major {
                    rect.height()
                } else {
                    rect.height() * 0.5
                };
                painter.vline(
                    x,
                    (rect.bottom() - h)..=rect.bottom(),
                    Stroke::new(1.0, notch),
                );
            }
        }
        MeterVariant::HairlineProgress => {
            let y = rect.center().y;
            painter.hline(rect.x_range(), y, Stroke::new(1.0, track));
            if f > 0.0 {
                painter.hline(fill_rect.x_range(), y, Stroke::new(2.0, color));
            }
        }
    }
}

/// Active sidebar row highlight with an outward bleed of `bleed` points.
pub fn draw_optical_row_highlight(
    painter: &Painter,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    bleed: f32,
) {
    if !paintable(rect) {
        return;
    }
    let b = if bleed.is_finite() {
        bleed.clamp(0.0, 16.0)
    } else {
        0.0
    };
    let radius = spec.geometry.control_radius;
    painter.rect_filled(
        rect.expand(b),
        cr(radius + b),
        with_alpha(tokens.accent, 0.12),
    );
    painter.rect_filled(rect, cr(radius), with_alpha(tokens.accent, 0.22));
    painter.rect_stroke(
        rect,
        cr(radius),
        Stroke::new(
            1.0,
            with_alpha(tokens.specular, spec.surface.top_specular_alpha),
        ),
        StrokeKind::Inside,
    );
}

/// Hold-to-confirm destructive button. Returns the response and `true` on the frame the
/// hold completes. Progress lives in egui temp memory. Space/Enter hold works while
/// focused. Minimum size 24x24 and a 2.0 px focus ring.
pub fn hold_to_confirm_button(
    ui: &mut egui::Ui,
    label: &str,
    hold_secs: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> (egui::Response, bool) {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, tokens.text_primary);
    let size = Vec2::new(
        (galley.size().x + 24.0).max(MIN_TARGET),
        (galley.size().y + 12.0).max(MIN_TARGET),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));

    let enabled = ui.is_enabled();
    let key_held = resp.has_focus()
        && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter));
    let held = enabled && (resp.is_pointer_button_down_on() || key_held);
    let (dt, now) = ui.input(|i| (i.stable_dt, i.time));

    // Progress and the time it was last drawn. A widget that was not drawn for a while
    // (dialog closed mid-hold) starts again from zero.
    let id = resp.id.with("hold_to_confirm");
    let (stored, last_seen) = ui
        .ctx()
        .data_mut(|d| d.get_temp::<(f32, f64)>(id))
        .unwrap_or((0.0, now));
    let prev = if now - last_seen > HOLD_STALE_SECS {
        0.0
    } else {
        stored
    };
    let mut progress = advance_hold_progress(prev, held, dt, hold_secs, reduced_motion);
    let confirmed = progress >= 1.0;
    if confirmed {
        progress = 0.0;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, (progress, now)));
    if progress > 0.0 || held {
        ui.ctx().request_repaint();
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = spec.geometry.control_radius;
        let danger = DANGER_RED;
        painter.rect_filled(
            rect,
            cr(radius),
            with_alpha(tokens.card_fill, tokens.card_alpha),
        );
        if progress > 0.0 {
            let w = rect.width() * progress;
            let fill = Rect::from_min_size(rect.min, Vec2::new(w, rect.height()));
            painter.rect_filled(fill, cr(radius), with_alpha(danger, 0.55));
        }
        painter.rect_stroke(
            rect,
            cr(radius),
            Stroke::new(1.0, danger),
            StrokeKind::Inside,
        );
        let pos = rect.center() - galley.size() * 0.5;
        painter.galley(pos, galley, tokens.text_primary);
        if resp.has_focus() {
            draw_focus_ring(painter, rect, radius, tokens);
        }
    }
    (resp, confirmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solve_focus_ring_color_guarantees_3_to_1() {
        let weak = Color32::from_rgb(200, 200, 205);
        let light = Color32::from_rgb(245, 245, 245);
        let dark = Color32::from_rgb(20, 20, 24);
        let weak_dark = Color32::from_rgb(30, 30, 40);
        for (accent, surface) in [(weak, light), (weak_dark, dark)] {
            let c = solve_focus_ring_color(accent, surface);
            let r = crate::style::contrast_ratio(c, surface);
            assert!(r >= 3.0, "ring {r}");
        }
    }

    #[test]
    fn solve_focus_ring_color_keeps_good_accent() {
        let accent = Color32::from_rgb(0, 60, 160);
        let surface = Color32::from_rgb(245, 245, 245);
        assert!(crate::style::contrast_ratio(accent, surface) >= 3.0);
        assert_eq!(solve_focus_ring_color(accent, surface), accent);
    }

    #[test]
    fn danger_red_reaches_aa_against_white_text() {
        let ratio = crate::style::contrast_ratio(Color32::WHITE, DANGER_RED);
        assert!(ratio >= 4.5, "danger red contrast {ratio}");
    }

    #[test]
    fn damped_step_never_overshoots() {
        for &omega in &[0.5_f32, 1.0, 5.0, 20.0, 80.0, 400.0] {
            for &dt in &[
                0.0001_f32, 0.001, 0.008, 0.016, 0.05, 0.25, 1.0, 10.0, 1000.0,
            ] {
                for &(start, target) in &[(0.0_f32, 1.0_f32), (1.0, 0.0), (-3.0, 5.0), (7.0, -2.0)]
                {
                    let mut x = start;
                    let mut v = 0.0;
                    for _ in 0..2000 {
                        x = critically_damped_step(x, &mut v, target, dt, omega, false);
                        if target > start {
                            assert!(x <= target, "overshoot w={omega} dt={dt}: {x}");
                            assert!(x >= start);
                        } else {
                            assert!(x >= target, "overshoot w={omega} dt={dt}: {x}");
                            assert!(x <= start);
                        }
                    }
                    if omega * dt * 2000.0 >= 30.0 {
                        assert!((x - target).abs() < 1e-2 * (target - start).abs().max(1.0));
                    }
                }
            }
        }
    }

    #[test]
    fn damped_step_clamps_hostile_velocity() {
        let mut v = 500.0;
        let x = critically_damped_step(0.0, &mut v, 1.0, 0.1, 10.0, false);
        assert!(x <= 1.0);
    }

    #[test]
    fn damped_step_reduced_motion_snaps() {
        let mut v = 3.0;
        let x = critically_damped_step(0.0, &mut v, 1.0, 0.016, 10.0, true);
        assert_eq!(x, 1.0);
        assert_eq!(v, 0.0);
    }

    #[test]
    fn hold_progress_rises_drains_clamps() {
        let p = advance_hold_progress(0.0, true, 0.35, 0.7, false);
        assert!((p - 0.5).abs() < 1e-6);
        assert_eq!(advance_hold_progress(0.9, true, 10.0, 0.7, false), 1.0);
        let d = advance_hold_progress(0.5, false, 0.05, 0.7, false);
        assert!(d < 0.5 && d > 0.0);
        assert_eq!(advance_hold_progress(0.1, false, 10.0, 0.7, false), 0.0);
        assert_eq!(advance_hold_progress(f32::NAN, true, 0.0, 0.7, false), 0.0);
        assert_eq!(advance_hold_progress(2.0, true, 0.0, 0.7, false), 1.0);
    }

    #[test]
    fn hold_progress_reduced_motion_snaps_on_release_only() {
        assert_eq!(advance_hold_progress(0.6, false, 0.001, 0.7, true), 0.0);
        let p = advance_hold_progress(0.0, true, 0.35, 0.7, true);
        assert!((p - 0.5).abs() < 1e-6);
    }

    #[test]
    fn slashed_zero_formatting() {
        // ASCII '0' is kept; the slash comes from the monospace glyph.
        assert_eq!(format_slashed_zero_telemetry("100.05%"), "100.05%");
        assert!(!format_slashed_zero_telemetry("0").contains('\u{D8}'));
        assert_eq!(format_slashed_zero_telemetry("abc 123"), "abc 123");
        assert_eq!(format_slashed_zero_telemetry(""), "");
    }

    #[test]
    fn odometer_interpolates_and_snaps() {
        let mut v = 0.0;
        let n = rolling_odometer_value(0.0, &mut v, 100.0, 0.05, 10.0, false);
        assert!(n > 0.0 && n < 100.0);
        let mut x = 0.0;
        let mut v = 0.0;
        for _ in 0..1000 {
            x = rolling_odometer_value(x, &mut v, 100.0, 0.05, 10.0, false);
            assert!(x <= 100.0, "no overshoot");
        }
        assert_eq!(x, 100.0);
        let mut v = 3.0;
        assert_eq!(
            rolling_odometer_value(0.0, &mut v, 100.0, 0.016, 10.0, true),
            100.0
        );
        assert_eq!(v, 0.0);
        let mut v = 0.0;
        assert_eq!(
            rolling_odometer_value(5.0, &mut v, 5.0, 0.016, 10.0, false),
            5.0
        );
    }

    #[test]
    fn odometer_digit_transition_fraction() {
        // Ones place slides by the fractional part.
        let (f, t, p) = odometer_digit_transition(12.25, 0, false);
        assert_eq!((f, t), (2, 3));
        assert!((p - 0.25).abs() < 1e-4);
        // Tens place holds while the ones place is not in its last step.
        assert_eq!(odometer_digit_transition(12.25, 1, false), (1, 2, 0.0));
        // Tens place rolls with the carry from 19 -> 20.
        let (f, t, p) = odometer_digit_transition(19.5, 1, false);
        assert_eq!((f, t), (1, 2));
        assert!((p - 0.5).abs() < 1e-4);
        // 9 wraps to 0.
        assert_eq!(odometer_digit_transition(9.0, 0, false).1, 0);
        // Reduced motion snaps with zero offset.
        assert_eq!(odometer_digit_transition(19.5, 1, true), (1, 2, 0.0));
        assert_eq!(odometer_digit_transition(12.25, 0, true).2, 0.0);
        // Non-finite and negative input is safe.
        assert_eq!(odometer_digit_transition(f32::NAN, 0, false), (0, 1, 0.0));
        assert_eq!(odometer_digit_transition(-4.0, 0, false), (0, 1, 0.0));
    }

    #[test]
    fn painters_survive_zero_size_rects() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let tokens = crate::style::resolve_surface_tokens(
                UiStyle::ModernGlass,
                &crate::theme::CrystalGlassPreset::ALL[0].metadata(),
                nexus_core::DisplayMode::Color,
                1.0,
                crate::style::EnvFlags::default(),
            );
            let zero = Rect::from_min_size(Pos2::ZERO, Vec2::ZERO);
            for style in UiStyle::ALL {
                let spec = style.spec();
                draw_focus_ring(&painter, zero, 4.0, &tokens);
                draw_styled_card_chrome(&painter, zero, spec, &tokens, true, true);
                draw_styled_meter(&painter, zero, 0.5, spec, &tokens, tokens.accent);
                draw_optical_row_highlight(&painter, zero, spec, &tokens, 4.0);
                draw_style_mini_preview(ui, zero, style, &tokens);
                // Tiny but positive rect must not panic either.
                let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0));
                draw_styled_card_chrome(&painter, tiny, spec, &tokens, false, true);
            }
        });
        out.textures_delta.clear();
    }
}
