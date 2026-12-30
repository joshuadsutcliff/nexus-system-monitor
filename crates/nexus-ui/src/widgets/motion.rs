//! Salted motion state IDs and critically damped (`zeta = 1.0`, zero-bounce) micro-interactions.
//!
//! Every animated primitive obeys `reduced_motion` (immediate snap), stores state under an ID
//! salted by `(UiStyle, active_view)`, and requests repaints strictly while moving (0 Hz idle).
#![forbid(unsafe_code)]

use crate::style::{MotionProfile, ResolvedStyleTokens, UiStyle};
use crate::style_painters::{critically_damped_step, rolling_odometer_value};
use crate::views::GuiView;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Vec2};

/// Epsilon under which a critically damped transition snaps to its target and stops repainting.
pub const SETTLE_EPS: f32 = 0.002;

/// Minimum combined opacity allowed during crossfade transitions (`crossfade-dip` guard).
pub const CROSSFADE_SUM_MIN: f32 = 0.95;

/// Maximum combined opacity allowed during crossfade transitions (`crossfade-dip` guard).
pub const CROSSFADE_SUM_MAX: f32 = 1.05;

/// Salts an animation state ID by `(style, view_key, slot)` so switching styles or views
/// never inherits stale velocity or triggers `entrance-replay` / `start-jump`.
#[inline]
pub fn salted_motion_id(base: egui::Id, style: UiStyle, view_key: u64, slot: &str) -> egui::Id {
    base.with(("nexus_motion", style, view_key, slot))
}

/// Deterministic FNV-1a hash of a `GuiView` slug for salting animation state IDs.
#[inline]
pub fn view_motion_key(view: GuiView) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for b in view.slug().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3_u64);
    }
    hash
}

/// Convenience helper salting an animation state ID by `(style, view, slot)`.
#[inline]
pub fn salted_view_motion_id(
    base: egui::Id,
    style: UiStyle,
    view: GuiView,
    slot: &str,
) -> egui::Id {
    salted_motion_id(base, style, view_motion_key(view), slot)
}

/// Critically damped scalar spring state (`zeta = 1.0`, zero overshoot).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SpringTrack {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub settled: bool,
}

impl SpringTrack {
    /// Initializes an already-settled track at `initial` (prevents `entrance-replay`).
    #[inline]
    pub const fn settled_at(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            settled: true,
        }
    }

    /// Advances the spring toward `target`. Returns `true` while still moving.
    pub fn step(&mut self, target: f32, omega: f32, dt: f32, reduced_motion: bool) -> bool {
        if reduced_motion || !target.is_finite() || !self.value.is_finite() {
            let safe = if target.is_finite() { target } else { 0.0 };
            self.value = safe;
            self.target = safe;
            self.velocity = 0.0;
            self.settled = true;
            return false;
        }
        self.target = target;
        if self.settled && (self.value - target).abs() <= SETTLE_EPS {
            self.value = target;
            self.velocity = 0.0;
            return false;
        }
        let next = critically_damped_step(self.value, &mut self.velocity, target, dt, omega, false);
        if (next - target).abs() <= SETTLE_EPS && self.velocity.abs() <= SETTLE_EPS {
            self.value = target;
            self.velocity = 0.0;
            self.settled = true;
            false
        } else {
            self.value = next;
            self.settled = false;
            true
        }
    }
}

/// Steps a salted [`SpringTrack`] in `ctx` temp memory and requests a repaint only while busy.
///
/// First observation seeds directly at `target` (settled) to avoid `entrance-replay` on mount
/// or after switching styles/views.
pub fn step_spring_track(
    ctx: &egui::Context,
    id: egui::Id,
    target: f32,
    omega: f32,
    dt: f32,
    reduced_motion: bool,
) -> (f32, bool) {
    let (value, busy) = ctx.data_mut(|d| {
        let mut track = d
            .get_temp::<SpringTrack>(id)
            .unwrap_or_else(|| SpringTrack::settled_at(target));
        let busy = track.step(target, omega, dt, reduced_motion);
        d.insert_temp(id, track);
        (track.value, busy)
    });
    if busy {
        ctx.request_repaint();
    }
    (value, busy)
}

