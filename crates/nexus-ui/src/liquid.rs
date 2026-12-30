use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_SECTION};

// ---------------------------------------------------------------- Geometry constants (from RustyFiles `liquid.rs`)

pub const SW_W: f32 = 44.0;
pub const SW_H: f32 = 20.0;
pub const SW_INSET: f32 = 1.0;
pub const SW_THUMB_W: f32 = 0.58;
pub const SW_THUMB_H: f32 = 0.90;
pub const SW_HELD: f32 = 1.3;
pub const SW_SLIDE: Duration = Duration::from_millis(180);
pub const SW_STALE: Duration = Duration::from_secs(2);

pub const SL_W: f32 = 200.0;
pub const SL_BOX_H: f32 = 24.0;
pub const SL_TRACK_H: f32 = 4.0;
pub const SL_REST_W: f32 = 22.0;
pub const SL_REST_H: f32 = 14.0;
pub const SL_HELD_W: f32 = 34.0;
pub const SL_HELD_H: f32 = 22.0;

pub const NAV_RAIL_W: f32 = 224.0;
pub const NAV_STRIP_W: f32 = 58.0;
pub const NAV_STRIP_BELOW: f32 = 680.0;
pub const NAV_ROW_H: f32 = 36.0;
pub const CONTENT_MAX_W: f32 = 880.0;
pub const CARD_RADIUS: u8 = 12;
pub const ROW_MIN_H: f32 = 56.0;
pub const HIGHLIGHT_DURATION: Duration = Duration::from_millis(1600);

/// egui temp-memory key for the resolved `ResolvedStyleTokens::focus_ring` colour.
fn focus_ring_key() -> egui::Id {
    egui::Id::unique("nexus_liquid_focus_ring_color")
}

/// Publishes the WCAG-solved `tokens.focus_ring` colour so liquid controls draw their
/// 2.0 px focus ring with it. Call whenever style tokens are re-resolved.
pub fn set_focus_ring_color(ctx: &egui::Context, color: Color32) {
    ctx.data_mut(|d| d.insert_temp(focus_ring_key(), color));
}

/// Focus ring colour for liquid controls: the published token when present, otherwise
/// the accent solved against `surface` for at least 3:1 contrast.
pub fn focus_ring_color(ui: &egui::Ui, accent: Color32, surface: Color32) -> Color32 {
    focus_ring_color_in(ui.ctx(), accent, surface)
}

fn focus_ring_color_in(ctx: &egui::Context, accent: Color32, surface: Color32) -> Color32 {
    ctx.data(|d| d.get_temp::<Color32>(focus_ring_key()))
        .unwrap_or_else(|| crate::style_painters::solve_focus_ring_color(accent, surface))
}

