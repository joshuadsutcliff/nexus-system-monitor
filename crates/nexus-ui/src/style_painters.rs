//! Pure, zero-unsafe egui painters and motion helpers driven by [`StyleSpec`] and
//! [`ResolvedStyleTokens`].
//!
//! Every motion helper takes `reduced_motion` as a parameter. Nothing here calls the OS.
//! Painters never panic on zero-size, negative-size or non-finite rects: they return early.
#![forbid(unsafe_code)]

use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::style::{
    AmbientChromeAccent, CardChrome, GeometrySpec, MeterVariant, NavIndicatorStyle,
    ResolvedStyleTokens, ShadowTier, StyleSpec, ToolbarChrome, UiStyle,
};
use crate::theme::spacing::TEXT_BODY;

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

    fn vline(&self, x: f32, y: impl Into<egui::Rangef>, stroke: Stroke) {
        self.add(egui::Shape::vline(x, y, stroke));
    }

    fn line_segment(&self, points: [Pos2; 2], stroke: Stroke) {
        self.add(egui::Shape::line_segment(points, stroke));
    }

    fn into_shapes(self) -> Vec<egui::Shape> {
        self.0.into_inner()
    }
}

/// Blends two opaque RGB colours linearly by `t` in `[0, 1]`.
#[inline]
fn mix_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let k = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| -> u8 {
        (f32::from(x) + (f32::from(y) - f32::from(x)) * k)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

/// Paints a top-half Aero specular gloss reflection and crisp inner rim over a horizontal bar.
pub fn draw_gloss_bar_overlay(
    painter: &Painter,
    rect: Rect,
    rounding: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    if !paintable(rect) {
        return;
    }
    let r = cr(rounding.min(rect.height() * 0.5));
    let top_h = (rect.height() * 0.48).max(1.0);
    let top_half = Rect::from_min_size(rect.min, Vec2::new(rect.width(), top_h));
    let top_r = CornerRadius {
        nw: r.nw,
        ne: r.ne,
        sw: 0,
        se: 0,
    };
    let sheen_a = if spec.surface.aero_jewel_sheen {
        0.26
    } else {
        0.34
    };
    painter.rect_filled(top_half, top_r, with_alpha(Color32::WHITE, sheen_a));
    if rect.width() > 6.0 {
        painter.hline(
            (rect.left() + 2.0)..=(rect.right() - 2.0),
            rect.top() + 1.0,
            Stroke::new(1.0, with_alpha(Color32::WHITE, 0.50)),
        );
    }
    let outer_col = if spec.surface.aero_jewel_sheen {
        with_alpha(tokens.chrome_accent, 0.65)
    } else {
        tokens.border
    };
    painter.rect_stroke(rect, r, Stroke::new(1.0, outer_col), StrokeKind::Inside);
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

fn draw_hex_screw(sink: &ShapeSink, center: Pos2, radius: f32, tokens: &ResolvedStyleTokens) {
    let mut pts = Vec::with_capacity(6);
    for i in 0..6 {
        let ang = (i as f32 / 6.0) * std::f32::consts::TAU + std::f32::consts::FRAC_PI_6;
        pts.push(Pos2::new(
            center.x + ang.cos() * radius,
            center.y + ang.sin() * radius,
        ));
    }
    let head = mix_rgb(tokens.border, Color32::WHITE, 0.22);
    let rim = with_alpha(tokens.bevel_dark, 0.85);
    let slot = with_alpha(Color32::BLACK, 0.72);
    sink.add(egui::Shape::convex_polygon(
        pts,
        head,
        Stroke::new(0.8, rim),
    ));
    sink.add(egui::Shape::circle_filled(center, radius * 0.42, slot));
    sink.line_segment(
        [
            Pos2::new(center.x - radius * 0.36, center.y - radius * 0.16),
            Pos2::new(center.x + radius * 0.36, center.y + radius * 0.16),
        ],
        Stroke::new(0.8, with_alpha(tokens.bevel_light, 0.6)),
    );
}

fn draw_brushed_metal_lines(sink: &ShapeSink, rect: Rect, alpha: f32) {
    if !paintable(rect) || alpha <= 0.0 {
        return;
    }
    let step = (rect.height() / 36.0).max(4.0);
    let mut y = rect.top() + 2.0;
    let mut idx = 0u32;
    while y < rect.bottom() - 1.0 {
        let col = if idx.is_multiple_of(2) {
            with_alpha(Color32::WHITE, alpha)
        } else {
            with_alpha(Color32::BLACK, alpha * 1.4)
        };
        sink.hline(rect.x_range(), y, Stroke::new(0.8, col));
        y += step;
        idx += 1;
    }
}

fn draw_calibration_ticks(sink: &ShapeSink, rect: Rect, inset: f32, color: Color32) {
    let left = rect.left() + inset;
    let right = rect.right() - inset;
    if right - left < 36.0 || rect.height() < 36.0 {
        return;
    }
    let count = 8usize;
    let stroke = Stroke::new(1.0, color);
    for i in 0..=count {
        let t = i as f32 / count as f32;
        let x = left + (right - left) * t;
        let len = if i == count / 2 { 4.5 } else { 2.5 };
        sink.vline(x, (rect.top() + 1.0)..=(rect.top() + 1.0 + len), stroke);
        sink.vline(
            x,
            (rect.bottom() - 1.0 - len)..=(rect.bottom() - 1.0),
            stroke,
        );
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

/// 6-vertex chamfered panel polygon cutting top-right and bottom-left corners by `cut`.
pub(crate) fn chamfered_rect_points(rect: Rect, cut: f32) -> Vec<Pos2> {
    let c = cut
        .max(0.0)
        .min(rect.width() * 0.35)
        .min(rect.height() * 0.35);
    vec![
        rect.left_top(),
        Pos2::new(rect.right() - c, rect.top()),
        Pos2::new(rect.right(), rect.top() + c),
        rect.right_bottom(),
        Pos2::new(rect.left() + c, rect.bottom()),
        Pos2::new(rect.left(), rect.bottom() - c),
    ]
}

fn draw_brass_rivet(
    sink: &ShapeSink,
    center: Pos2,
    radius: f32,
    brass: Color32,
    dark: Color32,
    light: Color32,
) {
    sink.add(egui::Shape::circle_filled(center, radius, brass));
    sink.add(egui::Shape::circle_stroke(
        center,
        radius,
        Stroke::new(0.9, with_alpha(dark, 0.85)),
    ));
    let glint = Pos2::new(center.x - radius * 0.28, center.y - radius * 0.28);
    sink.add(egui::Shape::circle_filled(
        glint,
        (radius * 0.32).max(0.6),
        with_alpha(light, 0.65),
    ));
}

fn draw_clockwork_gear_silhouette(
    sink: &ShapeSink,
    center: Pos2,
    outer_r: f32,
    teeth: usize,
    col: Color32,
    hole_fill: Color32,
) {
    let n = teeth.max(6);
    let inner_r = outer_r * 0.78;
    let total = n * 2;
    let mut pts = Vec::with_capacity(total);
    for i in 0..total {
        let ang = (i as f32 / total as f32) * std::f32::consts::TAU;
        let r = if i.is_multiple_of(2) {
            outer_r
        } else {
            inner_r
        };
        pts.push(Pos2::new(
            center.x + ang.cos() * r,
            center.y + ang.sin() * r,
        ));
    }
    sink.add(egui::Shape::closed_line(pts, Stroke::new(1.1, col)));
    sink.add(egui::Shape::circle_stroke(
        center,
        outer_r * 0.56,
        Stroke::new(0.9, col),
    ));
    sink.add(egui::Shape::circle_filled(
        center,
        outer_r * 0.28,
        hole_fill,
    ));
    sink.add(egui::Shape::circle_stroke(
        center,
        outer_r * 0.28,
        Stroke::new(0.9, col),
    ));
}

fn draw_sakura_blossom(
    sink: &ShapeSink,
    center: Pos2,
    petal_r: f32,
    pink: Color32,
    blush: Color32,
    stamen: Color32,
) {
    let offset = petal_r * 1.15;
    for i in 0..5 {
        let ang = -std::f32::consts::FRAC_PI_2 + (i as f32 / 5.0) * std::f32::consts::TAU;
        let p = Pos2::new(center.x + ang.cos() * offset, center.y + ang.sin() * offset);
        sink.add(egui::Shape::circle_filled(p, petal_r, blush));
        sink.add(egui::Shape::circle_stroke(
            p,
            petal_r,
            Stroke::new(0.7, with_alpha(pink, 0.45)),
        ));
    }
    sink.add(egui::Shape::circle_filled(
        center,
        (petal_r * 0.52).max(1.0),
        stamen,
    ));
}

fn draw_sakura_corner_branch(sink: &ShapeSink, rect: Rect, bottom_left: bool, pink: Color32) {
    let twig = Color32::from_rgba_unmultiplied(140, 106, 110, 115);
    let blush = Color32::from_rgba_unmultiplied(246, 183, 198, 128);
    let soft_pink = with_alpha(pink, 0.52);
    let stamen = Color32::from_rgba_unmultiplied(212, 165, 106, 145);
    if bottom_left {
        // Positioned in the empty sidebar band just above the pinned Settings row.
        let base_y = rect.bottom() - 40.0;
        let p0 = Pos2::new(rect.left() + 2.0, base_y);
        let p1 = Pos2::new(rect.left() + 28.0, base_y - 12.0);
        let p2 = Pos2::new(rect.left() + 56.0, base_y - 18.0);
        let p3 = Pos2::new(rect.left() + 82.0, base_y - 26.0);
        let b1 = Pos2::new(rect.left() + 40.0, base_y - 26.0);
        sink.line_segment([p0, p1], Stroke::new(1.5, twig));
        sink.line_segment([p1, p2], Stroke::new(1.2, twig));
        sink.line_segment([p2, p3], Stroke::new(0.9, twig));
        sink.line_segment([p1, b1], Stroke::new(0.9, twig));
        draw_sakura_blossom(sink, b1, 2.8, soft_pink, blush, stamen);
        draw_sakura_blossom(sink, p2, 3.2, soft_pink, blush, stamen);
        draw_sakura_blossom(sink, p3, 2.4, soft_pink, blush, stamen);
        // Two static fallen petals resting near the outer bottom-left corner margin.
        sink.add(egui::Shape::circle_filled(
            Pos2::new(rect.left() + 72.0, base_y - 4.0),
            2.0,
            with_alpha(pink, 0.28),
        ));
        sink.add(egui::Shape::circle_filled(
            Pos2::new(rect.left() + 94.0, base_y - 7.0),
            1.6,
            with_alpha(pink, 0.22),
        ));
    } else {
        let p0 = Pos2::new(rect.right() - 2.0, rect.top() + 3.0);
        let p1 = Pos2::new(rect.right() - 22.0, rect.top() + 12.0);
        let p2 = Pos2::new(rect.right() - 38.0, rect.top() + 19.0);
        sink.line_segment([p0, p1], Stroke::new(1.2, twig));
        sink.line_segment([p1, p2], Stroke::new(0.9, twig));
        draw_sakura_blossom(sink, p1, 2.6, soft_pink, blush, stamen);
        draw_sakura_blossom(sink, p2, 2.1, soft_pink, blush, stamen);
    }
}

fn draw_halftone_corner(sink: &ShapeSink, origin: Pos2, col: Color32) {
    for row in 0..3 {
        for col_idx in 0..(4 - row) {
            let x = origin.x + col_idx as f32 * 7.0;
            let y = origin.y - row as f32 * 7.0;
            let r = (1.9 - row as f32 * 0.35).max(0.9);
            sink.add(egui::Shape::circle_filled(Pos2::new(x, y), r, col));
        }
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
        tokens.chrome_accent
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
        CardChrome::NexusModernSpecular => {
            painter.rect_filled(rect, corner, fill);
            top_edge(radius * 0.6);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
        }
        CardChrome::MacOsOpticalRim => {
            painter.rect_filled(rect, corner, fill);
            top_edge(radius * 0.65);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
            painter.rect_stroke(
                rect.shrink(spec.surface.inner_rim_width.max(0.5)),
                cr(radius - spec.surface.inner_rim_width),
                Stroke::new(1.0, with_alpha(tokens.specular, spec_a * 0.7)),
                StrokeKind::Inside,
            );
        }
        CardChrome::KdeBreezeFrame => {
            // Flat Breeze Union slate pane divided by crisp 1 px structural lines (zero heavy drop shadow).
            // The Plasma highlight rail appears strictly on selected cards and active nav/focused controls.
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(rect, corner, border_stroke, StrokeKind::Inside);
            if selected {
                let rail = Rect::from_min_max(
                    rect.left_top(),
                    Pos2::new((rect.left() + 3.0).min(rect.right()), rect.bottom()),
                );
                painter.rect_filled(rail, cr(radius.min(2.0)), tokens.chrome_accent);
            }
        }
        CardChrome::Windows11Mica => {
            // Soft neutral Fluent elevation shadow underneath raised solid cards.
            if spec.surface.shadow_tier == ShadowTier::SoftNeutral {
                let base = tokens.window_fill;
                let sh_col = Color32::from_rgba_unmultiplied(
                    (f32::from(base.r()) * 0.16).round() as u8,
                    (f32::from(base.g()) * 0.16).round() as u8,
                    (f32::from(base.b()) * 0.16).round() as u8,
                    if hovered { 34 } else { 22 },
                );
                painter.rect_filled(rect.translate(Vec2::new(0.0, 1.5)), corner, sh_col);
            }
            painter.rect_filled(rect, corner, fill);
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(hair, with_alpha(border, 0.90)),
                StrokeKind::Inside,
            );
            top_edge(radius);
        }
        CardChrome::Windows7AeroGloss => {
            // Soft sky-slate elevation shadow beneath crisp daylight Aero cards.
            let sh = with_alpha(mix_rgb(tokens.window_fill, Color32::BLACK, 0.65), 0.14);
            painter.rect_filled(rect.translate(Vec2::new(0.0, 1.5)), corner, sh);
            painter.rect_filled(rect, corner, fill);
            // Pale ice-blue Aero header band wrapping the card title when tall enough.
            if rect.height() >= 90.0 {
                let hdr_h = if rect.height() >= 180.0 { 38.0 } else { 31.0 };
                let hdr = Rect::from_min_size(rect.min, Vec2::new(rect.width(), hdr_h));
                let hdr_r = CornerRadius {
                    nw: corner.nw,
                    ne: corner.ne,
                    sw: 0,
                    se: 0,
                };
                painter.rect_filled(
                    hdr,
                    hdr_r,
                    with_alpha(tokens.classic_header_bg_bottom, 0.92),
                );
                let sheen =
                    Rect::from_min_size(hdr.min, Vec2::new(hdr.width(), hdr.height() * 0.48));
                painter.rect_filled(sheen, hdr_r, with_alpha(Color32::WHITE, 0.45));
                painter.hline(
                    (rect.left() + 1.0)..=(rect.right() - 1.0).max(rect.left() + 1.0),
                    hdr.bottom(),
                    Stroke::new(1.0, with_alpha(tokens.border, 0.55)),
                );
            }
            // Crisp sky-blue outer Aero rim and 1 px white inner bevel.
            let outer_border = if selected {
                tokens.chrome_accent
            } else {
                mix_rgb(
                    tokens.border,
                    tokens.chrome_accent,
                    if hovered { 0.35 } else { 0.08 },
                )
            };
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(1.0, outer_border),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(1.0),
                cr(radius - 1.0),
                Stroke::new(1.0, with_alpha(Color32::WHITE, 0.78)),
                StrokeKind::Inside,
            );
        }
        CardChrome::VistaJewelRim => {
            // Subtle emerald-teal aurora outer halo.
            let glow_a = if hovered || selected { 0.34 } else { 0.16 };
            painter.rect_stroke(
                rect.expand(0.75),
                cr(radius + 0.75),
                Stroke::new(1.5, with_alpha(tokens.chrome_accent, glow_a)),
                StrokeKind::Outside,
            );
            painter.rect_filled(rect, corner, fill);
            // High-gloss dark obsidian header band with top-half specular reflection.
            if rect.height() >= 90.0 {
                let hdr_h = if rect.height() >= 180.0 { 38.0 } else { 31.0 };
                let hdr = Rect::from_min_size(rect.min, Vec2::new(rect.width(), hdr_h));
                let hdr_r = CornerRadius {
                    nw: corner.nw,
                    ne: corner.ne,
                    sw: 0,
                    se: 0,
                };
                painter.rect_filled(
                    hdr,
                    hdr_r,
                    with_alpha(tokens.classic_header_bg_bottom, 0.94),
                );
                let sheen =
                    Rect::from_min_size(hdr.min, Vec2::new(hdr.width(), hdr.height() * 0.5));
                painter.rect_filled(sheen, hdr_r, with_alpha(tokens.classic_header_bg_top, 0.96));
                painter.rect_filled(sheen, hdr_r, with_alpha(Color32::WHITE, 0.08));
                painter.hline(
                    (rect.left() + 1.0)..=(rect.right() - 1.0).max(rect.left() + 1.0),
                    hdr.bottom(),
                    Stroke::new(1.0, with_alpha(tokens.chrome_accent, 0.32)),
                );
            }
            // Crisp dark outer edge + luminous aurora inner bevel.
            let rim = if selected || hovered {
                with_alpha(tokens.chrome_accent, 0.85)
            } else {
                with_alpha(tokens.border, 0.90)
            };
            painter.rect_stroke(rect, corner, Stroke::new(1.0, rim), StrokeKind::Inside);
            painter.rect_stroke(
                rect.shrink(1.0),
                cr(radius - 1.0),
                Stroke::new(
                    1.0,
                    with_alpha(Color32::WHITE, if hovered { 0.28 } else { 0.20 }),
                ),
                StrokeKind::Inside,
            );
            top_edge(radius);
        }
        CardChrome::RetroCrtBezel => {
            // Outer machined gunmetal anodized aluminum chassis bezel.
            let chassis = mix_rgb(tokens.window_fill, tokens.border, 0.25);
            painter.rect_filled(rect, cr(radius.min(2.0)), chassis);
            // Machined outer bevel highlight (top/left) and deep shadow (bottom/right).
            painter.hline(
                rect.x_range(),
                rect.top() + 0.5,
                Stroke::new(1.0, tokens.bevel_light),
            );
            painter.vline(
                rect.left() + 0.5,
                rect.y_range(),
                Stroke::new(1.0, tokens.bevel_light),
            );
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(1.2, tokens.bevel_dark),
            );
            painter.vline(
                rect.right() - 0.5,
                rect.y_range(),
                Stroke::new(1.2, tokens.bevel_dark),
            );
            painter.rect_stroke(
                rect,
                cr(radius.min(2.0)),
                Stroke::new(1.0, tokens.border),
                StrokeKind::Inside,
            );
            // Recessed jet-black glass VFD display well inside the machined frame.
            let well = if rect.width() >= 48.0 && rect.height() >= 36.0 {
                rect.shrink(3.5)
            } else {
                rect.shrink(1.5)
            };
            painter.rect_filled(well, CornerRadius::ZERO, fill);
            painter.rect_stroke(
                well,
                CornerRadius::ZERO,
                Stroke::new(1.5, with_alpha(tokens.bevel_dark, 0.92)),
                StrokeKind::Inside,
            );
            if well.height() >= 18.0 && tokens.scanline_alpha > 0.0 {
                draw_scanlines(
                    painter,
                    well.shrink(1.0),
                    tokens.scanline_alpha.min(0.055),
                    tokens.text_accent,
                );
            }
            // Subtle static corner hex screws on chassis bays.
            if rect.width() >= 110.0 && rect.height() >= 68.0 {
                let inset = 6.5;
                for pos in [
                    Pos2::new(rect.left() + inset, rect.top() + inset),
                    Pos2::new(rect.right() - inset, rect.top() + inset),
                    Pos2::new(rect.left() + inset, rect.bottom() - inset),
                    Pos2::new(rect.right() - inset, rect.bottom() - inset),
                ] {
                    draw_hex_screw(painter, pos, 2.7, tokens);
                }
            }
        }
        CardChrome::SteamOsConsoleTile => {
            // Soft surface-depth lift under the rounded navy-slate tile.
            let drop_col = with_alpha(
                Color32::BLACK,
                if hovered || selected { 0.34 } else { 0.22 },
            );
            painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)), corner, drop_col);
            painter.rect_filled(rect, corner, fill);
            if rect.width() > radius * 2.0 {
                let inset = radius.min(rect.width() * 0.25);
                painter.hline(
                    (rect.left() + inset)..=(rect.right() - inset),
                    rect.top() + 0.5,
                    Stroke::new(1.0, with_alpha(Color32::WHITE, 0.06)),
                );
            }
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(hair, with_alpha(tokens.border, 0.65)),
                StrokeKind::Inside,
            );
            if hovered || selected {
                // Crisp 2.0 px outer white focus halo paired with console tile depth.
                painter.rect_stroke(
                    rect.expand(FOCUS_RING_WIDTH),
                    cr(radius + FOCUS_RING_WIDTH),
                    Stroke::new(
                        FOCUS_RING_WIDTH,
                        if selected {
                            tokens.focus_ring
                        } else {
                            with_alpha(tokens.focus_ring, 0.78)
                        },
                    ),
                    StrokeKind::Outside,
                );
            }
        }
        CardChrome::AnimeInkFrame => {
            let min_dim = rect.width().min(rect.height());
            let cut = if min_dim >= 32.0 {
                8.0_f32.min(min_dim * 0.22)
            } else {
                0.0
            };
            let pts = chamfered_rect_points(rect, cut);
            // Offset solid graphic drop-block for cel-shaded ink impact.
            let drop_pts = chamfered_rect_points(rect.translate(Vec2::new(3.0, 3.0)), cut);
            painter.add(egui::Shape::convex_polygon(
                drop_pts,
                Color32::from_rgb(6, 7, 12),
                Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
            if rect.height() >= 64.0 && rect.width() >= 96.0 {
                // Crisp angled top graphic accent bar terminating before the top-right chamfer.
                let bar_right = (rect.right() - cut - 4.0).max(rect.left() + 12.0);
                let accent_w = ((bar_right - rect.left()) * 0.42).clamp(24.0, 110.0);
                let bar_col = if selected {
                    tokens.signal_accent
                } else {
                    tokens.accent
                };
                let bar_pts = vec![
                    Pos2::new(rect.left() + 1.0, rect.top() + 1.0),
                    Pos2::new(rect.left() + accent_w, rect.top() + 1.0),
                    Pos2::new(rect.left() + accent_w - 6.0, rect.top() + 4.0),
                    Pos2::new(rect.left() + 1.0, rect.top() + 4.0),
                ];
                painter.add(egui::Shape::convex_polygon(bar_pts, bar_col, Stroke::NONE));
            }
            // Sharp 2.0 px dark ink border around the chamfered silhouette.
            let ink_col = if selected {
                tokens.accent
            } else {
                tokens.border
            };
            painter.add(egui::Shape::closed_line(pts, Stroke::new(2.0, ink_col)));
            draw_brackets(
                painter,
                rect,
                spec.geometry.corner_bracket_len,
                Stroke::new(1.5, tokens.accent),
            );
            if rect.width() >= 140.0 && rect.height() >= 70.0 {
                // Hot coral-magenta diagonal slash wedge tucked in bottom-right corner.
                let br = rect.right_bottom();
                painter.line_segment(
                    [
                        Pos2::new(br.x - 14.0, br.y - 2.0),
                        Pos2::new(br.x - 4.0, br.y - 12.0),
                    ],
                    Stroke::new(2.0, with_alpha(tokens.signal_accent, 0.85)),
                );
            }
        }
        CardChrome::JarvisHudBrackets => {
            painter.rect_filled(rect, corner, fill);
            // Outer razor-sharp ice-cyan tactical hairline outline.
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(hair, with_alpha(tokens.accent, 0.44 + 0.26 * hover_boost)),
                StrokeKind::Inside,
            );
            if rect.width() >= 120.0 && rect.height() >= 70.0 {
                painter.rect_stroke(
                    rect.shrink(3.0),
                    cr((radius - 1.0).max(0.0)),
                    Stroke::new(0.75, with_alpha(tokens.accent, 0.14)),
                    StrokeKind::Inside,
                );
            }
            // Precision corner L-brackets.
            draw_brackets(
                painter,
                rect,
                spec.geometry.corner_bracket_len.max(10.0),
                Stroke::new(1.75, tokens.accent),
            );
            // Fine static calibration tick marks along horizontal frame edges.
            if rect.width() >= 160.0 {
                draw_calibration_ticks(
                    painter,
                    rect,
                    (spec.geometry.corner_bracket_len + 14.0).min(rect.width() * 0.25),
                    with_alpha(tokens.accent, 0.36),
                );
            }
        }
        CardChrome::MinimalistRule => {
            // Swiss archival paper cell: zero shadows, zero gradients, zero radius, 1 px hairline rules.
            painter.rect_filled(rect, CornerRadius::ZERO, fill);
            painter.rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(hair, border),
                StrokeKind::Inside,
            );
        }
        CardChrome::SakuraWashiCard => {
            // Soft warm rose-plum drop shadow tinted gently from the washi base.
            let sh_col = Color32::from_rgba_unmultiplied(
                122,
                84,
                98,
                if hovered || selected { 26 } else { 15 },
            );
            painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)), corner, sh_col);
            painter.rect_filled(rect, corner, fill);
            top_edge(radius * 0.7);
            let rim_col = if selected {
                tokens.chrome_accent
            } else if hovered {
                mix_rgb(tokens.border, tokens.chrome_accent, 0.42)
            } else {
                with_alpha(tokens.border, 0.95)
            };
            painter.rect_stroke(rect, corner, Stroke::new(hair, rim_col), StrokeKind::Inside);
        }
        CardChrome::SteamPunkBrassBezel => {
            // Heavy dark wrought-iron elevation shadow.
            painter.rect_filled(
                rect.translate(Vec2::new(0.0, 2.0)),
                corner,
                with_alpha(Color32::BLACK, 0.38),
            );
            painter.rect_filled(rect, corner, fill);
            // Subtle static exposed corner clockwork gear tucked strictly inside the bezel edge.
            if rect.width() >= 180.0 && rect.height() >= 96.0 {
                let g_center = Pos2::new(rect.right() - 16.0, rect.top() + 16.0);
                draw_clockwork_gear_silhouette(
                    painter,
                    g_center,
                    11.5,
                    8,
                    with_alpha(tokens.accent, 0.24),
                    tokens.card_fill,
                );
            }
            // Recessed inner shadow groove + brushed antique brass rim + outer dark iron frame.
            painter.rect_stroke(
                rect,
                corner,
                Stroke::new(2.0, with_alpha(tokens.bevel_dark, 0.92)),
                StrokeKind::Inside,
            );
            let brass_col = if selected {
                tokens.signal_accent
            } else {
                tokens.accent
            };
            painter.rect_stroke(
                rect.shrink(1.5),
                cr((radius - 1.5).max(0.0)),
                Stroke::new(
                    1.5,
                    with_alpha(brass_col, if hovered { 0.95 } else { 0.80 }),
                ),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(3.0),
                cr((radius - 3.0).max(0.0)),
                Stroke::new(1.0, with_alpha(tokens.bevel_dark, 0.72)),
                StrokeKind::Inside,
            );
            // Highlight sheen along top brass lip.
            if rect.width() > 16.0 {
                painter.hline(
                    (rect.left() + 6.0)..=(rect.right() - 6.0),
                    rect.top() + 1.5,
                    Stroke::new(1.0, with_alpha(Color32::from_rgb(245, 224, 178), 0.34)),
                );
            }
            // Static antique brass corner rivets on instrument bays.
            if rect.width() >= 96.0 && rect.height() >= 56.0 {
                let inset = 7.0;
                for pos in [
                    Pos2::new(rect.left() + inset, rect.top() + inset),
                    Pos2::new(rect.right() - inset, rect.top() + inset),
                    Pos2::new(rect.left() + inset, rect.bottom() - inset),
                    Pos2::new(rect.right() - inset, rect.bottom() - inset),
                ] {
                    draw_brass_rivet(
                        painter,
                        pos,
                        2.6,
                        tokens.accent,
                        tokens.bevel_dark,
                        Color32::from_rgb(255, 238, 198),
                    );
                }
            }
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
        UiStyle::Jarvis | UiStyle::Anime => {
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
        UiStyle::Sakura => {
            draw_sakura_blossom(
                &sink,
                Pos2::new(card.right() - 8.0, card.top() + 8.0),
                2.0,
                with_alpha(tokens.accent, 0.65),
                Color32::from_rgba_unmultiplied(246, 183, 198, 140),
                Color32::from_rgb(212, 165, 106),
            );
        }
        UiStyle::SteamPunk => {
            sink.rect_stroke(
                card.shrink(1.5),
                radius,
                Stroke::new(1.5, tokens.accent),
                StrokeKind::Inside,
            );
            let inset = 4.5_f32.min(card.width().min(card.height()) * 0.25);
            for pos in [
                Pos2::new(card.left() + inset, card.top() + inset),
                Pos2::new(card.right() - inset, card.top() + inset),
                Pos2::new(card.left() + inset, card.bottom() - inset),
                Pos2::new(card.right() - inset, card.bottom() - inset),
            ] {
                draw_brass_rivet(
                    &sink,
                    pos,
                    1.6,
                    tokens.accent,
                    tokens.bevel_dark,
                    Color32::from_rgb(255, 238, 198),
                );
            }
        }
        _ => {}
    }
    painter.extend(sink.into_shapes());
}