/// Steps a salted tabular odometer value in `ctx` temp memory with zero idle repaints.
pub fn step_odometer(
    ctx: &egui::Context,
    id: egui::Id,
    target: f32,
    omega: f32,
    dt: f32,
    reduced_motion: bool,
) -> (f32, bool) {
    let safe_target = if target.is_finite() { target } else { 0.0 };
    let (value, busy) = ctx.data_mut(|d| {
        let mut track = d
            .get_temp::<SpringTrack>(id)
            .unwrap_or_else(|| SpringTrack::settled_at(safe_target));
        if reduced_motion || !track.value.is_finite() {
            track = SpringTrack::settled_at(safe_target);
            d.insert_temp(id, track);
            return (track.value, false);
        }
        if track.settled && (track.value - safe_target).abs() <= SETTLE_EPS {
            track.value = safe_target;
            track.target = safe_target;
            track.velocity = 0.0;
            d.insert_temp(id, track);
            return (track.value, false);
        }
        let next = rolling_odometer_value(
            track.value,
            &mut track.velocity,
            safe_target,
            dt,
            omega,
            false,
        );
        let eps = 0.001 * safe_target.abs().max(1.0);
        let settled = (safe_target - next).abs() <= eps && track.velocity.abs() <= SETTLE_EPS;
        track.value = if settled { safe_target } else { next };
        track.target = safe_target;
        if settled {
            track.velocity = 0.0;
        }
        track.settled = settled;
        d.insert_temp(id, track);
        (track.value, !settled)
    });
    if busy {
        ctx.request_repaint();
    }
    (value, busy)
}

/// Smoothstep easing on `[0, 1]` used for continuous popover and handoff transitions.
#[inline]
pub fn smooth_ease(t: f32) -> f32 {
    let x = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    x * x * (3.0 - 2.0 * x)
}

/// Returns `(outgoing_alpha, incoming_alpha)` summing strictly to `1.0` for all `progress`.
/// Guards against the `crossfade-dip` failure shape (`[0.95, 1.05]`).
#[inline]
pub fn crossfade_opacities(progress: f32) -> (f32, f32) {
    let incoming = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let outgoing = 1.0 - incoming;
    (outgoing, incoming)
}

/// Returns `(skeleton_alpha, content_alpha)` summing strictly to `1.0` for shimmer handoff.
#[inline]
pub fn skeleton_handoff_opacities(loaded: bool, progress: f32) -> (f32, f32) {
    if !loaded {
        return (1.0, 0.0);
    }
    crossfade_opacities(progress)
}

/// Paints a skeleton placeholder strip (static muted fill under `reduced_motion`).
/// Callers drive `phase` only while loading and stop requesting repaints once loaded settles.
pub fn draw_skeleton_shimmer(
    painter: &Painter,
    rect: Rect,
    phase: f32,
    tokens: &ResolvedStyleTokens,
    radius: f32,
    reduced_motion: bool,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let cr = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    let base = Color32::from_rgba_unmultiplied(
        tokens.border.r(),
        tokens.border.g(),
        tokens.border.b(),
        52,
    );
    painter.rect_filled(rect, cr, base);
    if reduced_motion {
        return;
    }
    let p = if phase.is_finite() {
        phase.rem_euclid(1.0)
    } else {
        0.0
    };
    let band_w = (rect.width() * 0.35).max(16.0);
    let travel = rect.width() + band_w;
    let cx = rect.left() - band_w * 0.5 + travel * p;
    let band = Rect::from_min_max(
        Pos2::new((cx - band_w * 0.5).max(rect.left()), rect.top()),
        Pos2::new((cx + band_w * 0.5).min(rect.right()), rect.bottom()),
    );
    if band.width() > 0.5 {
        let sheen = Color32::from_rgba_unmultiplied(
            tokens.specular.r(),
            tokens.specular.g(),
            tokens.specular.b(),
            48,
        );
        painter.rect_filled(band, cr, sheen);
    }
}