#[inline]
fn white(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[inline]
fn black(a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(0, 0, 0, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Pure thumb box in track-local coordinates (`0..SW_W`, `0..SW_H`).
pub fn switch_thumb_rect(progress: f32, held: bool) -> Rect {
    let w = SW_W * SW_THUMB_W;
    let h = SW_H * SW_THUMB_H;
    let travel = (SW_W - 2.0 * SW_INSET - w).max(0.0);
    let x = SW_INSET + progress.clamp(0.0, 1.0) * travel;
    let y = (SW_H - h) * 0.5;
    let rest = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
    if held {
        Rect::from_center_size(rest.center(), rest.size() * SW_HELD)
    } else {
        rest
    }
}

/// Pure slider thumb rect relative to center `(0, 0)`.
pub fn slider_thumb_size(held: bool, is_glass: bool) -> Vec2 {
    if held && is_glass {
        Vec2::new(SL_HELD_W, SL_HELD_H)
    } else if held {
        Vec2::new(SL_REST_W + 4.0, SL_REST_H + 2.0)
    } else {
        Vec2::new(SL_REST_W, SL_REST_H)
    }
}

/// Returns whether the left navigation rail should collapse to a `58 px` icon strip.
pub fn nav_is_strip(avail_width: f32) -> bool {
    avail_width > 0.0 && avail_width < NAV_STRIP_BELOW
}

#[derive(Clone, Copy, Debug)]
struct SwitchMotion {
    on: bool,
    from: f32,
    since: Option<Instant>,
    seen: Instant,
}

impl SwitchMotion {
    fn new(on: bool, now: Instant) -> Self {
        Self {
            on,
            from: if on { 1.0 } else { 0.0 },
            since: None,
            seen: now,
        }
    }

    fn at(&self, now: Instant) -> f32 {
        match self.since {
            None => {
                if self.on {
                    1.0
                } else {
                    0.0
                }
            }
            Some(s) => {
                let elapsed = now.saturating_duration_since(s);
                let to = if self.on { 1.0 } else { 0.0 };
                if elapsed >= SW_SLIDE {
                    to
                } else {
                    let k = ease_out_cubic(elapsed.as_secs_f32() / SW_SLIDE.as_secs_f32());
                    self.from + (to - self.from) * k
                }
            }
        }
    }

    fn running(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|s| now.saturating_duration_since(s) < SW_SLIDE)
    }

    fn see(&mut self, on: bool, now: Instant, reduced_motion: bool) -> (f32, bool) {
        if reduced_motion {
            *self = Self::new(on, now);
            return (self.at(now), false);
        }
        if now.saturating_duration_since(self.seen) > SW_STALE {
            *self = Self::new(on, now);
        }
        self.seen = now;
        if on != self.on {
            self.from = self.at(now);
            self.on = on;
            self.since = Some(now);
        }
        (self.at(now), self.running(now))
    }
}

/// Minimum interactive height of the toggle.
const TOGGLE_MIN_HIT_H: f32 = 24.0;
/// Squash spring angular frequency (rad/s).
const SW_SQUASH_OMEGA: f32 = 28.0;
/// Velocity kick applied to the squash spring when the toggle flips.
const SW_SQUASH_KICK: f32 = 6.0;

/// Squash spring state stored in egui temp memory.
#[derive(Clone, Copy, Debug, Default)]
struct SquashState {
    value: f32,
    velocity: f32,
}

/// RustyFiles-inspired `44×20 px` capsule toggle switch (no painted state text),
/// `180 ms` cubic ease-out sliding thumb, and a `1.3x` translucent glass lens thumb while held.
///
/// The whole control is one `>= 24 px` tall `Sense::click()` rect,
/// so it is a single Tab stop. Motion snaps when the OS prefers reduced motion.
///
/// `label` is the setting name announced to AccessKit (for example "Visual bloom: On").
/// An empty label announces only the state.
pub fn liquid_toggle(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    is_glass: bool,
) -> egui::Response {
    let reduced = crate::theme::os_prefers_reduced_motion();
    liquid_toggle_with_motion(ui, value, label, is_glass, reduced, None)
}

/// Variant of [`liquid_toggle`] accepting explicit `reduced_motion` and an optional
/// style/view-salted motion ID so switching styles or views never inherits stale velocity.
pub fn liquid_toggle_with_motion(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    is_glass: bool,
    reduced: bool,
    motion_salt: Option<egui::Id>,
) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let accent = ui.visuals().selection.stroke.color;
    let focus_surface = ui.visuals().panel_fill;
    let enabled = ui.is_enabled();

    // The switch paints no On/Off text: the state is conveyed by the track colour, the thumb
    // position and the AccessKit checked state below.
    let total = Vec2::new(SW_W, SW_H.max(TOGGLE_MIN_HIT_H));
    let (rect, mut resp) = ui.allocate_exact_size(total, Sense::click());
    if resp.clicked() && enabled {
        *value = !*value;
        resp.mark_changed();
    }
    let state_text = if *value { "On" } else { "Off" };
    let a11y_label = toggle_accessible_label(label, state_text);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *value, &a11y_label)
    });

    let track = Rect::from_min_size(
        Pos2::new(rect.min.x, rect.center().y - SW_H * 0.5),
        Vec2::new(SW_W, SW_H),
    );

    let now = Instant::now();
    let salt_base = match motion_salt {
        Some(salt) => resp.id.with(salt),
        None => resp.id,
    };
    let motion_id = salt_base.with("liquid_sw_motion");
    let (progress, running) = ui.ctx().data_mut(|d| {
        let mut m = d
            .get_temp::<SwitchMotion>(motion_id)
            .unwrap_or_else(|| SwitchMotion::new(*value, now));
        let res = m.see(*value, now, reduced);
        d.insert_temp(motion_id, m);
        res
    });

    let held = enabled && resp.is_pointer_button_down_on();
    let squash_id = salt_base.with("liquid_sw_squash");
    let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
    let squash_target = if held { 1.0 } else { 0.0 };
    let (squash, squash_busy) = ui.ctx().data_mut(|d| {
        let mut s = d.get_temp::<SquashState>(squash_id).unwrap_or_default();
        if resp.changed() && !reduced {
            s.velocity += SW_SQUASH_KICK;
        }
        let v = crate::style_painters::critically_damped_step(
            s.value,
            &mut s.velocity,
            squash_target,
            dt,
            SW_SQUASH_OMEGA,
            reduced,
        );
        s.value = v;
        let busy = (v - squash_target).abs() > 0.002 || s.velocity.abs() > 0.002;
        d.insert_temp(squash_id, s);
        (v, busy)
    });
    if running || squash_busy {
        ui.ctx().request_repaint();
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let track_fill = if *value {
            if enabled {
                accent
            } else {
                accent.gamma_multiply(0.5)
            }
        } else {
            let base = if dark { white(0.16) } else { black(0.16) };
            if enabled {
                base
            } else {
                base.gamma_multiply(0.5)
            }
        };
        painter.rect_filled(track, CornerRadius::same((SW_H * 0.5) as u8), track_fill);

        let local_thumb = switch_thumb_rect(progress, held && is_glass);
        let mut thumb_rect = local_thumb.translate(track.min.to_vec2());
        // Squash: widen slightly and flatten as the spring moves toward 1.
        let sq = squash.clamp(-0.5, 1.5);
        thumb_rect = Rect::from_center_size(
            thumb_rect.center(),
            Vec2::new(
                thumb_rect.width() * (1.0 + 0.12 * sq),
                thumb_rect.height() * (1.0 - 0.06 * sq),
            ),
        );
        let thumb_cr = CornerRadius::same((thumb_rect.height() * 0.5).ceil() as u8);

        // Soft drop shadow beneath the thumb.
        let shadow_offset = if held && is_glass { 2.5 } else { 1.0 };
        let shadow_alpha = if held && is_glass { 0.28 } else { 0.18 };
        painter.rect_filled(
            thumb_rect.translate(Vec2::new(0.0, shadow_offset)),
            thumb_cr,
            black(shadow_alpha),
        );

        let thumb_fill = if *value {
            toggle_thumb_fill(track_fill)
        } else {
            Color32::WHITE
        };
        let thumb_stroke = toggle_thumb_stroke(thumb_fill);

        if !enabled {
            let disabled_fill = if *value {
                toggle_thumb_fill(accent)
            } else {
                Color32::from_rgb(200, 200, 200)
            };
            painter.rect(
                thumb_rect,
                thumb_cr,
                disabled_fill,
                toggle_thumb_stroke(disabled_fill),
                egui::StrokeKind::Inside,
            );
        } else if held && is_glass {
            let glass_fill = Color32::from_rgba_unmultiplied(
                thumb_fill.r(),
                thumb_fill.g(),
                thumb_fill.b(),
                184,
            );
            let glass_rim = Color32::from_rgba_unmultiplied(
                thumb_fill.r(),
                thumb_fill.g(),
                thumb_fill.b(),
                240,
            );
            painter.rect(
                thumb_rect,
                thumb_cr,
                glass_fill,
                Stroke::new(1.0, glass_rim),
                egui::StrokeKind::Inside,
            );
        } else {
            painter.rect(
                thumb_rect,
                thumb_cr,
                thumb_fill,
                thumb_stroke,
                egui::StrokeKind::Inside,
            );
        }

        if resp.has_focus() {
            crate::style_painters::draw_focus_ring_color(
                painter,
                rect,
                SW_H * 0.5,
                focus_ring_color(ui, accent, focus_surface),
            );
        }
    }

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.changed() {
        ui.ctx().request_repaint();
    }
    resp
}