/// Single-pass frame painter driven purely by [`StyleSpec`] and [`ResolvedStyleTokens`].
///
/// Consolidates outer card chrome, nested inner tiles (`R_inner = max(0, R_outer - pad)`),
/// header bands, structural dividers, popover frames, focus rings (`>= 3.0:1`), active pill
/// bleed, and static-by-default ambient chrome accents into `egui::Shape` lists filled into
/// reserved `Shape::Noop` slots. Never requests repaints.
pub struct SurfacePainter<'a> {
    pub spec: &'a StyleSpec,
    pub tokens: &'a ResolvedStyleTokens,
}

impl<'a> SurfacePainter<'a> {
    #[inline]
    pub const fn new(spec: &'a StyleSpec, tokens: &'a ResolvedStyleTokens) -> Self {
        Self { spec, tokens }
    }

    /// Surface-tinted drop shadow derived from the underlying window fill rather than muddy black.
    /// Returns [`egui::Shadow::NONE`] when `spec.surface.shadow_tier == ShadowTier::None`.
    pub fn surface_tinted_shadow(&self, offset: [i8; 2], blur: u8, alpha: f32) -> egui::Shadow {
        if self.spec.surface.shadow_tier == ShadowTier::None {
            return egui::Shadow::NONE;
        }
        let base = self.tokens.window_fill;
        let mix = |c: u8| -> u8 { (f32::from(c) * 0.22).round().clamp(0.0, 255.0) as u8 };
        let tint = Color32::from_rgba_unmultiplied(
            mix(base.r()),
            mix(base.g()),
            mix(base.b()),
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        );
        egui::Shadow {
            offset,
            blur,
            spread: 0,
            color: tint,
        }
    }