/// Origin-aware popover transition (`0.95 -> 1.0` scale, shorter exit than enter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopoverTransition {
    pub open: bool,
    pub progress: f32,
    pub start_scale: f32,
    pub enter_secs: f32,
    pub exit_secs: f32,
}

impl PopoverTransition {
    pub fn from_profile(profile: &MotionProfile, initially_open: bool) -> Self {
        let enter_secs = (profile.popover_enter_ms / 1000.0).max(0.05);
        let exit_secs = (profile.popover_exit_ms / 1000.0).clamp(0.04, enter_secs);
        Self {
            open: initially_open,
            progress: if initially_open { 1.0 } else { 0.0 },
            start_scale: profile.popover_start_scale.clamp(0.9, 1.0),
            enter_secs,
            exit_secs,
        }
    }

    /// Advances the popover toward `open`. Returns `true` while animating.
    pub fn step(&mut self, open: bool, dt: f32, reduced_motion: bool) -> bool {
        self.open = open;
        if reduced_motion {
            self.progress = if open { 1.0 } else { 0.0 };
            return false;
        }
        let step_dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if open {
            self.progress = (self.progress + step_dt / self.enter_secs).min(1.0);
            self.progress < 1.0
        } else {
            self.progress = (self.progress - step_dt / self.exit_secs).max(0.0);
            self.progress > 0.0
        }
    }

    #[inline]
    pub fn scale(&self) -> f32 {
        let e = smooth_ease(self.progress);
        self.start_scale + (1.0 - self.start_scale) * e
    }

    #[inline]
    pub fn opacity(&self) -> f32 {
        smooth_ease(self.progress)
    }

    #[inline]
    pub fn is_visible(&self) -> bool {
        self.progress > 0.0
    }

    /// Scales only the inner content rect around `origin` (keeping outer hover hit-box stable).
    pub fn inner_rect(&self, outer: Rect, origin: Pos2) -> Rect {
        let s = self.scale();
        let min = origin + (outer.min - origin) * s;
        let max = origin + (outer.max - origin) * s;
        Rect::from_min_max(min, max)
    }
}

/// Button-to-progress morph state for actions like `Run All Suites`, `Rescan`, and `Update`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonProgressMorph {
    /// `0.0` = idle button, `1.0` = full progress bar.
    pub morph: f32,
    pub velocity: f32,
    pub fraction: f32,
    pub running: bool,
    pub complete: bool,
}

impl Default for ButtonProgressMorph {
    fn default() -> Self {
        Self {
            morph: 0.0,
            velocity: 0.0,
            fraction: 0.0,
            running: false,
            complete: false,
        }
    }
}

impl ButtonProgressMorph {
    /// Steps the button morph transition. Returns `true` while morphing.
    pub fn step(
        &mut self,
        running: bool,
        fraction: f32,
        omega: f32,
        dt: f32,
        reduced_motion: bool,
    ) -> bool {
        self.running = running;
        self.fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.complete = !running && self.fraction >= 1.0;
        let target = if running { 1.0 } else { 0.0 };
        let next = critically_damped_step(
            self.morph,
            &mut self.velocity,
            target,
            dt,
            omega,
            reduced_motion,
        );
        if (next - target).abs() <= SETTLE_EPS && self.velocity.abs() <= SETTLE_EPS {
            self.morph = target;
            self.velocity = 0.0;
            false
        } else {
            self.morph = next;
            true
        }
    }
}