/// Dark slate ink used for ON toggle knobs over light-accent tracks (e.g. `ObsidianGlass`).
const TOGGLE_THUMB_DARK_INK: Color32 = Color32::from_rgb(15, 23, 42);

/// Returns a WCAG-safe (`>= 3.0:1`) toggle thumb fill against an active `track_fill`.
/// Prefers pure white when it clears `3.0:1` (standard blue/dark accents) and switches
/// to dark slate ink on high-luminance accents such as `ObsidianGlass` (`#FFFFFF`).
pub(crate) fn toggle_thumb_fill(track_fill: Color32) -> Color32 {
    if crate::style::contrast_ratio(Color32::WHITE, track_fill) >= 3.0 {
        Color32::WHITE
    } else {
        TOGGLE_THUMB_DARK_INK
    }
}

/// Crisp `1.0 px` outline stroke pairing with [`toggle_thumb_fill`] so the knob edge
/// remains distinct across all light and dark theme presets.
pub(crate) fn toggle_thumb_stroke(thumb_fill: Color32) -> Stroke {
    if crate::style::relative_luminance(thumb_fill) > 0.5 {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 72))
    } else {
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 96))
    }
}

/// AccessKit label for a toggle: `"<label>: <state>"`, or just the state when unlabeled.
fn toggle_accessible_label(label: &str, state_text: &str) -> String {
    let label = label.trim();
    if label.is_empty() {
        state_text.to_owned()
    } else {
        format!("{label}: {state_text}")
    }
}

/// Numeric types supported by [`liquid_slider`].
pub trait LiquidSliderValue: Copy + PartialEq {
    fn to_f64(self) -> f64;
    fn from_f64(v: f64) -> Self;
    fn format_readout(self, suffix: &str) -> String;
    fn small_step(self) -> f64;
    fn big_step(self) -> f64;
}

impl LiquidSliderValue for u8 {
    fn to_f64(self) -> f64 {
        f64::from(self)
    }

    fn from_f64(v: f64) -> Self {
        v.round().clamp(0.0, f64::from(u8::MAX)) as u8
    }

    fn format_readout(self, suffix: &str) -> String {
        if suffix.is_empty() {
            format!("{self}")
        } else {
            format!("{self}{suffix}")
        }
    }

    fn small_step(self) -> f64 {
        1.0
    }

    fn big_step(self) -> f64 {
        10.0
    }
}

impl LiquidSliderValue for u32 {
    fn to_f64(self) -> f64 {
        f64::from(self)
    }

    fn from_f64(v: f64) -> Self {
        v.round().clamp(0.0, f64::from(u32::MAX)) as u32
    }

    fn format_readout(self, suffix: &str) -> String {
        if suffix.is_empty() {
            format!("{self}")
        } else {
            format!("{self}{suffix}")
        }
    }

    fn small_step(self) -> f64 {
        1.0
    }

    fn big_step(self) -> f64 {
        2.0
    }
}

impl LiquidSliderValue for f32 {
    fn to_f64(self) -> f64 {
        f64::from(self)
    }

    fn from_f64(v: f64) -> Self {
        v as f32
    }