    /// Outer card chrome shapes for a single `Shape::Noop` slot.
    pub fn card_shapes(&self, rect: Rect, hovered: bool, selected: bool) -> Vec<egui::Shape> {
        styled_card_chrome_shapes(rect, self.spec, self.tokens, hovered, selected)
    }

    /// Nested inner tile shapes using `R_inner = max(0, R_outer - outer_pad)`.
    /// Returns an empty vector when `spec.surface.flat_nested_cards` is true.
    pub fn inner_tile_shapes(&self, rect: Rect, outer_pad: f32) -> Vec<egui::Shape> {
        if !paintable(rect) || self.spec.surface.flat_nested_cards {
            return Vec::new();
        }
        let mut inner = *self.spec;
        inner.geometry.card_radius =
            GeometrySpec::inner_radius(self.spec.geometry.card_radius, outer_pad.max(0.0));
        styled_card_chrome_shapes(rect, &inner, self.tokens, false, false)
    }

    /// Reserves a `Shape::Noop` slot before laying out `add_contents`, then fills it in one pass.
    pub fn reserve_and_fill<R>(
        &self,
        ui: &mut egui::Ui,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
        build_shapes: impl FnOnce(Rect) -> Vec<egui::Shape>,
    ) -> (egui::Response, R) {
        let slot = ui.painter().add(egui::Shape::Noop);
        let resp = ui.scope(add_contents);
        let shapes = build_shapes(resp.response.rect);
        if !shapes.is_empty() {
            ui.painter().set(slot, egui::Shape::Vec(shapes));
        }
        (resp.response, resp.inner)
    }

    /// Renders a padded outer card container in a single pass using a reserved `Shape::Noop` slot.
    pub fn with_card_frame<R>(
        &self,
        ui: &mut egui::Ui,
        margin: egui::Margin,
        hovered: bool,
        selected: bool,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let slot = ui.painter().add(egui::Shape::Noop);
        let resp = egui::Frame::new()
            .inner_margin(margin)
            .show(ui, add_contents);
        let shapes = self.card_shapes(resp.response.rect, hovered, selected);
        if !shapes.is_empty() {
            ui.painter().set(slot, egui::Shape::Vec(shapes));
        }
        resp
    }

    /// Renders a nested inner tile container in a single pass using `R_inner`.
    pub fn with_inner_tile<R>(
        &self,
        ui: &mut egui::Ui,
        pad: f32,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let margin = egui::Margin::same(pad.round().clamp(0.0, 127.0) as i8);
        let slot = ui.painter().add(egui::Shape::Noop);
        let resp = egui::Frame::new()
            .inner_margin(margin)
            .show(ui, add_contents);
        let shapes = self.inner_tile_shapes(resp.response.rect, pad);
        if !shapes.is_empty() {
            ui.painter().set(slot, egui::Shape::Vec(shapes));
        }
        resp
    }