/// Single toast notification entry.
#[derive(Debug, Clone, PartialEq)]
pub struct ToastItem {
    pub id: u64,
    pub message: String,
    pub age_secs: f32,
    pub ttl_secs: f32,
    pub exit_progress: f32,
}

impl ToastItem {
    pub fn new(id: u64, message: impl Into<String>, ttl_secs: f32) -> Self {
        Self {
            id,
            message: message.into(),
            age_secs: 0.0,
            ttl_secs: ttl_secs.max(0.2),
            exit_progress: 0.0,
        }
    }

    #[inline]
    pub fn expired(&self) -> bool {
        self.age_secs >= self.ttl_secs && self.exit_progress >= 1.0
    }
}

/// Compressed toast pile expanding smoothly on hover with bounded exit cleanup (`orphan-linger`).
#[derive(Debug, Clone, Default)]
pub struct ToastStack {
    pub items: Vec<ToastItem>,
    pub expand_track: SpringTrack,
    next_id: u64,
}

impl ToastStack {
    pub const fn new() -> Self {
        Self {
            items: Vec::new(),
            expand_track: SpringTrack::settled_at(0.0),
            next_id: 1,
        }
    }

    pub fn push(&mut self, message: impl Into<String>, ttl_secs: f32) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.items.push(ToastItem::new(id, message, ttl_secs));
        id
    }

    /// Advances toast lifetimes, drains expired entries completely, and returns `true` while busy.
    pub fn step(
        &mut self,
        hovered: bool,
        exit_secs: f32,
        omega: f32,
        dt: f32,
        reduced_motion: bool,
    ) -> bool {
        let safe_dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let safe_exit = exit_secs.max(0.05);
        for item in &mut self.items {
            item.age_secs += safe_dt;
            if item.age_secs >= item.ttl_secs {
                if reduced_motion {
                    item.exit_progress = 1.0;
                } else {
                    item.exit_progress = (item.exit_progress + safe_dt / safe_exit).min(1.0);
                }
            }
        }
        self.items.retain(|item| !item.expired());
        let target_expand = if hovered && self.items.len() > 1 {
            1.0
        } else {
            0.0
        };
        let expand_busy = self
            .expand_track
            .step(target_expand, omega, safe_dt, reduced_motion);
        expand_busy || !self.items.is_empty()
    }

    /// Computes stacked rects anchored at bottom-right (`anchor`). Compressed when idle, fanned on hover.
    pub fn layout_rects(&self, anchor: Pos2, card_size: Vec2, gap: f32) -> Vec<Rect> {
        let e = self.expand_track.value.clamp(0.0, 1.0);
        let n = self.items.len();
        let mut rects = Vec::with_capacity(n);
        for (i, item) in self.items.iter().enumerate() {
            let from_front = (n - 1 - i) as f32;
            let collapsed_dy = from_front.min(3.0) * 6.0;
            let expanded_dy = from_front * (card_size.y + gap);
            let dy = collapsed_dy + (expanded_dy - collapsed_dy) * e;
            let width_scale = 1.0 - (1.0 - e) * (from_front.min(3.0) * 0.04);
            let w = card_size.x * width_scale;
            let exit_shift = smooth_ease(item.exit_progress) * 18.0;
            let top_left = Pos2::new(anchor.x - w + exit_shift, anchor.y - card_size.y - dy);
            rects.push(Rect::from_min_size(top_left, Vec2::new(w, card_size.y)));
        }
        rects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::Destination;

    #[test]
    fn salted_motion_ids_isolate_styles_and_views() {
        let base = egui::Id::unique("tab_pill");
        let a = salted_view_motion_id(
            base,
            UiStyle::MacOs27,
            GuiView::Dest(Destination::Summary),
            "x",
        );
        let b = salted_view_motion_id(
            base,
            UiStyle::Windows11,
            GuiView::Dest(Destination::Summary),
            "x",
        );
        let c = salted_view_motion_id(
            base,
            UiStyle::MacOs27,
            GuiView::Dest(Destination::Processes),
            "x",
        );
        let d = salted_view_motion_id(
            base,
            UiStyle::MacOs27,
            GuiView::Dest(Destination::Summary),
            "y",
        );
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        assert_eq!(
            a,
            salted_view_motion_id(
                base,
                UiStyle::MacOs27,
                GuiView::Dest(Destination::Summary),
                "x"
            )
        );
    }

    /// Failure shape 1: `entrance-replay` (mounting or redrawing settled view never replays from 0).
    #[test]
    fn motion_qa_no_entrance_replay_on_mount_or_style_switch() {
        let ctx = egui::Context::default();
        let base = egui::Id::unique("nav_pill");
        let id_a = salted_view_motion_id(
            base,
            UiStyle::MacOs27,
            GuiView::Dest(Destination::Summary),
            "pill",
        );
        let id_b = salted_view_motion_id(
            base,
            UiStyle::SteamOs,
            GuiView::Dest(Destination::Summary),
            "pill",
        );

        // First mount seeds directly at target (no 0 -> target replay).
        let (val, busy) = step_spring_track(&ctx, id_a, 3.0, 20.0, 0.016, false);
        assert_eq!(val, 3.0);
        assert!(!busy);

        // Animate id_a toward 5.0 partially so it carries non-zero velocity.
        let (mid, mid_busy) = step_spring_track(&ctx, id_a, 5.0, 12.0, 0.032, false);
        assert!(mid > 3.0 && mid < 5.0 && mid_busy);

        // Switching to id_b (new style) must NOT inherit id_a's position or velocity.
        let (val_b, busy_b) = step_spring_track(&ctx, id_b, 2.0, 12.0, 0.016, false);
        assert_eq!(val_b, 2.0);
        assert!(!busy_b);

        // Repeatedly stepping an already-settled track never resets or replays.
        for _ in 0..10 {
            let (v, b) = step_spring_track(&ctx, id_b, 2.0, 12.0, 0.016, false);
            assert_eq!(v, 2.0);
            assert!(!b);
        }
    }

    /// Failure shape 2: `crossfade-dip` (combined opacity stays strictly within `[0.95, 1.05]`).
    #[test]
    fn motion_qa_no_crossfade_dip() {
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let (out_a, in_a) = crossfade_opacities(t);
            let sum = out_a + in_a;
            assert!(
                (CROSSFADE_SUM_MIN..=CROSSFADE_SUM_MAX).contains(&sum),
                "crossfade dip at t={t}: {sum}"
            );
            let (skel_a, content_a) = skeleton_handoff_opacities(true, t);
            let h_sum = skel_a + content_a;
            assert!(
                (CROSSFADE_SUM_MIN..=CROSSFADE_SUM_MAX).contains(&h_sum),
                "skeleton handoff dip at t={t}: {h_sum}"
            );
        }
        assert_eq!(skeleton_handoff_opacities(false, 0.5), (1.0, 0.0));
    }

    /// Failure shape 3: `orphan-linger` (closed popovers and expired toasts drain completely to zero).
    #[test]
    fn motion_qa_no_orphan_linger() {
        let profile = UiStyle::NexusModern.manifest().motion_profile;
        let mut pop = PopoverTransition::from_profile(&profile, true);
        let mut frames = 0;
        while pop.step(false, 0.016, false) {
            frames += 1;
            assert!(frames < 60, "popover lingered past exit budget");
        }
        assert_eq!(pop.progress, 0.0);
        assert!(!pop.is_visible());

        let mut stack = ToastStack::new();
        stack.push("Scan complete", 0.4);
        stack.push("Snapshot saved", 0.6);
        let mut t_frames = 0;
        while stack.step(false, 0.16, 18.0, 0.016, false) {
            t_frames += 1;
            assert!(t_frames < 120, "toast lingered past TTL + exit budget");
        }
        assert!(stack.items.is_empty());
        assert_eq!(stack.expand_track.value, 0.0);
    }

    /// Failure shape 4: `end-paint-swap` (final settle frame has no discontinuous visual swap).
    #[test]
    fn motion_qa_no_end_paint_swap() {
        let mut track = SpringTrack::settled_at(0.0);
        let mut prev = track.value;
        while track.step(1.0, 18.0, 0.016, false) {
            let delta = (track.value - prev).abs();
            assert!(delta < 0.25, "large mid/end step jump: {delta}");
            prev = track.value;
        }
        // Final snap delta from previous frame to exact target must remain tiny.
        assert!((track.value - prev).abs() <= SETTLE_EPS * 5.0);
        assert_eq!(track.value, 1.0);

        let profile = UiStyle::MacOs27.manifest().motion_profile;
        let mut pop = PopoverTransition::from_profile(&profile, false);
        let mut prev_s = pop.scale();
        while pop.step(true, 0.016, false) {
            let s = pop.scale();
            assert!((s - prev_s).abs() < 0.02, "popover scale swap jump");
            prev_s = s;
        }
        assert!((pop.scale() - 1.0).abs() < 1e-6);
        assert!((pop.scale() - prev_s).abs() < 0.01);
    }

    /// Failure shape 5: `start-jump` / `end-jump` (continuous start/end, popover starts at 0.95).
    #[test]
    fn motion_qa_no_start_jump_or_end_jump() {
        let profile = UiStyle::MacOs27.manifest().motion_profile;
        let mut pop = PopoverTransition::from_profile(&profile, false);
        assert!((pop.scale() - 0.95).abs() < 1e-6, "must never start from 0");
        assert!(
            pop.exit_secs < pop.enter_secs,
            "exit must be faster than enter"
        );

        let s0 = pop.scale();
        let _ = pop.step(true, 0.016, false);
        let s1 = pop.scale();
        assert!((s1 - s0).abs() < 0.01, "start jump detected: {s0} -> {s1}");

        // Hover hit-box stability: inner_rect scales around origin without exceeding outer.
        let outer = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(220.0, 140.0));
        let inner = pop.inner_rect(outer, outer.right_top());
        assert!(inner.width() < outer.width() && inner.width() > outer.width() * 0.94);

        // Button-to-progress morph never jumps or overshoots.
        let mut morph = ButtonProgressMorph::default();
        let mut prev_m = morph.morph;
        for _ in 0..80 {
            let _ = morph.step(true, 0.5, 18.0, 0.016, false);
            assert!(morph.morph >= prev_m - 1e-6 && morph.morph <= 1.0);
            prev_m = morph.morph;
        }
        assert_eq!(morph.morph, 1.0);
    }

    #[test]
    fn reduced_motion_snaps_immediately_and_zero_idle_repaints() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("rm_test");
        let run_frame = |target: f32, reduced: bool| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let (v, busy) = step_spring_track(ui.ctx(), id, target, 16.0, 0.016, reduced);
                assert_eq!(v, target);
                assert!(!busy);
                let (o, ob) = step_odometer(ui.ctx(), id.with("odo"), 99.0, 14.0, 0.016, reduced);
                assert_eq!(o, 99.0);
                assert!(!ob);
            });
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .expect("root viewport")
                .repaint_delay
        };
        // Warm up egui's initial layout pass, then verify settled and reduced-motion frames stay idle.
        let _ = run_frame(1.0, false);
        let _ = run_frame(1.0, false);
        let idle_delay = run_frame(5.0, true);
        assert!(
            idle_delay.as_secs_f32() > 1.0,
            "settled motion must not schedule immediate repaint (delay={idle_delay:?})"
        );
        let settled_delay = run_frame(5.0, false);
        assert!(
            settled_delay.as_secs_f32() > 1.0,
            "already-settled spring must remain 0 Hz idle (delay={settled_delay:?})"
        );
    }
}