    fn format_readout(self, suffix: &str) -> String {
        if suffix.is_empty() {
            format!("{self:.2}")
        } else {
            format!("{self:.2}{suffix}")
        }
    }

    fn small_step(self) -> f64 {
        0.02
    }

    fn big_step(self) -> f64 {
        0.10
    }
}

impl LiquidSliderValue for f64 {
    fn to_f64(self) -> f64 {
        self
    }

    fn from_f64(v: f64) -> Self {
        v
    }

    fn format_readout(self, suffix: &str) -> String {
        if suffix == "%" || suffix == "°C" {
            format!("{self:.0}{suffix}")
        } else if suffix.is_empty() {
            format!("{self:.1}")
        } else {
            format!("{self:.1}{suffix}")
        }
    }

    fn small_step(self) -> f64 {
        1.0
    }

    fn big_step(self) -> f64 {
        5.0
    }
}

/// RustyFiles-inspired `200×24 px` slider with `4 px` accent track, capsule thumb expanding
/// into a translucent glass lens on drag/hold, and right-aligned numeric readout.
pub fn liquid_slider<T: LiquidSliderValue>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: RangeInclusive<T>,
    suffix: &str,
    is_glass: bool,
) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let accent = ui.visuals().selection.stroke.color;
    let focus_surface = ui.visuals().panel_fill;
    let enabled = ui.is_enabled();

    let min_v = range.start().to_f64();
    let max_v = range.end().to_f64().max(min_v + f64::EPSILON);

    ui.horizontal(|ui| {
        let track_box_w = (ui.available_width() - 56.0).clamp(110.0, SL_W);
        let (rect, mut resp) =
            ui.allocate_exact_size(Vec2::new(track_box_w, SL_BOX_H), Sense::click_and_drag());

        let track_left = rect.left() + SL_REST_W * 0.5;
        let track_right = rect.right() - SL_REST_W * 0.5;
        let track_w = (track_right - track_left).max(1.0);

        if enabled
            && (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
            && let Some(pointer_pos) = resp.interact_pointer_pos()
        {
            let frac = ((pointer_pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let next_raw = min_v + f64::from(frac) * (max_v - min_v);
            let next = T::from_f64(next_raw.clamp(min_v, max_v));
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
        resp.widget_info(|| {
            egui::WidgetInfo::slider(enabled, value.to_f64(), value.format_readout(suffix))
        });

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let track_y = rect.center().y - SL_TRACK_H * 0.5;
            let track_rect = Rect::from_min_size(
                Pos2::new(track_left, track_y),
                Vec2::new(track_w, SL_TRACK_H),
            );
            let track_cr = CornerRadius::same((SL_TRACK_H * 0.5) as u8);
            let bg_col = if dark { white(0.16) } else { black(0.14) };
            painter.rect_filled(
                track_rect,
                track_cr,
                if enabled {
                    bg_col
                } else {
                    bg_col.gamma_multiply(0.5)
                },
            );

            let fill_w = (thumb_cx - track_left).max(0.0);
            if fill_w > 0.5 {
                let fill_rect = Rect::from_min_size(
                    Pos2::new(track_left, track_y),
                    Vec2::new(fill_w, SL_TRACK_H),
                );
                let fill_col = if enabled {
                    accent
                } else {
                    ui.visuals().weak_text_color()
                };
                painter.rect_filled(fill_rect, track_cr, fill_col);
            }

            let held = enabled && (resp.dragged() || resp.is_pointer_button_down_on());
            let thumb_sz = slider_thumb_size(held, is_glass);
            let thumb_rect = Rect::from_center_size(Pos2::new(thumb_cx, rect.center().y), thumb_sz);
            let thumb_cr = CornerRadius::same((thumb_sz.y * 0.5).ceil() as u8);

            let shadow_y = if held && is_glass { 2.5 } else { 1.0 };
            let shadow_a = if held && is_glass { 0.28 } else { 0.18 };
            painter.rect_filled(
                thumb_rect.translate(Vec2::new(0.0, shadow_y)),
                thumb_cr,
                black(shadow_a),
            );

            if !enabled {
                painter.rect_filled(thumb_rect, thumb_cr, Color32::from_rgb(200, 200, 200));
            } else if held && is_glass {
                painter.rect(
                    thumb_rect,
                    thumb_cr,
                    white(0.55),
                    Stroke::new(1.0, white(0.90)),
                    egui::StrokeKind::Inside,
                );
            } else if held {
                painter.rect(
                    thumb_rect,
                    thumb_cr,
                    Color32::WHITE,
                    Stroke::new(1.0, accent),
                    egui::StrokeKind::Inside,
                );
            } else {
                painter.rect_filled(thumb_rect, thumb_cr, Color32::WHITE);
            }

            if resp.has_focus() {
                crate::style_painters::draw_focus_ring_color(
                    painter,
                    rect,
                    SL_BOX_H * 0.5,
                    focus_ring_color(ui, accent, focus_surface),
                );
            }
        }

        if enabled && (resp.hovered() || resp.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        ui.add_space(6.0);
        let readout = value.format_readout(suffix);
        ui.allocate_ui_with_layout(
            Vec2::new(48.0, SL_BOX_H),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let readout_color = if enabled {
                    ui.visuals().strong_text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(readout)
                            .font(FontId::monospace(TEXT_BODY))
                            .strong()
                            .color(readout_color),
                    )
                    .selectable(false),
                );
            },
        );

        resp
    })
    .inner
}

// ---------------------------------------------------------------- Vector icons for Settings UI

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsIcon {
    Appearance,
    Popout,
    Automation,
    Remote,
    Sparkles,
    Sliders,
    Bloom,
    Saturation,
    Curve,
    Speed,
    Density,
    ThemeStudio,
    Alert,
    Clock,
    Shield,
    Update,
    Search,
}

pub fn draw_settings_icon(painter: &egui::Painter, rect: Rect, icon: SettingsIcon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.38;
    let stroke = Stroke::new(1.4, color);

    match icon {
        SettingsIcon::Appearance | SettingsIcon::ThemeStudio => {
            painter.circle_stroke(c, r, stroke);
            painter.circle_filled(Pos2::new(c.x - r * 0.35, c.y - r * 0.2), 1.4, color);
            painter.circle_filled(Pos2::new(c.x + r * 0.35, c.y - r * 0.2), 1.4, color);
            painter.circle_filled(Pos2::new(c.x, c.y + r * 0.35), 1.4, color);
        }
        SettingsIcon::Popout => {
            let box_rect = Rect::from_center_size(c, Vec2::splat(r * 1.8));
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Middle,
            );
            let pip = Rect::from_min_max(
                Pos2::new(c.x, c.y),
                Pos2::new(box_rect.right() - 2.0, box_rect.bottom() - 2.0),
            );
            painter.rect_filled(pip, CornerRadius::same(1), color);
        }
        SettingsIcon::Automation | SettingsIcon::Sliders => {
            for dy in [-r * 0.55, 0.0, r * 0.55] {
                painter.line_segment(
                    [Pos2::new(c.x - r, c.y + dy), Pos2::new(c.x + r, c.y + dy)],
                    stroke,
                );
            }
            painter.circle_filled(Pos2::new(c.x - r * 0.35, c.y - r * 0.55), 2.0, color);
            painter.circle_filled(Pos2::new(c.x + r * 0.35, c.y), 2.0, color);
            painter.circle_filled(Pos2::new(c.x - r * 0.15, c.y + r * 0.55), 2.0, color);
        }
        SettingsIcon::Remote | SettingsIcon::Update => {
            painter.circle_stroke(c, r, stroke);
            painter.circle_stroke(c, r * 0.45, stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], stroke);
        }
        SettingsIcon::Sparkles => {
            painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], stroke);
            painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], stroke);
            let d = r * 0.55;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)],
                stroke,
            );
        }
        SettingsIcon::Bloom => {
            painter.circle_filled(c, r * 0.42, color);
            painter.circle_stroke(c, r, stroke);
        }
        SettingsIcon::Saturation => {
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], stroke);
        }
        SettingsIcon::Curve => {
            let pts = [
                Pos2::new(c.x - r, c.y + r * 0.4),
                Pos2::new(c.x - r * 0.3, c.y - r * 0.6),
                Pos2::new(c.x + r * 0.3, c.y + r * 0.5),
                Pos2::new(c.x + r, c.y - r * 0.4),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        SettingsIcon::Speed => {
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([c, Pos2::new(c.x + r * 0.6, c.y - r * 0.5)], stroke);
        }
        SettingsIcon::Density => {
            for dy in [-r * 0.6, 0.0, r * 0.6] {
                painter.line_segment(
                    [Pos2::new(c.x - r, c.y + dy), Pos2::new(c.x + r, c.y + dy)],
                    stroke,
                );
            }
        }
        SettingsIcon::Alert => {
            let top = Pos2::new(c.x, c.y - r);
            let bl = Pos2::new(c.x - r, c.y + r * 0.8);
            let br = Pos2::new(c.x + r, c.y + r * 0.8);
            painter.line_segment([top, bl], stroke);
            painter.line_segment([bl, br], stroke);
            painter.line_segment([br, top], stroke);
        }
        SettingsIcon::Clock => {
            painter.circle_stroke(c, r, stroke);
            painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.55)], stroke);
            painter.line_segment([c, Pos2::new(c.x + r * 0.45, c.y)], stroke);
        }
        SettingsIcon::Shield => {
            let tl = Pos2::new(c.x - r * 0.8, c.y - r * 0.8);
            let tr = Pos2::new(c.x + r * 0.8, c.y - r * 0.8);
            let bm = Pos2::new(c.x, c.y + r);
            painter.line_segment([tl, tr], stroke);
            painter.line_segment([tl, Pos2::new(tl.x, c.y + r * 0.1)], stroke);
            painter.line_segment([tr, Pos2::new(tr.x, c.y + r * 0.1)], stroke);
            painter.line_segment([Pos2::new(tl.x, c.y + r * 0.1), bm], stroke);
            painter.line_segment([Pos2::new(tr.x, c.y + r * 0.1), bm], stroke);
        }
        SettingsIcon::Search => {
            let center = Pos2::new(c.x - r * 0.18, c.y - r * 0.18);
            painter.circle_stroke(center, r * 0.65, stroke);
            painter.line_segment(
                [
                    Pos2::new(center.x + r * 0.45, center.y + r * 0.45),
                    Pos2::new(c.x + r * 0.9, c.y + r * 0.9),
                ],
                stroke,
            );
        }
    }
}