    /// Header band shapes (top-to-bottom fill plus declarative toolbar chrome overlay).
    pub fn header_band_shapes(&self, rect: Rect) -> Vec<egui::Shape> {
        if !paintable(rect) {
            return Vec::new();
        }
        let sink = ShapeSink::new();
        let top = self.tokens.classic_header_bg_top;
        let bottom = self.tokens.classic_header_bg_bottom;
        if top == bottom {
            sink.rect_filled(rect, CornerRadius::ZERO, top);
        } else {
            let mid = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.center().y));
            let lower = Rect::from_min_max(Pos2::new(rect.left(), rect.center().y), rect.max);
            sink.rect_filled(mid, CornerRadius::ZERO, top);
            sink.rect_filled(lower, CornerRadius::ZERO, bottom);
        }
        toolbar_chrome_into(&sink, rect, self.spec, self.tokens);
        sink.into_shapes()
    }

    /// Structural 1 px divider shapes (horizontal or vertical).
    pub fn divider_shapes(&self, rect: Rect, vertical: bool) -> Vec<egui::Shape> {
        if !paintable(rect) {
            return Vec::new();
        }
        let w = self.spec.geometry.hairline_width.max(0.5);
        let stroke = Stroke::new(w, with_alpha(self.tokens.border, 0.85));
        if vertical {
            vec![egui::Shape::vline(rect.center().x, rect.y_range(), stroke)]
        } else {
            vec![egui::Shape::hline(rect.x_range(), rect.center().y, stroke)]
        }
    }

    /// Popover/slideover frame shapes with elevated fill, border, and specular top edge.
    pub fn popover_frame_shapes(&self, rect: Rect) -> Vec<egui::Shape> {
        if !paintable(rect) {
            return Vec::new();
        }
        let sink = ShapeSink::new();
        let radius = self.spec.geometry.panel_radius;
        let corner = cr(radius);
        let hair = self.spec.geometry.hairline_width.max(0.5);
        if self.spec.surface.shadow_tier != ShadowTier::None {
            let shadow_rect = rect.translate(Vec2::new(0.0, 2.0)).expand(2.0);
            let shadow_base = self.tokens.window_fill;
            let shadow_col = Color32::from_rgba_unmultiplied(
                (f32::from(shadow_base.r()) * 0.18).round() as u8,
                (f32::from(shadow_base.g()) * 0.18).round() as u8,
                (f32::from(shadow_base.b()) * 0.18).round() as u8,
                if self.tokens.glass_enabled { 72 } else { 52 },
            );
            sink.rect_filled(shadow_rect, cr(radius + 2.0), shadow_col);
        }
        sink.rect_filled(
            rect,
            corner,
            with_alpha(self.tokens.elevated_fill, self.tokens.elevated_alpha),
        );
        let inset = radius.min(rect.width() * 0.25);
        if self.spec.surface.top_specular_alpha > 0.0 {
            sink.hline(
                (rect.left() + inset)..=(rect.right() - inset).max(rect.left() + inset),
                rect.top() + 0.5,
                Stroke::new(
                    1.0,
                    with_alpha(self.tokens.specular, self.spec.surface.top_specular_alpha),
                ),
            );
        }
        sink.rect_stroke(
            rect,
            corner,
            Stroke::new(hair, self.tokens.border),
            StrokeKind::Inside,
        );
        sink.into_shapes()
    }

    /// Keyboard focus ring shapes (`>= 3.0:1`, 2.0 px outside stroke).
    pub fn focus_ring_shapes(&self, rect: Rect, rounding: f32) -> Vec<egui::Shape> {
        if !paintable(rect) {
            return Vec::new();
        }
        vec![egui::Shape::rect_stroke(
            rect.expand(FOCUS_RING_WIDTH),
            cr(rounding + FOCUS_RING_WIDTH),
            Stroke::new(FOCUS_RING_WIDTH, self.tokens.focus_ring),
            StrokeKind::Outside,
        )]
    }

    /// Outward-bleeding active pill shapes so label text stays optically aligned with neighbors.
    pub fn active_pill_bleed_shapes(&self, rect: Rect, bleed: f32) -> Vec<egui::Shape> {
        nav_indicator_shapes(rect, self.spec, self.tokens, bleed)
    }

    /// Subtle specular top edge and inner rim highlight for floating glass sidebars (`MacOs27`, `NexusModern`).
    pub fn floating_sidebar_rim_shapes(&self, rect: Rect) -> Vec<egui::Shape> {
        if !paintable(rect) || self.spec.surface.top_specular_alpha <= 0.0 {
            return Vec::new();
        }
        let radius = self.spec.geometry.panel_radius;
        let dim_mult = if self.tokens.chrome_muted { 0.45 } else { 1.0 };
        let top_a = (self.spec.surface.top_specular_alpha * 1.45 * dim_mult).clamp(0.0, 0.55);
        let rim_a = (self.spec.surface.bevel_light_alpha * 1.25 * dim_mult).clamp(0.0, 0.35);
        let inset = radius.min(rect.width() * 0.25);
        vec![
            egui::Shape::hline(
                (rect.left() + inset)..=(rect.right() - inset).max(rect.left() + inset),
                rect.top() + 0.5,
                Stroke::new(1.0, with_alpha(self.tokens.specular, top_a)),
            ),
            egui::Shape::rect_stroke(
                rect.shrink(self.spec.surface.inner_rim_width.max(0.5)),
                cr(radius - self.spec.surface.inner_rim_width),
                Stroke::new(1.0, with_alpha(self.tokens.specular, rim_a)),
                StrokeKind::Inside,
            ),
        ]
    }

    /// Static-by-default ambient chrome accent shapes (never triggers continuous repaints).
    pub fn ambient_accent_shapes(&self, rect: Rect) -> Vec<egui::Shape> {
        if !paintable(rect) {
            return Vec::new();
        }
        let sink = ShapeSink::new();
        match self.spec.manifest.ambient_accent {
            AmbientChromeAccent::None => {}
            AmbientChromeAccent::SpecularTopSheen => {
                let inset = self.spec.geometry.panel_radius.min(rect.width() * 0.25);
                sink.hline(
                    (rect.left() + inset)..=(rect.right() - inset).max(rect.left() + inset),
                    rect.top() + 0.5,
                    Stroke::new(
                        1.0,
                        with_alpha(self.tokens.specular, self.spec.surface.top_specular_alpha),
                    ),
                );
            }
            AmbientChromeAccent::AeroDiagonalSheen => {
                // Static Aero diagonal glass sheen streaks (zero animation, 0 Hz idle).
                let sheen_h = (rect.height() * 0.28).min(42.0);
                let band = Rect::from_min_size(rect.min, Vec2::new(rect.width(), sheen_h));
                let is_vista = self.spec.surface.aero_jewel_sheen;
                sink.rect_filled(
                    band,
                    CornerRadius::ZERO,
                    with_alpha(Color32::WHITE, if is_vista { 0.06 } else { 0.22 }),
                );
                let streak_w = rect.width().min(140.0);
                let streak_a = if is_vista { 0.12 } else { 0.28 };
                sink.line_segment(
                    [
                        Pos2::new(rect.left() + 6.0, rect.top() + sheen_h + 12.0),
                        Pos2::new(rect.left() + 6.0 + streak_w * 0.55, rect.top() + 1.0),
                    ],
                    Stroke::new(3.0, with_alpha(Color32::WHITE, streak_a)),
                );
                if rect.width() > 96.0 {
                    sink.line_segment(
                        [
                            Pos2::new(rect.left() + 34.0, rect.top() + sheen_h + 16.0),
                            Pos2::new(rect.left() + 34.0 + streak_w * 0.65, rect.top() + 1.0),
                        ],
                        Stroke::new(1.5, with_alpha(Color32::WHITE, streak_a * 0.7)),
                    );
                }
                if is_vista {
                    // Subtle aurora emerald-teal inner bevel along the chrome edge.
                    sink.hline(
                        rect.x_range(),
                        rect.top() + 0.5,
                        Stroke::new(1.0, with_alpha(self.tokens.chrome_accent, 0.55)),
                    );
                } else {
                    sink.hline(
                        rect.x_range(),
                        rect.top() + 0.5,
                        Stroke::new(1.0, with_alpha(Color32::WHITE, 0.75)),
                    );
                }
            }
            AmbientChromeAccent::VfdScanlineRule => {
                // Static brushed anodized gunmetal hairlines + subtle rack corner hex screws.
                draw_brushed_metal_lines(&sink, rect, 0.032);
                sink.hline(
                    rect.x_range(),
                    rect.top() + 0.5,
                    Stroke::new(1.0, self.tokens.bevel_light),
                );
                sink.hline(
                    rect.x_range(),
                    rect.bottom() - 1.0,
                    Stroke::new(1.0, with_alpha(self.tokens.border, 0.9)),
                );
                if rect.width() >= 90.0 && rect.height() >= 80.0 {
                    let inset = 7.0;
                    for pos in [
                        Pos2::new(rect.left() + inset, rect.top() + inset),
                        Pos2::new(rect.right() - inset, rect.top() + inset),
                        Pos2::new(rect.left() + inset, rect.bottom() - inset),
                        Pos2::new(rect.right() - inset, rect.bottom() - inset),
                    ] {
                        draw_hex_screw(&sink, pos, 2.8, self.tokens);
                    }
                }
            }
            AmbientChromeAccent::ConsoleFocusFrame => {
                sink.hline(
                    rect.x_range(),
                    rect.top() + 0.5,
                    Stroke::new(1.0, with_alpha(Color32::WHITE, 0.06)),
                );
                sink.rect_stroke(
                    rect,
                    cr(self.spec.geometry.panel_radius),
                    Stroke::new(1.0, with_alpha(self.tokens.border, 0.55)),
                    StrokeKind::Inside,
                );
            }
            AmbientChromeAccent::CyberChamferStrip => {
                // Keep the chamfered cyan strip tucked strictly along the left edge so Overview stays crisp.
                let strip_w = 4.0_f32.min(rect.width());
                let strip_h = 30.0_f32.min(rect.height());
                let wedge = vec![
                    rect.left_top(),
                    Pos2::new(rect.left() + strip_w, rect.top()),
                    Pos2::new(rect.left() + strip_w, rect.top() + strip_h - 6.0),
                    Pos2::new(rect.left(), rect.top() + strip_h),
                ];
                sink.add(egui::Shape::convex_polygon(
                    wedge,
                    self.tokens.accent,
                    Stroke::NONE,
                ));
                if rect.height() >= 200.0 && rect.width() >= 48.0 {
                    // Static coral diagonal slash accent + ink halftone corner dots at rail footer.
                    let y0 = rect.bottom() - 36.0;
                    sink.line_segment(
                        [
                            Pos2::new(rect.right() - 18.0, y0),
                            Pos2::new(rect.right() - 4.0, y0 - 14.0),
                        ],
                        Stroke::new(2.2, with_alpha(self.tokens.signal_accent, 0.75)),
                    );
                    sink.line_segment(
                        [
                            Pos2::new(rect.right() - 12.0, y0 + 2.0),
                            Pos2::new(rect.right() - 2.0, y0 - 8.0),
                        ],
                        Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 214, 0, 175)),
                    );
                    draw_halftone_corner(
                        &sink,
                        Pos2::new(rect.left() + 8.0, rect.bottom() - 6.0),
                        with_alpha(self.tokens.accent, 0.16),
                    );
                }
            }
            AmbientChromeAccent::HudCornerBrackets => {
                let len = self.spec.geometry.corner_bracket_len.max(8.0);
                draw_brackets(&sink, rect, len, Stroke::new(1.5, self.tokens.accent));
            }
            AmbientChromeAccent::SwissBottomRule => {
                sink.hline(
                    rect.x_range(),
                    rect.bottom() - 0.5,
                    Stroke::new(1.0, self.tokens.border),
                );
            }
            AmbientChromeAccent::SakuraBlossomCorner => {
                // Static vector cherry blossom branch tucked strictly into outer chrome corners.
                if rect.height() >= 200.0 && rect.width() >= 110.0 {
                    draw_sakura_corner_branch(&sink, rect, true, self.tokens.accent);
                } else if rect.width() >= 44.0 && rect.height() >= 22.0 {
                    draw_sakura_corner_branch(&sink, rect, false, self.tokens.accent);
                }
            }
            AmbientChromeAccent::BrassRivets => {
                let copper = Color32::from_rgb(168, 100, 60);
                let copper_hi = Color32::from_rgb(214, 146, 98);
                let light = Color32::from_rgb(255, 238, 198);
                // Subtle aged copper outer pipe rails along vertical chrome edges.
                if rect.height() >= 120.0 {
                    sink.vline(rect.left() + 2.5, rect.y_range(), Stroke::new(2.5, copper));
                    sink.vline(
                        rect.left() + 1.8,
                        rect.y_range(),
                        Stroke::new(0.8, with_alpha(copper_hi, 0.65)),
                    );
                    if rect.width() >= 120.0 {
                        draw_clockwork_gear_silhouette(
                            &sink,
                            Pos2::new(rect.right() - 18.0, rect.bottom() - 18.0),
                            13.0,
                            10,
                            with_alpha(self.tokens.accent, 0.25),
                            self.tokens.sidebar_fill,
                        );
                    }
                }
                let inset = 6.0_f32.min(rect.width().min(rect.height()) * 0.25);
                for pos in [
                    Pos2::new(rect.left() + inset, rect.top() + inset),
                    Pos2::new(rect.right() - inset, rect.top() + inset),
                    Pos2::new(rect.left() + inset, rect.bottom() - inset),
                    Pos2::new(rect.right() - inset, rect.bottom() - inset),
                ] {
                    draw_brass_rivet(
                        &sink,
                        pos,
                        2.5,
                        self.tokens.accent,
                        self.tokens.bevel_dark,
                        light,
                    );
                }
            }
        }
        sink.into_shapes()
    }

    /// Static outer-chrome header accent shapes painted strictly for Batch C styles
    /// (`Anime`, `Sakura`, `SteamPunk`), leaving Tier-1 and Batch A/B toolbars unchanged.
    pub fn header_accent_shapes(&self, rect: Rect) -> Vec<egui::Shape> {
        if !paintable(rect) {
            return Vec::new();
        }
        let sink = ShapeSink::new();
        match self.spec.manifest.ambient_accent {
            AmbientChromeAccent::CyberChamferStrip => {
                // Sharp 2 px dark ink bottom rule + cyan/coral/gold diagonal hazard slashes.
                sink.hline(
                    rect.x_range(),
                    rect.bottom() - 1.0,
                    Stroke::new(2.0, self.tokens.border),
                );
                let left_bar = (rect.width() * 0.16).clamp(24.0, 140.0);
                let strip_pts = vec![
                    Pos2::new(rect.left(), rect.bottom() - 3.0),
                    Pos2::new(rect.left() + left_bar, rect.bottom() - 3.0),
                    Pos2::new(rect.left() + left_bar - 6.0, rect.bottom()),
                    Pos2::new(rect.left(), rect.bottom()),
                ];
                sink.add(egui::Shape::convex_polygon(
                    strip_pts,
                    self.tokens.accent,
                    Stroke::NONE,
                ));
                if rect.width() >= 320.0 {
                    let bx = rect.left() + left_bar + 6.0;
                    for (idx, col) in [
                        self.tokens.signal_accent,
                        Color32::from_rgb(255, 214, 0),
                        self.tokens.accent,
                    ]
                    .iter()
                    .enumerate()
                    {
                        let x = bx + idx as f32 * 9.0;
                        sink.line_segment(
                            [
                                Pos2::new(x, rect.bottom() - 1.0),
                                Pos2::new(x + 7.0, rect.bottom() - 9.0),
                            ],
                            Stroke::new(2.5, *col),
                        );
                    }
                }
            }
            AmbientChromeAccent::SakuraBlossomCorner => {
                sink.hline(
                    rect.x_range(),
                    rect.bottom() - 0.5,
                    Stroke::new(1.0, with_alpha(self.tokens.border, 0.9)),
                );
                if rect.width() >= 180.0 {
                    draw_sakura_corner_branch(&sink, rect, false, self.tokens.accent);
                }
            }
            AmbientChromeAccent::BrassRivets => {
                // Antique brass nameplate border & corner rivets on top toolbar.
                let copper = Color32::from_rgb(168, 100, 60);
                sink.hline(
                    rect.x_range(),
                    rect.top() + 1.0,
                    Stroke::new(1.5, with_alpha(self.tokens.accent, 0.72)),
                );
                sink.hline(
                    rect.x_range(),
                    rect.bottom() - 1.0,
                    Stroke::new(2.0, copper),
                );
                let inset = 6.0_f32.min(rect.height() * 0.25);
                let light = Color32::from_rgb(255, 238, 198);
                for pos in [
                    Pos2::new(rect.left() + inset, rect.center().y),
                    Pos2::new(rect.right() - inset, rect.center().y),
                ] {
                    draw_brass_rivet(
                        &sink,
                        pos,
                        2.5,
                        self.tokens.accent,
                        self.tokens.bevel_dark,
                        light,
                    );
                }
            }
            _ => {}
        }
        sink.into_shapes()
    }
}