pub fn hairline_color(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode {
        white(0.07)
    } else {
        black(0.07)
    }
}

pub fn draw_hairline(ui: &mut egui::Ui) {
    let col = hairline_color(ui);
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let inset = if rect.width() > 48.0 { 14.0 } else { 0.0 };
        let p0 = Pos2::new(rect.min.x + inset, rect.center().y);
        let p1 = Pos2::new(rect.max.x - inset, rect.center().y);
        ui.painter().line_segment([p0, p1], Stroke::new(1.0, col));
    }
}

/// Grouped rounded settings card (`CornerRadius::same(12)`, layered luminance separation).
pub fn settings_group_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let fill = ui.visuals().extreme_bg_color;
    let stroke = if ui.visuals().dark_mode {
        Stroke::new(1.0, white(0.05))
    } else {
        Stroke::new(1.0, black(0.08))
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
}

/// Card header with icon, title, subtitle, and optional right-hand controls (pills / reset button).
pub fn settings_group_header(
    ui: &mut egui::Ui,
    icon: SettingsIcon,
    title: &str,
    subtitle: &str,
    accent: Color32,
    trailing: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        if ui.is_rect_visible(icon_rect) {
            draw_settings_icon(ui.painter(), icon_rect, icon, accent);
        }
        ui.add_space(4.0);
        let avail = ui.available_width();
        let max_text_w = (avail - (avail * 0.36).clamp(96.0, 220.0)).max(140.0);
        ui.vertical(|ui| {
            ui.set_max_width(max_text_w);
            ui.add(
                egui::Label::new(
                    RichText::new(title)
                        .font(crate::theme::spacing::font_semibold(16.0))
                        .color(ui.visuals().strong_text_color()),
                )
                .wrap(),
            );
            if !subtitle.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(subtitle)
                            .font(FontId::proportional(12.5))
                            .color(ui.visuals().weak_text_color()),
                    )
                    .wrap(),
                );
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            trailing(ui);
        });
    });
    ui.add_space(SPACE_XS);
    draw_hairline(ui);
    ui.add_space(SPACE_XS);
}

/// Renders one RustyFiles-style settings row (`min_height = 56 px`, icon + title + subtitle + right control).
#[allow(clippy::too_many_arguments)]
pub fn settings_item_row(
    ui: &mut egui::Ui,
    icon: Option<SettingsIcon>,
    title: &str,
    subtitle: Option<&str>,
    highlight_alpha: f32,
    scroll_into_view: bool,
    accent: Color32,
    control: impl FnOnce(&mut egui::Ui),
) {
    let row_frame = if highlight_alpha > 0.0 {
        let wash = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            (highlight_alpha.clamp(0.0, 1.0) * 52.0).round() as u8,
        );
        let stroke_col = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            (highlight_alpha.clamp(0.0, 1.0) * 180.0).round() as u8,
        );
        egui::Frame::new()
            .fill(wash)
            .stroke(Stroke::new(1.0, stroke_col))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 6))
    } else {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 7))
    };

    let resp = row_frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height(46.0);
            ui.horizontal(|ui| {
                ui.set_min_width(ui.available_width());
                if let Some(ic) = icon {
                    let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    if ui.is_rect_visible(ic_rect) {
                        draw_settings_icon(
                            ui.painter(),
                            ic_rect,
                            ic,
                            ui.visuals().weak_text_color(),
                        );
                    }
                    ui.add_space(4.0);
                }
                let avail = ui.available_width();
                let reserve = (avail * 0.50).clamp(168.0, 270.0);
                let max_text_w = (avail - reserve).max(110.0).min(avail);
                ui.vertical(|ui| {
                    ui.set_max_width(max_text_w);
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .font(crate::theme::spacing::font_medium(14.0))
                                .color(ui.visuals().text_color()),
                        )
                        .wrap(),
                    );
                    if let Some(sub) = subtitle
                        && !sub.is_empty()
                    {
                        ui.add(
                            egui::Label::new(
                                RichText::new(sub)
                                    .font(FontId::proportional(12.5))
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .wrap(),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.horizontal(|ui| control(ui));
                });
            });
        })
        .response;

    if scroll_into_view {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
}