/// Declarative top-toolbar chrome overlay painted over the luminance-floored toolbar fill.
pub fn paint_toolbar_chrome(
    painter: &Painter,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    if !paintable(rect) {
        return;
    }
    let sink = ShapeSink::new();
    toolbar_chrome_into(&sink, rect, spec, tokens);
    painter.extend(sink.into_shapes());
}

fn toolbar_chrome_into(
    painter: &ShapeSink,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    match spec.surface.toolbar_chrome {
        ToolbarChrome::Plain => {}
        ToolbarChrome::AeroTopSheen => {
            let is_vista = spec.surface.aero_jewel_sheen;
            let sheen = Rect::from_min_max(
                rect.min,
                Pos2::new(rect.right(), rect.top() + rect.height() * 0.48),
            );
            painter.rect_filled(
                sheen,
                CornerRadius::ZERO,
                with_alpha(Color32::WHITE, if is_vista { 0.11 } else { 0.38 }),
            );
            // Subtle static diagonal Aero glass streaks across the command bar.
            let h = rect.height();
            let x0 = rect.left() + (rect.width() * 0.18).min(200.0);
            painter.line_segment(
                [
                    Pos2::new(x0, rect.bottom()),
                    Pos2::new(x0 + h * 1.1, rect.top()),
                ],
                Stroke::new(
                    6.0,
                    with_alpha(Color32::WHITE, if is_vista { 0.07 } else { 0.24 }),
                ),
            );
            painter.line_segment(
                [
                    Pos2::new(x0 + 22.0, rect.bottom()),
                    Pos2::new(x0 + 22.0 + h * 1.1, rect.top()),
                ],
                Stroke::new(
                    2.0,
                    with_alpha(Color32::WHITE, if is_vista { 0.09 } else { 0.28 }),
                ),
            );
            let bottom_col = if is_vista {
                with_alpha(tokens.chrome_accent, 0.65)
            } else {
                tokens.border
            };
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(1.0, bottom_col),
            );
            painter.hline(
                rect.x_range(),
                rect.top() + 0.5,
                Stroke::new(
                    1.0,
                    with_alpha(Color32::WHITE, if is_vista { 0.28 } else { 0.78 }),
                ),
            );
        }
        ToolbarChrome::MinimalistRule => {
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(spec.geometry.hairline_width.max(0.5), tokens.border),
            );
        }
        ToolbarChrome::RetroAccentRule => {
            draw_brushed_metal_lines(painter, rect, 0.036);
            painter.hline(
                rect.x_range(),
                rect.top() + 0.5,
                Stroke::new(1.0, tokens.bevel_light),
            );
            painter.hline(
                rect.x_range(),
                rect.bottom() - 1.0,
                Stroke::new(1.5, tokens.border),
            );
            let led_strip = Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 2.0),
                Vec2::new((rect.width() * 0.14).clamp(16.0, 96.0), 2.0),
            );
            painter.rect_filled(led_strip, CornerRadius::ZERO, tokens.signal_accent);
        }
        ToolbarChrome::JarvisHudRail => {
            let a = tokens.accent;
            painter.hline(
                rect.x_range(),
                rect.bottom() - 1.0,
                Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 150),
                ),
            );
            let flank = (rect.width() * 0.12).clamp(12.0, 88.0);
            let left_tick = Rect::from_min_size(
                Pos2::new(rect.left(), rect.bottom() - 2.5),
                Vec2::new(flank, 2.5),
            );
            let right_tick = Rect::from_min_size(
                Pos2::new(rect.right() - flank, rect.bottom() - 2.5),
                Vec2::new(flank, 2.5),
            );
            painter.rect_filled(left_tick, CornerRadius::ZERO, a);
            painter.rect_filled(right_tick, CornerRadius::ZERO, a);
            // Symmetrical center calibration datum notch.
            let mid_w = (rect.width() * 0.08).clamp(20.0, 64.0);
            let mid = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.bottom() - 1.5),
                Vec2::new(mid_w, 2.5),
            );
            painter.rect_filled(mid, CornerRadius::ZERO, with_alpha(a, 0.72));
            draw_calibration_ticks(painter, rect, 24.0, with_alpha(a, 0.28));
        }
    }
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