/// Collapsible expander card with hairline divider and indented child rows.
pub fn settings_expander_card(
    ui: &mut egui::Ui,
    icon: SettingsIcon,
    title: &str,
    subtitle: &str,
    is_open: &mut bool,
    accent: Color32,
    add_children: impl FnOnce(&mut egui::Ui),
) {
    settings_group_card(ui, |ui| {
        let header_resp = ui
            .horizontal(|ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(ROW_MIN_H - 12.0);
                let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                if ui.is_rect_visible(ic_rect) {
                    draw_settings_icon(ui.painter(), ic_rect, icon, accent);
                }
                ui.add_space(4.0);
                let max_text_w = (ui.available_width() - 32.0).max(140.0);
                ui.vertical(|ui| {
                    ui.set_max_width(max_text_w);
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .font(crate::theme::spacing::font_semibold(16.0))
                                .color(ui.visuals().strong_text_color()),
                        )
                        .wrap(),
                    );
                    if !subtitle.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(subtitle)
                                    .font(FontId::proportional(12.5))
                                    .color(ui.visuals().weak_text_color()),
                            )
                            .wrap(),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let chevron = if *is_open { "▾" } else { "▸" };
                    ui.label(
                        RichText::new(chevron)
                            .font(FontId::proportional(TEXT_SECTION))
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            })
            .response
            .interact(Sense::click());

        header_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        if header_resp.has_focus() {
            crate::style_painters::draw_focus_ring_color(
                ui.painter(),
                header_resp.rect,
                8.0,
                focus_ring_color(ui, accent, ui.visuals().panel_fill),
            );
        }
        if header_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if header_resp.clicked() {
            *is_open = !*is_open;
        }

        // Smooth reveal: animate openness, clip the body to `full_height * openness`.
        let reduced = crate::theme::os_prefers_reduced_motion();
        let anim_id = header_resp.id.with("expander_openness");
        let height_id = header_resp.id.with("expander_body_height");
        let anim_secs = if reduced { 0.0 } else { EXPANDER_ANIM_SECS };
        let openness = ui
            .ctx()
            .animate_bool_with_time(anim_id, *is_open, anim_secs);
        let openness = if reduced {
            if *is_open { 1.0 } else { 0.0 }
        } else {
            openness
        };
        if openness <= 0.0 {
            return;
        }

        let top = ui.cursor().min;
        let width = ui.available_width();
        let prev_full = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(height_id))
            .unwrap_or(0.0);
        let clip_h = if openness >= 1.0 {
            f32::INFINITY
        } else {
            expander_visible_height(prev_full, openness)
        };
        let mut body = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(top, Vec2::new(width, f32::INFINITY)))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let clip = Rect::from_min_size(top, Vec2::new(width, clip_h));
        body.set_clip_rect(body.clip_rect().intersect(clip));
        body.add_space(SPACE_XS);
        draw_hairline(&mut body);
        body.add_space(SPACE_SM);
        body.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_min_width(ui.available_width());
                add_children(ui);
            });
        });
        let full = body.min_rect().height().max(0.0);
        ui.ctx().data_mut(|d| d.insert_temp(height_id, full));
        let shown = expander_visible_height(full, openness);
        ui.allocate_exact_size(Vec2::new(width, shown), Sense::hover());
    });
}

/// Expander reveal duration, in seconds.
const EXPANDER_ANIM_SECS: f32 = 0.18;

/// Visible body height for an expander at `openness` in `[0, 1]`. Fully open shows
/// everything; non-finite input collapses to 0.
fn expander_visible_height(full_height: f32, openness: f32) -> f32 {
    if !full_height.is_finite() || !openness.is_finite() {
        return 0.0;
    }
    let o = openness.clamp(0.0, 1.0);
    if o >= 1.0 {
        full_height.max(0.0)
    } else {
        full_height.max(0.0) * o
    }
}

#[derive(Clone, Debug)]
struct RowHighlightState {
    row_id: &'static str,
    started_at: Instant,
    scrolled: bool,
}

fn highlight_storage_id() -> egui::Id {
    egui::Id::unique("nexus_settings_row_highlight")
}

/// Arms the `1.6 s` accent highlight & one-shot scroll-to-row for `row_id`.
pub fn set_row_highlight(ctx: &egui::Context, row_id: &'static str) {
    ctx.data_mut(|d| {
        d.insert_temp(
            highlight_storage_id(),
            RowHighlightState {
                row_id,
                started_at: Instant::now(),
                scrolled: false,
            },
        );
    });
    ctx.request_repaint();
}