/// Filled bar height of the JARVIS `HudTicks` meter.
const HUD_BAR_HEIGHT: f32 = 5.0;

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
            let eff_r = if spec.manifest.ambient_accent == AmbientChromeAccent::SakuraBlossomCorner
            {
                cr(rect.height() * 0.5)
            } else {
                r
            };
            let eff_track =
                if spec.manifest.ambient_accent == AmbientChromeAccent::SakuraBlossomCorner {
                    with_alpha(tokens.accent, 0.14)
                } else {
                    track
                };
            painter.rect_filled(rect, eff_r, eff_track);
            if f > 0.0 {
                painter.rect_filled(fill_rect, eff_r, color);
            }
        }
        MeterVariant::FlatStrip => {
            // Flat Breeze progress strip: crisp low-radius bar with subtle 1 px track outline.
            let flat_r = CornerRadius::same(2);
            painter.rect_filled(rect, flat_r, track);
            if f > 0.0 {
                painter.rect_filled(fill_rect, flat_r, color);
            }
            painter.rect_stroke(
                rect,
                flat_r,
                Stroke::new(1.0, with_alpha(tokens.border, 0.55)),
                StrokeKind::Inside,
            );
        }
        MeterVariant::SegmentedVfd => {
            let is_anime = spec.manifest.ambient_accent == AmbientChromeAccent::CyberChamferStrip;
            let seg_w = if is_anime { 7.0 } else { 4.5 };
            let gap = if is_anime { 2.5 } else { 2.0 };
            let n = ((rect.width() + gap) / (seg_w + gap))
                .floor()
                .clamp(1.0, 256.0) as usize;
            let lit = (f * n as f32).round() as usize;
            let unlit = if is_anime {
                mix_rgb(tokens.card_fill, tokens.border, 0.42)
            } else {
                mix_rgb(tokens.card_fill, tokens.border, 0.18)
            };
            let cap = mix_rgb(color, Color32::WHITE, 0.35);
            let bloom = spec.surface.phosphor_bloom && tokens.scanline_alpha > 0.0;
            let skew = if is_anime {
                (rect.height() * 0.32).min(4.0)
            } else {
                0.0
            };
            for i in 0..n {
                let x = rect.left() + i as f32 * (seg_w + gap);
                let seg =
                    Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(seg_w, rect.height()));
                if is_anime {
                    let right_top = (seg.right() + skew).min(rect.right());
                    let poly = vec![
                        Pos2::new(seg.left() + skew.min(seg.width()), seg.top()),
                        Pos2::new(right_top, seg.top()),
                        Pos2::new((right_top - skew).max(seg.left()), seg.bottom()),
                        Pos2::new(seg.left(), seg.bottom()),
                    ];
                    let seg_fill = if i < lit { color } else { unlit };
                    painter.add(egui::Shape::convex_polygon(
                        poly,
                        seg_fill,
                        Stroke::new(1.0, tokens.border),
                    ));
                } else if i < lit {
                    if bloom {
                        painter.rect_stroke(
                            seg.expand(0.75),
                            CornerRadius::ZERO,
                            Stroke::new(1.0, with_alpha(color, 0.24)),
                            StrokeKind::Outside,
                        );
                    }
                    painter.rect_filled(seg, CornerRadius::ZERO, color);
                    if seg.height() >= 5.0 {
                        painter.hline(
                            seg.x_range(),
                            seg.top() + 0.5,
                            Stroke::new(1.0, with_alpha(cap, 0.72)),
                        );
                    }
                } else {
                    painter.rect_filled(seg, CornerRadius::ZERO, unlit);
                }
            }
        }
        MeterVariant::GlossBar => {
            let is_vista = spec.surface.aero_jewel_sheen;
            let is_brass = spec.manifest.ambient_accent == AmbientChromeAccent::BrassRivets;
            if is_brass {
                // Victorian brass sight-glass tube meter with end-caps and glowing fluid fill.
                let tube_r = cr((rect.height() * 0.45).min(6.0));
                let cap_w = (rect.height() * 0.55)
                    .clamp(3.0, 7.0)
                    .min(rect.width() * 0.16);
                let glass_rect = Rect::from_min_max(
                    Pos2::new(rect.left() + cap_w * 0.6, rect.top()),
                    Pos2::new(
                        (rect.right() - cap_w * 0.6).max(rect.left() + cap_w * 0.6 + 1.0),
                        rect.bottom(),
                    ),
                );
                let glass_well = Color32::from_rgb(18, 15, 13);
                painter.rect_filled(glass_rect, tube_r, glass_well);
                let fill_w = glass_rect.width() * f;
                if f > 0.0 && fill_w > 0.5 {
                    let g_fill =
                        Rect::from_min_size(glass_rect.min, Vec2::new(fill_w, glass_rect.height()));
                    let base = mix_rgb(color, Color32::BLACK, 0.14);
                    let hi = mix_rgb(color, Color32::from_rgb(255, 238, 198), 0.34);
                    painter.rect_filled(g_fill, tube_r, base);
                    let top_band = Rect::from_min_size(
                        g_fill.min,
                        Vec2::new(g_fill.width(), (g_fill.height() * 0.46).max(1.0)),
                    );
                    painter.rect_filled(top_band, tube_r, hi);
                }
                // Static glass reflection streak.
                if glass_rect.width() > 10.0 {
                    painter.hline(
                        (glass_rect.left() + 2.0)..=(glass_rect.right() - 2.0),
                        glass_rect.top() + 1.5,
                        Stroke::new(1.0, with_alpha(Color32::from_rgb(255, 240, 208), 0.38)),
                    );
                }
                painter.rect_stroke(
                    glass_rect,
                    tube_r,
                    Stroke::new(1.0, with_alpha(tokens.accent, 0.85)),
                    StrokeKind::Inside,
                );
                // Brass end-caps on left and right ends.
                let left_cap = Rect::from_min_size(rect.min, Vec2::new(cap_w, rect.height()));
                let right_cap = Rect::from_min_size(
                    Pos2::new(rect.right() - cap_w, rect.top()),
                    Vec2::new(cap_w, rect.height()),
                );
                for cap in [left_cap, right_cap] {
                    painter.rect_filled(cap, CornerRadius::same(2), tokens.accent);
                    painter.rect_stroke(
                        cap,
                        CornerRadius::same(2),
                        Stroke::new(0.9, with_alpha(tokens.bevel_dark, 0.9)),
                        StrokeKind::Inside,
                    );
                }
            } else {
                let track_fill = if is_vista {
                    mix_rgb(tokens.window_fill, Color32::BLACK, 0.28)
                } else {
                    mix_rgb(tokens.card_fill, tokens.border, 0.32)
                };
                painter.rect_filled(rect, r, track_fill);
                // Subtle recessed top inner shadow inside track.
                let recess_h = (rect.height() * 0.35).max(1.0);
                painter.rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), recess_h)),
                    CornerRadius {
                        nw: r.nw,
                        ne: r.ne,
                        sw: 0,
                        se: 0,
                    },
                    with_alpha(Color32::BLACK, if is_vista { 0.30 } else { 0.08 }),
                );
                if f > 0.0 {
                    // Two-stop jewel-toned fill: bright upper half, richer lower base.
                    let lower = mix_rgb(color, Color32::BLACK, if is_vista { 0.16 } else { 0.10 });
                    let upper = mix_rgb(color, Color32::WHITE, if is_vista { 0.24 } else { 0.28 });
                    painter.rect_filled(fill_rect, r, lower);
                    let gloss = Rect::from_min_size(
                        fill_rect.min,
                        Vec2::new(fill_rect.width(), (fill_rect.height() * 0.5).max(1.0)),
                    );
                    let gloss_r = CornerRadius {
                        nw: r.nw,
                        ne: r.ne,
                        sw: 0,
                        se: 0,
                    };
                    painter.rect_filled(gloss, gloss_r, upper);
                    if fill_rect.width() > 6.0 {
                        painter.hline(
                            (fill_rect.left() + 2.0)..=(fill_rect.right() - 2.0),
                            fill_rect.top() + 1.0,
                            Stroke::new(1.0, with_alpha(Color32::WHITE, 0.58)),
                        );
                    }
                    if f < 0.99 && fill_rect.width() > 2.0 {
                        painter.vline(
                            fill_rect.right() - 0.5,
                            (fill_rect.top() + 1.0)
                                ..=(fill_rect.bottom() - 1.0).max(fill_rect.top() + 1.0),
                            Stroke::new(1.0, with_alpha(Color32::WHITE, 0.50)),
                        );
                    }
                }
                let border_col = if is_vista {
                    with_alpha(tokens.chrome_accent, 0.55)
                } else {
                    tokens.border
                };
                painter.rect_stroke(rect, r, Stroke::new(1.0, border_col), StrokeKind::Inside);
            }
        }
        MeterVariant::HudTicks => {
            // Segmented holographic HUD tick bar with major/minor calibration baseline notches.
            let seg_w = 3.0;
            let gap = 2.0;
            let n = ((rect.width() + gap) / (seg_w + gap))
                .floor()
                .clamp(4.0, 160.0) as usize;
            let bar_h = HUD_BAR_HEIGHT.max(rect.height() * 0.72).min(rect.height());
            let bar = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), bar_h));
            let lit = (f * n as f32).round() as usize;
            let unlit = with_alpha(tokens.border, 0.28);
            let bloom = spec.surface.phosphor_bloom && tokens.scanline_alpha >= 0.0;
            for i in 0..n {
                let x = bar.left() + i as f32 * (seg_w + gap);
                let seg =
                    Rect::from_min_size(Pos2::new(x, bar.top()), Vec2::new(seg_w, bar.height()));
                if i < lit {
                    if bloom {
                        painter.rect_stroke(
                            seg.expand(0.6),
                            CornerRadius::ZERO,
                            Stroke::new(0.9, with_alpha(color, 0.22)),
                            StrokeKind::Outside,
                        );
                    }
                    painter.rect_filled(seg, CornerRadius::ZERO, color);
                } else {
                    painter.rect_filled(seg, CornerRadius::ZERO, unlit);
                }
            }
            let notch = with_alpha(tokens.text_secondary, 0.55);
            for i in 0..=20 {
                let x = (rect.left() + rect.width() * i as f32 / 20.0)
                    .clamp(rect.left() + 0.5, rect.right() - 0.5);
                let h = if i % 5 == 0 {
                    rect.height().min(3.5)
                } else {
                    rect.height().min(1.8)
                };
                painter.vline(
                    x,
                    (rect.bottom() - h)..=rect.bottom(),
                    Stroke::new(0.9, notch),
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

/// Computes the exact `3 px` rounded vertical left accent indicator pill rect
/// for Windows 11 `NavigationView` active navigation rows.
pub fn windows11_active_nav_pill_rect(row_rect: Rect) -> Rect {
    if !paintable(row_rect) {
        return Rect::NOTHING;
    }
    let pill_w = 3.0_f32.min(row_rect.width());
    let pill_h = (row_rect.height() * 0.56).clamp(12.0_f32.min(row_rect.height()), 20.0);
    let x = (row_rect.left() + 2.0).min(row_rect.right() - pill_w);
    let y = row_rect.center().y - pill_h * 0.5;
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(pill_w, pill_h))
}

/// Active sidebar row highlight driven by `spec.widgets.nav_indicator` and `tokens.chrome_accent`.
fn nav_indicator_shapes(
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    bleed: f32,
) -> Vec<egui::Shape> {
    if !paintable(rect) {
        return Vec::new();
    }
    let radius = spec.geometry.control_radius;
    let accent = tokens.chrome_accent;
    match spec.widgets.nav_indicator {
        NavIndicatorStyle::PillBleed => {
            if spec.manifest.ambient_accent == AmbientChromeAccent::CyberChamferStrip {
                // Angled cyber-anime chamfered nav marker (translucent cyan backing so white text stays >= 4.5:1).
                let cut = 7.0_f32.min(rect.height() * 0.35);
                let pts = chamfered_rect_points(rect, cut);
                let bar_pts = vec![
                    rect.left_top(),
                    Pos2::new(rect.left() + 5.0, rect.top()),
                    Pos2::new(rect.left() + 3.0, rect.bottom()),
                    rect.left_bottom(),
                ];
                let mut shapes = vec![
                    egui::Shape::convex_polygon(
                        pts.clone(),
                        with_alpha(accent, 0.24),
                        Stroke::NONE,
                    ),
                    egui::Shape::closed_line(pts, Stroke::new(2.0, tokens.border)),
                    egui::Shape::convex_polygon(bar_pts, accent, Stroke::NONE),
                    egui::Shape::rect_stroke(
                        rect.shrink(1.0),
                        CornerRadius::ZERO,
                        Stroke::new(1.0, with_alpha(accent, 0.65)),
                        StrokeKind::Inside,
                    ),
                ];
                if rect.width() >= 90.0 {
                    shapes.push(egui::Shape::line_segment(
                        [
                            Pos2::new(rect.right() - 14.0, rect.bottom() - 3.0),
                            Pos2::new(rect.right() - 7.0, rect.top() + 3.0),
                        ],
                        Stroke::new(2.0, tokens.signal_accent),
                    ));
                }
                shapes
            } else if spec.manifest.ambient_accent == AmbientChromeAccent::SakuraBlossomCorner {
                let pill_r = cr(rect.height() * 0.5);
                let sink = ShapeSink::new();
                sink.rect_filled(rect, pill_r, with_alpha(accent, 0.18));
                sink.rect_stroke(
                    rect,
                    pill_r,
                    Stroke::new(1.0, with_alpha(accent, 0.42)),
                    StrokeKind::Inside,
                );
                if rect.width() >= 110.0 {
                    draw_sakura_blossom(
                        &sink,
                        Pos2::new(rect.right() - 14.0, rect.center().y),
                        2.1,
                        with_alpha(accent, 0.72),
                        Color32::from_rgba_unmultiplied(246, 183, 198, 175),
                        Color32::from_rgb(212, 165, 106),
                    );
                }
                sink.into_shapes()
            } else {
                let b = if bleed.is_finite() {
                    bleed.clamp(0.0, 16.0)
                } else {
                    0.0
                };
                let outer = rect.expand2(Vec2::new(b, 0.0));
                let mut shapes = Vec::with_capacity(3);
                if b > 0.0 {
                    shapes.push(egui::Shape::rect_filled(
                        outer,
                        cr(radius + b * 0.5),
                        with_alpha(accent, if tokens.chrome_muted { 0.08 } else { 0.14 }),
                    ));
                }
                shapes.push(egui::Shape::rect_filled(
                    rect,
                    cr(radius),
                    with_alpha(accent, if tokens.chrome_muted { 0.13 } else { 0.22 }),
                ));
                if spec.surface.top_specular_alpha > 0.0 {
                    shapes.push(egui::Shape::rect_stroke(
                        rect,
                        cr(radius),
                        Stroke::new(
                            1.0,
                            with_alpha(tokens.specular, spec.surface.top_specular_alpha),
                        ),
                        StrokeKind::Inside,
                    ));
                }
                shapes
            }
        }
        NavIndicatorStyle::LeftAccentPill => {
            let pill = windows11_active_nav_pill_rect(rect);
            vec![
                egui::Shape::rect_filled(
                    rect,
                    cr(radius),
                    with_alpha(tokens.border, if tokens.chrome_muted { 0.16 } else { 0.24 }),
                ),
                egui::Shape::rect_filled(
                    rect,
                    cr(radius),
                    with_alpha(accent, if tokens.chrome_muted { 0.07 } else { 0.12 }),
                ),
                egui::Shape::rect_stroke(
                    rect,
                    cr(radius),
                    Stroke::new(0.75, with_alpha(tokens.border, 0.45)),
                    StrokeKind::Inside,
                ),
                egui::Shape::rect_filled(pill, CornerRadius::same(2), accent),
            ]
        }
        NavIndicatorStyle::LeftHighlightRail => {
            let rail = Rect::from_min_max(
                rect.left_top(),
                Pos2::new((rect.left() + 3.0).min(rect.right()), rect.bottom()),
            );
            vec![
                egui::Shape::rect_filled(
                    rect,
                    cr(radius.min(3.0)),
                    with_alpha(accent, if tokens.chrome_muted { 0.13 } else { 0.20 }),
                ),
                egui::Shape::rect_stroke(
                    rect,
                    cr(radius.min(3.0)),
                    Stroke::new(1.0, with_alpha(accent, 0.45)),
                    StrokeKind::Inside,
                ),
                egui::Shape::rect_filled(rail, CornerRadius::same(1), accent),
            ]
        }
        NavIndicatorStyle::AeroBevelPill => {
            let is_vista = spec.surface.aero_jewel_sheen;
            let pill_r = cr(radius.max(3.0));
            let lower_col = if is_vista {
                with_alpha(accent, 0.42)
            } else {
                with_alpha(mix_rgb(accent, Color32::WHITE, 0.62), 0.72)
            };
            let upper_col = if is_vista {
                with_alpha(mix_rgb(accent, Color32::WHITE, 0.32), 0.36)
            } else {
                with_alpha(Color32::WHITE, 0.58)
            };
            let border_col = if is_vista {
                with_alpha(mix_rgb(accent, Color32::WHITE, 0.22), 0.90)
            } else {
                with_alpha(mix_rgb(accent, tokens.border, 0.35), 0.90)
            };
            let top_half = Rect::from_min_size(
                rect.min,
                Vec2::new(rect.width(), (rect.height() * 0.48).max(1.0)),
            );
            let top_r = CornerRadius {
                nw: pill_r.nw,
                ne: pill_r.ne,
                sw: 0,
                se: 0,
            };
            let mut shapes = Vec::with_capacity(5);
            if is_vista {
                shapes.push(egui::Shape::rect_stroke(
                    rect.expand(0.75),
                    cr(radius.max(3.0) + 0.75),
                    Stroke::new(1.5, with_alpha(accent, 0.26)),
                    StrokeKind::Outside,
                ));
            }
            shapes.push(egui::Shape::rect_filled(rect, pill_r, lower_col));
            shapes.push(egui::Shape::rect_filled(top_half, top_r, upper_col));
            shapes.push(egui::Shape::rect_stroke(
                rect,
                pill_r,
                Stroke::new(1.0, border_col),
                StrokeKind::Inside,
            ));
            shapes.push(egui::Shape::rect_stroke(
                rect.shrink(1.0),
                cr((radius.max(3.0) - 1.0).max(0.0)),
                Stroke::new(
                    1.0,
                    with_alpha(Color32::WHITE, if is_vista { 0.28 } else { 0.80 }),
                ),
                StrokeKind::Inside,
            ));
            shapes
        }
        NavIndicatorStyle::MinimalistDot => {
            // Swiss active indicator: single Braun signal-orange circle dot, zero background fill.
            let dot_x = (rect.left() + 4.0).min(rect.right());
            vec![egui::Shape::circle_filled(
                Pos2::new(dot_x, rect.center().y),
                3.0,
                tokens.signal_accent,
            )]
        }
        NavIndicatorStyle::RackLedButton => rack_button_housing_shapes(
            rect,
            true,
            false,
            spec.manifest.ambient_accent == AmbientChromeAccent::BrassRivets,
            tokens,
        ),
    }
}

/// Pure shape generator for a machined recessed `HardwareRack` push-button plate
/// with a glowing amber LED (or riveted antique brass filament tab when `brass_bezel` is true).
fn rack_button_housing_shapes(
    rect: Rect,
    selected: bool,
    hovered: bool,
    brass_bezel: bool,
    tokens: &ResolvedStyleTokens,
) -> Vec<egui::Shape> {
    if !paintable(rect) {
        return Vec::new();
    }
    let plate = rect.shrink2(Vec2::new(0.0, 1.0));
    if brass_bezel {
        let sink = ShapeSink::new();
        let fill = if selected {
            mix_rgb(tokens.elevated_fill, tokens.signal_accent, 0.22)
        } else if hovered {
            mix_rgb(tokens.elevated_fill, tokens.accent, 0.12)
        } else {
            tokens.card_fill
        };
        let r = CornerRadius::same(3);
        sink.rect_filled(plate, r, fill);
        let rim = if selected {
            tokens.signal_accent
        } else {
            with_alpha(tokens.accent, 0.65)
        };
        sink.rect_stroke(plate, r, Stroke::new(1.25, rim), StrokeKind::Inside);
        let light = Color32::from_rgb(255, 238, 198);
        let lamp = Pos2::new(
            (plate.left() + 12.0).min(plate.right() - 4.0),
            plate.center().y,
        );
        if selected {
            // Warm amber filament glow behind the active brass tab lamp.
            sink.add(egui::Shape::circle_filled(
                lamp,
                6.5,
                with_alpha(tokens.signal_accent, 0.28),
            ));
            sink.add(egui::Shape::circle_filled(lamp, 3.6, tokens.signal_accent));
            sink.add(egui::Shape::circle_stroke(
                lamp,
                3.6,
                Stroke::new(0.9, tokens.accent),
            ));
        } else {
            draw_brass_rivet(&sink, lamp, 2.5, tokens.accent, tokens.bevel_dark, light);
        }
        if plate.width() >= 90.0 {
            draw_brass_rivet(
                &sink,
                Pos2::new(plate.right() - 8.0, plate.center().y),
                2.0,
                tokens.accent,
                tokens.bevel_dark,
                light,
            );
        }
        return sink.into_shapes();
    }
    let fill = if selected {
        mix_rgb(tokens.card_fill, tokens.window_fill, 0.25)
    } else if hovered {
        mix_rgb(tokens.window_fill, tokens.border, 0.22)
    } else {
        mix_rgb(tokens.window_fill, tokens.card_fill, 0.45)
    };
    let mut shapes = Vec::with_capacity(8);
    shapes.push(egui::Shape::rect_filled(plate, CornerRadius::ZERO, fill));
    let top_left = if selected {
        tokens.bevel_dark
    } else {
        tokens.bevel_light
    };
    let bot_right = if selected {
        tokens.bevel_light
    } else {
        tokens.bevel_dark
    };
    shapes.push(egui::Shape::hline(
        plate.x_range(),
        plate.top() + 0.5,
        Stroke::new(1.0, top_left),
    ));
    shapes.push(egui::Shape::vline(
        plate.left() + 0.5,
        plate.y_range(),
        Stroke::new(1.0, top_left),
    ));
    shapes.push(egui::Shape::hline(
        plate.x_range(),
        plate.bottom() - 0.5,
        Stroke::new(1.0, bot_right),
    ));
    shapes.push(egui::Shape::vline(
        plate.right() - 0.5,
        plate.y_range(),
        Stroke::new(1.0, bot_right),
    ));
    shapes.push(egui::Shape::rect_stroke(
        plate,
        CornerRadius::ZERO,
        Stroke::new(1.0, tokens.border),
        StrokeKind::Inside,
    ));
    // Square physical indicator LED socket on the left of the push-button.
    let led_rect = Rect::from_center_size(
        Pos2::new(
            (plate.left() + 12.0).min(plate.right() - 4.0),
            plate.center().y,
        ),
        Vec2::splat(7.0),
    );
    if selected {
        let led_col = tokens.signal_accent;
        shapes.push(egui::Shape::rect_stroke(
            led_rect.expand(1.5),
            CornerRadius::ZERO,
            Stroke::new(1.5, with_alpha(led_col, 0.35)),
            StrokeKind::Outside,
        ));
        shapes.push(egui::Shape::rect_filled(
            led_rect,
            CornerRadius::ZERO,
            led_col,
        ));
    } else {
        let socket_col = mix_rgb(tokens.card_fill, tokens.border, 0.22);
        shapes.push(egui::Shape::rect_filled(
            led_rect,
            CornerRadius::ZERO,
            socket_col,
        ));
        shapes.push(egui::Shape::rect_stroke(
            led_rect,
            CornerRadius::ZERO,
            Stroke::new(0.8, with_alpha(tokens.bevel_dark, 0.9)),
            StrokeKind::Inside,
        ));
    }
    shapes
}

/// Paints a machined `HardwareRack` recessed push-button plate (used for both active and idle rows).
#[allow(dead_code)]
pub fn draw_rack_button_housing(
    painter: &Painter,
    rect: Rect,
    selected: bool,
    hovered: bool,
    tokens: &ResolvedStyleTokens,
) {
    painter.extend(rack_button_housing_shapes(
        rect, selected, hovered, false, tokens,
    ));
}

/// Paints a `HardwareRack` nav plate tailored to `spec` (gunmetal VFD button vs brass riveted tab).
pub fn draw_rack_button_housing_for_spec(
    painter: &Painter,
    rect: Rect,
    selected: bool,
    hovered: bool,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    let brass_bezel = spec.manifest.ambient_accent == AmbientChromeAccent::BrassRivets;
    painter.extend(rack_button_housing_shapes(
        rect,
        selected,
        hovered,
        brass_bezel,
        tokens,
    ));
}

/// Active sidebar row highlight with an outward bleed of `bleed` points.
pub fn draw_optical_row_highlight(
    painter: &Painter,
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    bleed: f32,
) {
    painter.extend(nav_indicator_shapes(rect, spec, tokens, bleed));
}

/// Hold-to-confirm destructive button. Returns the response and `true` on the frame the
/// hold completes. Progress lives in egui temp memory salted by `spec.style`. Space/Enter
/// hold works while focused. Uses `TEXT_BODY` (`14.0 px`), minimum size 24x24, a 2.0 px
/// focus ring, and reports `AccessKit` hold progress while held or draining.
pub fn hold_to_confirm_button(
    ui: &mut egui::Ui,
    label: &str,
    hold_secs: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) -> (egui::Response, bool) {
    let font = FontId::proportional(TEXT_BODY);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, tokens.text_primary);
    let size = Vec2::new(
        (galley.size().x + 24.0).max(MIN_TARGET),
        (galley.size().y + 12.0).max(MIN_TARGET),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

    let enabled = ui.is_enabled();
    let key_held = resp.has_focus()
        && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter));
    let held = enabled && (resp.is_pointer_button_down_on() || key_held);
    let (dt, now) = ui.input(|i| (i.stable_dt, i.time));

    // Progress and the time it was last drawn. Salted by `spec.style` so switching styles
    // never inherits stale hold progress.
    let id = resp.id.with(("hold_to_confirm", spec.style));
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

    let hold_pct = (progress * 100.0).round();
    let a11y_label = if confirmed {
        format!("{label}: confirmed")
    } else if progress > 0.0 || held {
        format!("{label}: holding {hold_pct:.0}%")
    } else {
        label.to_owned()
    };
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::Button, enabled, &a11y_label);
        if progress > 0.0 || held {
            info.value = Some(f64::from(hold_pct));
            info.current_text_value = Some(format!("{hold_pct:.0}%"));
        }
        info
    });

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
                UiStyle::NexusModern,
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
                paint_toolbar_chrome(&painter, zero, spec, &tokens);
                draw_style_mini_preview(ui, zero, style, &tokens);
                // Tiny but positive rect must not panic either.
                let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0));
                draw_styled_card_chrome(&painter, tiny, spec, &tokens, false, true);
                paint_toolbar_chrome(&painter, tiny, spec, &tokens);
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn surface_painter_handles_all_styles_and_zero_rects() {
        let ctx = egui::Context::default();
        let meta = crate::theme::CrystalGlassPreset::NexusDefault.metadata();
        let zero = Rect::from_min_size(Pos2::ZERO, Vec2::ZERO);
        let card = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(240.0, 120.0));
        for style in UiStyle::ALL {
            let tokens = crate::style::resolve_surface_tokens(
                style,
                &meta,
                nexus_core::DisplayMode::Color,
                1.0,
                crate::style::EnvFlags::default(),
            );
            let sp = SurfacePainter::new(style.spec(), &tokens);
            assert!(sp.card_shapes(zero, false, false).is_empty());
            assert!(sp.inner_tile_shapes(zero, 8.0).is_empty());
            assert!(sp.header_band_shapes(zero).is_empty());
            assert!(sp.divider_shapes(zero, false).is_empty());
            assert!(sp.popover_frame_shapes(zero).is_empty());
            assert!(sp.focus_ring_shapes(zero, 4.0).is_empty());
            assert!(sp.active_pill_bleed_shapes(zero, 4.0).is_empty());
            assert!(sp.ambient_accent_shapes(zero).is_empty());

            assert!(!sp.card_shapes(card, true, true).is_empty());
            assert!(!sp.header_band_shapes(card).is_empty());
            assert!(!sp.divider_shapes(card, false).is_empty());
            assert!(!sp.divider_shapes(card, true).is_empty());
            assert!(!sp.popover_frame_shapes(card).is_empty());
            assert!(!sp.focus_ring_shapes(card, 6.0).is_empty());
            assert!(!sp.active_pill_bleed_shapes(card, 4.0).is_empty());
            let _ = sp.ambient_accent_shapes(card);
            let _ = sp.surface_tinted_shadow([0, 2], 12, 0.25);

            if style.spec().surface.flat_nested_cards {
                assert!(sp.inner_tile_shapes(card, 8.0).is_empty());
            } else {
                assert!(!sp.inner_tile_shapes(card, 8.0).is_empty());
            }
        }
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let tokens = crate::style::resolve_surface_tokens(
                UiStyle::MacOs27,
                &meta,
                nexus_core::DisplayMode::Color,
                1.0,
                crate::style::EnvFlags::default(),
            );
            let sp = SurfacePainter::new(UiStyle::MacOs27.spec(), &tokens);
            let _ = sp.with_card_frame(ui, egui::Margin::same(12), false, false, |ui| {
                let _ = sp.with_inner_tile(ui, 8.0, |ui| {
                    ui.label("Inside");
                });
            });
            let (resp, confirmed) = hold_to_confirm_button(
                ui,
                "Hold to Quit",
                DEFAULT_HOLD_SECS,
                UiStyle::MacOs27.spec(),
                &tokens,
                false,
            );
            assert!(resp.rect.height() >= MIN_TARGET);
            assert!(!confirmed);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn tier1_windows11_nav_pill_kde_flat_card_and_macos_floating_rim() {
        let row = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(220.0, 28.0));
        let pill = windows11_active_nav_pill_rect(row);
        assert!(
            (pill.width() - 3.0).abs() < 1e-4,
            "Win11 pill must be 3 px wide"
        );
        assert!(pill.height() >= 12.0 && pill.height() < row.height());
        assert!((pill.center().y - row.center().y).abs() < 1e-4);
        assert!(pill.left() >= row.left() && pill.right() < row.left() + 12.0);
        assert_eq!(windows11_active_nav_pill_rect(Rect::NOTHING), Rect::NOTHING);

        let meta = crate::theme::CrystalGlassPreset::KdeBreezeDark.metadata();
        let kde_tokens = crate::style::resolve_surface_tokens(
            UiStyle::KdePlasma68,
            &meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let card = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(240.0, 120.0));
        let unselected =
            styled_card_chrome_shapes(card, UiStyle::KdePlasma68.spec(), &kde_tokens, false, false);
        let selected =
            styled_card_chrome_shapes(card, UiStyle::KdePlasma68.spec(), &kde_tokens, false, true);
        // Unselected KDE cards stay flat with 1 px structural lines (fill + border only).
        assert_eq!(unselected.len(), 2);
        // Selected KDE cards add the Plasma highlight rail (plus outer selection ring).
        assert!(selected.len() > unselected.len());

        let mac_meta = crate::theme::CrystalGlassPreset::CrystalGlass.metadata();
        let mac_focused = crate::style::resolve_surface_tokens(
            UiStyle::MacOs27,
            &mac_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags {
                window_focused: true,
                ..crate::style::EnvFlags::default()
            },
        );
        let mac_unfocused = crate::style::resolve_surface_tokens(
            UiStyle::MacOs27,
            &mac_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags {
                window_focused: false,
                ..crate::style::EnvFlags::default()
            },
        );
        let sp_on = SurfacePainter::new(UiStyle::MacOs27.spec(), &mac_focused);
        let sp_off = SurfacePainter::new(UiStyle::MacOs27.spec(), &mac_unfocused);
        assert_eq!(sp_on.floating_sidebar_rim_shapes(card).len(), 2);
        assert_eq!(sp_off.floating_sidebar_rim_shapes(card).len(), 2);
        assert!(sp_on.floating_sidebar_rim_shapes(Rect::NOTHING).is_empty());
        assert_ne!(mac_focused.chrome_accent, mac_unfocused.chrome_accent);
    }

    #[test]
    fn batch_a_win7_aero_vista_aurora_and_minimalist_zero_shadow_painters() {
        let card = Rect::from_min_size(Pos2::new(8.0, 8.0), Vec2::new(260.0, 120.0));
        let row = Rect::from_min_size(Pos2::new(8.0, 20.0), Vec2::new(200.0, 28.0));

        // Windows 7: Aero card shadow + white fill + ice-blue header band + sky-blue bevel nav pill.
        let win7_meta = crate::theme::CrystalGlassPreset::CleanLight.metadata();
        let win7_tok = crate::style::resolve_surface_tokens(
            UiStyle::Windows7,
            &win7_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let win7_card =
            styled_card_chrome_shapes(card, UiStyle::Windows7.spec(), &win7_tok, false, false);
        assert!(
            win7_card.len() >= 7,
            "Win7 card must include shadow, fill, header band, sheen, divider, and dual bevel"
        );
        let win7_nav = nav_indicator_shapes(row, UiStyle::Windows7.spec(), &win7_tok, 0.0);
        assert_eq!(win7_nav.len(), 4);

        // Windows Vista: aurora outer halo + obsidian glossy header band + glowing bevel nav pill.
        let vista_meta = crate::theme::CrystalGlassPreset::OceanDepth.metadata();
        let vista_tok = crate::style::resolve_surface_tokens(
            UiStyle::WindowsVista,
            &vista_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let vista_card =
            styled_card_chrome_shapes(card, UiStyle::WindowsVista.spec(), &vista_tok, false, false);
        assert!(
            vista_card.len() >= 8,
            "Vista card must include aurora glow, fill, glossy header band, and dual bevel"
        );
        let vista_nav = nav_indicator_shapes(row, UiStyle::WindowsVista.spec(), &vista_tok, 0.0);
        assert_eq!(vista_nav.len(), 5);

        // Minimalist: zero shadows (cards + popovers + shadow helper), hairline rect, single Braun orange dot.
        let min_meta = crate::theme::CrystalGlassPreset::Minimalist.metadata();
        let min_tok = crate::style::resolve_surface_tokens(
            UiStyle::Minimalist,
            &min_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let min_sp = SurfacePainter::new(UiStyle::Minimalist.spec(), &min_tok);
        assert_eq!(
            min_sp.surface_tinted_shadow([0, 2], 12, 0.25),
            egui::Shadow::NONE
        );
        let min_card = min_sp.card_shapes(card, false, false);
        assert_eq!(
            min_card.len(),
            2,
            "Minimalist card: fill + 1 px hairline only"
        );
        let min_popover = min_sp.popover_frame_shapes(card);
        assert_eq!(
            min_popover.len(),
            2,
            "Minimalist popover must omit drop shadow and specular edge"
        );
        let min_nav = nav_indicator_shapes(row, UiStyle::Minimalist.spec(), &min_tok, 4.0);
        assert_eq!(
            min_nav.len(),
            1,
            "Minimalist nav indicator: single dot only"
        );
        match &min_nav[0] {
            egui::Shape::Circle(c) => {
                assert_eq!(c.fill, Color32::from_rgb(0xE8, 0x5D, 0x04));
            }
            other => panic!("expected Circle dot, got {other:?}"),
        }
    }

    #[test]
    fn batch_b_retro_steamos_and_jarvis_painters() {
        let card = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(280.0, 128.0));
        let row = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(204.0, 28.0));

        // Retro: machined bevels, recessed VFD well, corner hex screw polygons, amber RackLedButton.
        let retro_meta = crate::theme::CrystalGlassPreset::Techno.metadata();
        let retro_tok = crate::style::resolve_surface_tokens(
            UiStyle::Retro,
            &retro_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let retro_card =
            styled_card_chrome_shapes(card, UiStyle::Retro.spec(), &retro_tok, false, false);
        let hex_count = retro_card
            .iter()
            .filter(|s| matches!(s, egui::Shape::Path(p) if p.closed && p.points.len() == 6))
            .count();
        assert_eq!(
            hex_count, 4,
            "Retro VFD card bay must draw 4 corner hex screws"
        );
        let retro_nav = nav_indicator_shapes(row, UiStyle::Retro.spec(), &retro_tok, 0.0);
        assert!(
            retro_nav.len() >= 7,
            "Retro RackLedButton must draw machined plate, bevels, and glowing LED"
        );
        let has_amber_led = retro_nav.iter().any(
            |s| matches!(s, egui::Shape::Rect(r) if r.fill == Color32::from_rgb(0xFF, 0xB0, 0x00)),
        );
        assert!(has_amber_led, "Retro active button must light an amber LED");

        // SteamOS: minimal tile + crisp 2.0 px white focus halo on hover/select.
        let steam_meta = crate::theme::CrystalGlassPreset::Nord.metadata();
        let steam_tok = crate::style::resolve_surface_tokens(
            UiStyle::SteamOs,
            &steam_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let steam_idle =
            styled_card_chrome_shapes(card, UiStyle::SteamOs.spec(), &steam_tok, false, false);
        let steam_sel =
            styled_card_chrome_shapes(card, UiStyle::SteamOs.spec(), &steam_tok, false, true);
        assert!(steam_sel.len() > steam_idle.len());
        let has_white_halo = steam_sel.iter().any(|s| {
            matches!(
                s,
                egui::Shape::Rect(r)
                    if (r.stroke.width - FOCUS_RING_WIDTH).abs() < 1e-4
                        && r.stroke.color == Color32::WHITE
            )
        });
        assert!(
            has_white_halo,
            "SteamOS selected tile must draw a 2.0 px white outer focus halo"
        );

        // JARVIS: corner L-brackets + static calibration ticks.
        let jarvis_meta = crate::theme::CrystalGlassPreset::Futuristic.metadata();
        let jarvis_tok = crate::style::resolve_surface_tokens(
            UiStyle::Jarvis,
            &jarvis_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let jarvis_card =
            styled_card_chrome_shapes(card, UiStyle::Jarvis.spec(), &jarvis_tok, false, false);
        let line_segments = jarvis_card
            .iter()
            .filter(|s| matches!(s, egui::Shape::LineSegment { .. }))
            .count();
        assert!(
            line_segments >= 20,
            "JARVIS card must draw 8 corner L-bracket segments plus calibration ticks (got {line_segments})"
        );
    }

    #[test]
    fn batch_c_anime_sakura_and_steampunk_painters() {
        let card = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(280.0, 130.0));
        let row = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(204.0, 28.0));
        let sidebar = Rect::from_min_size(Pos2::new(0.0, 40.0), Vec2::new(220.0, 620.0));
        let header = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(1280.0, 42.0));

        // Anime: chamfered 6-vertex ink polygon + offset drop-block + 2.0 px ink border + angled nav marker.
        let anime_meta = crate::theme::CrystalGlassPreset::Anime.metadata();
        let anime_tok = crate::style::resolve_surface_tokens(
            UiStyle::Anime,
            &anime_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let anime_card =
            styled_card_chrome_shapes(card, UiStyle::Anime.spec(), &anime_tok, false, false);
        let chamfer_polys = anime_card
            .iter()
            .filter(|s| matches!(s, egui::Shape::Path(p) if p.closed && p.points.len() == 6))
            .count();
        assert!(
            chamfer_polys >= 3,
            "Anime card must emit chamfered drop-block, fill, and 2 px ink outline (got {chamfer_polys})"
        );
        let has_ink_2px = anime_card.iter().any(|s| {
            matches!(
                s,
                egui::Shape::Path(p)
                    if p.closed
                        && (p.stroke.width - 2.0).abs() < 1e-4
                        && p.stroke.color == egui::epaint::ColorMode::Solid(anime_tok.border)
            )
        });
        assert!(has_ink_2px, "Anime card must draw a 2.0 px dark ink border");
        let anime_nav = nav_indicator_shapes(row, UiStyle::Anime.spec(), &anime_tok, 0.0);
        assert!(anime_nav.len() >= 4);
        let anime_sp = SurfacePainter::new(UiStyle::Anime.spec(), &anime_tok);
        assert!(!anime_sp.header_accent_shapes(header).is_empty());

        // Sakura: soft washi card + static outer-corner blossom branch (zero overlap with center).
        let sakura_meta = crate::theme::CrystalGlassPreset::CherryBlossom.metadata();
        let sakura_tok = crate::style::resolve_surface_tokens(
            UiStyle::Sakura,
            &sakura_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let sakura_sp = SurfacePainter::new(UiStyle::Sakura.spec(), &sakura_tok);
        let sakura_card = sakura_sp.card_shapes(card, false, false);
        assert!(
            sakura_card.len() >= 4,
            "Sakura card must emit shadow, pearl fill, rim sheen, and hairline border"
        );
        let sakura_branch = sakura_sp.ambient_accent_shapes(sidebar);
        assert!(
            sakura_branch.len() >= 15,
            "Sakura sidebar must render static corner branch and 5-petal blossoms"
        );
        for s in &sakura_branch {
            let b = s.visual_bounding_rect();
            assert!(
                b.top() > sidebar.bottom() - 80.0 && b.right() < sidebar.left() + 120.0,
                "Sakura blossom chrome must stay tucked in the bottom-left outer corner: {b:?}"
            );
        }
        assert!(!sakura_sp.header_accent_shapes(header).is_empty());

        // SteamPunk: brass bezel card with rivets + corner gear + riveted brass amber nav plate.
        let sp_meta = crate::theme::CrystalGlassPreset::Sunset.metadata();
        let sp_tok = crate::style::resolve_surface_tokens(
            UiStyle::SteamPunk,
            &sp_meta,
            nexus_core::DisplayMode::Color,
            1.0,
            crate::style::EnvFlags::default(),
        );
        let sp_sp = SurfacePainter::new(UiStyle::SteamPunk.spec(), &sp_tok);
        let sp_card = sp_sp.card_shapes(card, false, false);
        let gear_polys = sp_card
            .iter()
            .filter(|s| matches!(s, egui::Shape::Path(p) if p.closed && p.points.len() == 16))
            .count();
        assert_eq!(
            gear_polys, 1,
            "SteamPunk card must draw a static corner gear"
        );
        let rivet_circles = sp_card
            .iter()
            .filter(|s| matches!(s, egui::Shape::Circle(c) if (c.radius - 2.6).abs() < 0.1))
            .count();
        assert!(
            rivet_circles >= 8,
            "SteamPunk card must draw 4 corner brass rivets (fill + stroke each, got {rivet_circles})"
        );
        let sp_nav = nav_indicator_shapes(row, UiStyle::SteamPunk.spec(), &sp_tok, 0.0);
        let has_amber_glow = sp_nav
            .iter()
            .any(|s| matches!(s, egui::Shape::Circle(c) if c.fill == sp_tok.signal_accent));
        assert!(
            has_amber_glow,
            "SteamPunk active brass tab must light its warm amber filament lamp"
        );
        assert!(!sp_sp.ambient_accent_shapes(sidebar).is_empty());
        assert!(!sp_sp.header_accent_shapes(header).is_empty());
    }
}