/// Returns `(highlight_alpha, should_scroll_into_view)` for `row_id`.
pub fn consume_row_highlight(ctx: &egui::Context, row_id: &str) -> (f32, bool) {
    let now = Instant::now();
    ctx.data_mut(|d| {
        let Some(mut st) = d.get_temp::<RowHighlightState>(highlight_storage_id()) else {
            return (0.0, false);
        };
        if st.row_id != row_id {
            return (0.0, false);
        }
        let elapsed = now.saturating_duration_since(st.started_at);
        if elapsed >= HIGHLIGHT_DURATION {
            d.remove::<RowHighlightState>(highlight_storage_id());
            return (0.0, false);
        }
        let t = elapsed.as_secs_f32() / HIGHLIGHT_DURATION.as_secs_f32();
        let reduced = crate::theme::os_prefers_reduced_motion();
        // Reduced motion: hold a steady highlight, no per-frame fade or repaint loop.
        let alpha = if reduced {
            1.0
        } else {
            (1.0 - t * t).clamp(0.0, 1.0)
        };
        let should_scroll = !st.scrolled;
        if should_scroll {
            st.scrolled = true;
            d.insert_temp(highlight_storage_id(), st);
        }
        if reduced {
            ctx.request_repaint_after(HIGHLIGHT_DURATION.saturating_sub(elapsed));
        } else {
            ctx.request_repaint();
        }
        (alpha, should_scroll)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_accessible_label_includes_setting_name() {
        assert_eq!(
            toggle_accessible_label("Visual bloom", "On"),
            "Visual bloom: On"
        );
        assert_eq!(toggle_accessible_label("  ", "Off"), "Off");
        assert_eq!(toggle_accessible_label("", "On"), "On");
    }

    #[test]
    fn expander_visible_height_scales_and_clamps() {
        assert_eq!(expander_visible_height(100.0, 0.0), 0.0);
        assert_eq!(expander_visible_height(100.0, 0.5), 50.0);
        assert_eq!(expander_visible_height(100.0, 1.0), 100.0);
        assert_eq!(expander_visible_height(100.0, 2.0), 100.0);
        assert_eq!(expander_visible_height(f32::NAN, 0.5), 0.0);
        assert_eq!(expander_visible_height(-5.0, 1.0), 0.0);
    }

    #[test]
    fn focus_ring_color_prefers_published_token() {
        let ctx = egui::Context::default();
        let token = Color32::from_rgb(1, 2, 3);
        let fallback = focus_ring_color_in(&ctx, Color32::WHITE, Color32::BLACK);
        assert_eq!(
            fallback,
            crate::style_painters::solve_focus_ring_color(Color32::WHITE, Color32::BLACK)
        );
        set_focus_ring_color(&ctx, token);
        assert_eq!(
            focus_ring_color_in(&ctx, Color32::WHITE, Color32::BLACK),
            token
        );
    }

    #[test]
    fn switch_thumb_is_a_capsule_inside_44x20_track() {
        let off = switch_thumb_rect(0.0, false);
        let on = switch_thumb_rect(1.0, false);
        assert!((off.width() - 44.0 * 0.58).abs() < 1e-3);
        assert!((off.height() - 20.0 * 0.90).abs() < 1e-3);
        assert!(off.width() > off.height());
        assert!((off.min.x - 1.0).abs() < 1e-3);
        assert!((on.max.x - (44.0 - 1.0)).abs() < 1e-3);

        let held = switch_thumb_rect(0.5, true);
        let rest = switch_thumb_rect(0.5, false);
        assert!((held.width() - rest.width() * 1.3).abs() < 1e-3);
        assert!((held.center().x - rest.center().x).abs() < 1e-3);
    }

    #[test]
    fn slider_thumb_expands_only_when_held() {
        assert_eq!(slider_thumb_size(false, true), Vec2::new(22.0, 14.0));
        assert_eq!(slider_thumb_size(true, true), Vec2::new(34.0, 22.0));
        assert_eq!(slider_thumb_size(false, false), Vec2::new(22.0, 14.0));
    }

    #[test]
    fn nav_rail_collapses_below_680_px() {
        assert!(!nav_is_strip(800.0));
        assert!(!nav_is_strip(680.0));
        assert!(nav_is_strip(679.0));
        assert!(!nav_is_strip(0.0));
    }

    #[test]
    fn toggle_thumb_clears_wcag_3_to_1_across_all_23_presets() {
        use crate::theme::CrystalGlassPreset;

        let to_c32 = |srgb: [f32; 3]| -> Color32 {
            Color32::from_rgb(
                (srgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (srgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (srgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
            )
        };

        assert_eq!(CrystalGlassPreset::ALL.len(), 23);
        for preset in CrystalGlassPreset::ALL {
            let meta = preset.metadata();
            let track_fill = to_c32(meta.accent_srgb);
            let thumb = toggle_thumb_fill(track_fill);
            let ratio = crate::style::contrast_ratio(thumb, track_fill);
            assert!(
                ratio >= 3.0,
                "preset {:?} ({}) thumb {:?} vs track {:?} contrast {ratio:.2}:1 < 3.0:1",
                preset,
                meta.accent_hex,
                thumb,
                track_fill
            );
            let stroke = toggle_thumb_stroke(thumb);
            assert!((stroke.width - 1.0).abs() < f32::EPSILON);
        }

        // Pure white accent (e.g. ObsidianGlass / custom light accent) and bright built-in
        // presets must select dark slate ink rather than white-on-white.
        let white_thumb = toggle_thumb_fill(Color32::WHITE);
        assert_eq!(white_thumb, TOGGLE_THUMB_DARK_INK);
        assert!(crate::style::contrast_ratio(white_thumb, Color32::WHITE) >= 15.0);

        for light_preset in [
            CrystalGlassPreset::Neon,
            CrystalGlassPreset::Techno,
            CrystalGlassPreset::Futuristic,
            CrystalGlassPreset::Nord,
            CrystalGlassPreset::KdeBreezeDark,
        ] {
            let track = to_c32(light_preset.metadata().accent_srgb);
            assert_eq!(
                toggle_thumb_fill(track),
                TOGGLE_THUMB_DARK_INK,
                "{light_preset:?} should select dark ink thumb"
            );
        }

        // Standard blue accents keep the crisp white thumb while clearing >= 3.0:1.
        let blue_track = to_c32(CrystalGlassPreset::NexusDefault.metadata().accent_srgb);
        assert_eq!(toggle_thumb_fill(blue_track), Color32::WHITE);
        assert!(crate::style::contrast_ratio(Color32::WHITE, blue_track) >= 3.0);
    }
}
