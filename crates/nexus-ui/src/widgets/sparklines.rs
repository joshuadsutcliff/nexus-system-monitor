#![forbid(unsafe_code)]

use crate::faces::{AgeToXMapper, CompressedHistoryGraph};
use crate::theme::spacing::{TEXT_CAPTION, TEXT_SECTION};
use crate::widgets::cards::{chart_bar_canvas_bg, chart_bar_grid, hig_blue, kde_scheme_of, rgb8};
use crate::widgets::format::format_chart_value;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct ProcessSparklineHistory {
    pub cpu: VecDeque<f32>,
    pub mem_mib: VecDeque<f32>,
}

impl ProcessSparklineHistory {
    pub fn push(&mut self, cpu_pct: f64, mem_mib: f64) {
        use crate::process_details::{HISTORY_SAMPLES, push_bounded_f32};
        push_bounded_f32(&mut self.cpu, cpu_pct, HISTORY_SAMPLES);
        push_bounded_f32(&mut self.mem_mib, mem_mib, HISTORY_SAMPLES);
    }
}

/// Scalar sample type supported by sparkline renderers (`f32` and `f64`).
pub trait SparklineScalar: Copy {
    fn as_f64(self) -> f64;
}

impl SparklineScalar for f32 {
    #[inline]
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl SparklineScalar for f64 {
    #[inline]
    fn as_f64(self) -> f64 {
        self
    }
}

/// History line in chart colours: View background for the track, the focus colour for the line.
/// Under a KDE scheme these are the scheme roles. `scale_100` pins the top to 100.
pub fn draw_history_line<T: SparklineScalar>(
    ui: &mut egui::Ui,
    values: &VecDeque<T>,
    size: Vec2,
    scale_100: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(3), chart_bar_canvas_bg(ui));
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, chart_bar_grid(ui)),
    );
    if values.len() >= 2 {
        let y_max = if scale_100 {
            100.0
        } else {
            values.iter().map(|v| v.as_f64()).fold(1.0_f64, f64::max)
        };
        let n = values.len();
        let pts: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let nx = (i as f32) / ((n - 1) as f32);
                let ny = (v.as_f64() / y_max).clamp(0.0, 1.0) as f32;
                Pos2::new(
                    rect.min.x + nx * rect.width(),
                    rect.max.y - ny * rect.height(),
                )
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.4, hig_blue(ui))));
    }
    resp
}

/// Compact Crystal Glass sparkline for `VecDeque<f32>` history buffers.
pub fn draw_mini_sparkline_f32(
    ui: &mut egui::Ui,
    values: &VecDeque<f32>,
    size: Vec2,
    scale_100: bool,
    color: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let track = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 12)
    };
    painter.rect_filled(rect, CornerRadius::same(4), track);
    if values.len() >= 2 {
        let y_max = if scale_100 {
            100.0_f32
        } else {
            values
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(1.0_f32, f32::max)
                .max(1e-3)
        };
        let n = values.len();
        let pts: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let nx = (i as f32) / ((n - 1) as f32);
                let val = if v.is_finite() { v.max(0.0) } else { 0.0 };
                let ny = (val / y_max).clamp(0.0, 1.0);
                Pos2::new(
                    rect.min.x + nx * rect.width(),
                    rect.max.y - 1.5 - ny * (rect.height() - 3.0),
                )
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
    }
    resp
}

pub fn draw_inline_sparkline<T: SparklineScalar>(
    ui: &mut egui::Ui,
    values: &VecDeque<T>,
    scale_100: bool,
    label: &str,
    accent: Color32,
) {
    draw_inline_sparkline_w(ui, 62.0, values, scale_100, label, accent);
}

pub fn draw_inline_sparkline_w<T: SparklineScalar>(
    ui: &mut egui::Ui,
    spark_w: f32,
    values: &VecDeque<T>,
    scale_100: bool,
    label: &str,
    accent: Color32,
) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(spark_w, 14.0), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        let track = if ui.visuals().dark_mode {
            Color32::from_rgb(12, 16, 24)
        } else {
            Color32::from_rgb(232, 236, 242)
        };
        painter.rect_filled(rect, CornerRadius::same(3), track);
        if values.len() >= 2 {
            let y_max = if scale_100 {
                100.0
            } else {
                values
                    .iter()
                    .map(|v| v.as_f64())
                    .fold(1.0_f64, f64::max)
                    .max(1.0)
            };
            let n = values.len();
            let mut pts = Vec::with_capacity(n);
            for (i, &v) in values.iter().enumerate() {
                let nx = (i as f32) / ((n - 1) as f32);
                let ny = (v.as_f64() / y_max).clamp(0.0, 1.0) as f32;
                pts.push(Pos2::new(
                    rect.min.x + nx * rect.width(),
                    rect.max.y - ny * rect.height(),
                ));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(1.4, accent)));
        }
        ui.label(label);
    });
}

/// egui temp-data key holding the scroll repaint interval chosen by the event loop.
pub(crate) const SCROLL_REPAINT_INTERVAL_ID: &str = "nexus_scroll_repaint_interval";
/// egui temp-data key holding whether opt-in 60 Hz smooth graph scrolling is enabled.
pub(crate) const SMOOTH_GRAPH_SCROLLING_ID: &str = "nexus_smooth_graph_scrolling";
/// Segments narrower than this many pixels are drawn straight instead of as Bezier curves.
const BEZIER_MIN_SEGMENT_PX: f32 = 4.0;
/// Graphs shorter than this skip the bloom halo (it is not visible at that size).
const BLOOM_MIN_GRAPH_HEIGHT: f32 = 40.0;

thread_local! {
    /// Reused per-frame buffer for raw (pre-decimation) curve points.
    static SCRATCH_POINTS: std::cell::RefCell<Vec<Pos2>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Repaint interval for smooth graph scrolling. `visual_frame_rate` is the gaming-mode
/// throttle setting (0 = no animation; callers idle in that case). Values are clamped to
/// 15..=144 fps; an unfocused window scrolls at half rate.
pub fn scroll_repaint_interval(visual_frame_rate: u32, focused: bool) -> Duration {
    let fps = if visual_frame_rate == 0 {
        60
    } else {
        visual_frame_rate
    }
    .clamp(15, 144);
    let fps = if focused { fps } else { (fps / 2).max(15) };
    Duration::from_secs_f64(1.0 / f64::from(fps))
}

/// Returns the repaint interval for smooth graph scrolling, or `None` when disabled
/// or when gaming-mode throttling pauses visual frame rate (`visual_frame_rate == 0`).
pub fn smooth_scroll_repaint_interval(
    enabled: bool,
    visual_frame_rate: u32,
    focused: bool,
) -> Option<Duration> {
    if !enabled || visual_frame_rate == 0 {
        return None;
    }
    Some(scroll_repaint_interval(visual_frame_rate, focused))
}

/// Bezier substeps for a segment `width_px` wide: about one per 4 px, between 2 and 8.
fn bezier_steps_for_width(width_px: f32) -> usize {
    ((width_px / BEZIER_MIN_SEGMENT_PX).ceil() as usize).clamp(2, 8)
}

/// Min/max decimation per 1-px column: for each run of points that fall into the same
/// pixel column, keeps only the lowest and highest point (in x order), so peaks survive.
/// The first and last input points are always kept. Output size <= 2 * columns + 2.
/// Input must be sorted by x (non-decreasing).
fn decimate_min_max_per_column(input: &[Pos2], out: &mut Vec<Pos2>) {
    out.clear();
    if input.len() <= 2 {
        out.extend_from_slice(input);
        return;
    }
    let last_idx = input.len() - 1;
    out.push(input[0]);
    let mut i = 1;
    while i < last_idx {
        let col = input[i].x.floor();
        let (mut lo, mut hi) = (i, i);
        let mut j = i + 1;
        while j < last_idx && input[j].x.floor() == col {
            if input[j].y < input[lo].y {
                lo = j;
            }
            if input[j].y > input[hi].y {
                hi = j;
            }
            j += 1;
        }
        let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        out.push(input[a]);
        if b != a {
            out.push(input[b]);
        }
        i = j;
    }
    out.push(input[last_idx]);
}

/// Per-graph scroll clock state: maps the egui frame clock onto the sample clock domain.
#[derive(Clone, Copy)]
struct ScrollClock {
    last_newest: f64,
    offset: f64,
    target_offset: f64,
    last_frame: f64,
    last_now: f64,
}

/// Returns the "now" timestamp (in sample-clock seconds) for this frame and whether the
/// graph is still scrolling. When `smooth_scrolling` is false, snaps directly to
/// `newest_t` with `scrolling = false` so graphs redraw only on snapshots and user input.
/// When `smooth_scrolling` is true, the offset between the frame clock and the sample
/// clock is re-anchored when a sample lands and slewed smoothly, so arrivals cause no
/// jump; `now` never moves backwards, and extrapolation stops `2 x interval` (min 3 s)
/// past the newest sample so a paused feed freezes instead of scrolling away.
fn scroll_clock_now(
    key: usize,
    newest_t: f64,
    frame_time: f64,
    interval: f64,
    smooth_scrolling: bool,
) -> (f64, bool) {
    thread_local! {
        static CLOCKS: std::cell::RefCell<std::collections::HashMap<usize, ScrollClock>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    if !newest_t.is_finite() || newest_t <= 0.0 {
        return (newest_t, false);
    }
    CLOCKS.with(|c| {
        let mut map = c.borrow_mut();
        if map.len() > 256 {
            map.clear();
        }
        let fresh = newest_t - frame_time;
        let st = map.entry(key).or_insert(ScrollClock {
            last_newest: newest_t,
            offset: fresh,
            target_offset: fresh,
            last_frame: frame_time,
            last_now: newest_t,
        });
        if !smooth_scrolling {
            st.last_newest = newest_t;
            st.offset = fresh;
            st.target_offset = fresh;
            st.last_frame = frame_time;
            st.last_now = newest_t;
            return (newest_t, false);
        }
        if newest_t != st.last_newest {
            st.target_offset = fresh;
            if (fresh - st.offset).abs() > interval.max(1.0) * 1.5 || newest_t < st.last_newest {
                // Discontinuity (first sample after a gap, reset, clock change): snap.
                st.offset = fresh;
                st.last_now = newest_t;
            }
            st.last_newest = newest_t;
        }
        let dt = (frame_time - st.last_frame).clamp(0.0, 0.25);
        st.last_frame = frame_time;
        st.offset += (st.target_offset - st.offset) * (1.0 - (-dt / 0.35).exp());
        let cap = newest_t + (interval * 2.0).max(3.0);
        let now = (frame_time + st.offset).max(st.last_now).min(cap);
        st.last_now = now;
        (now, (cap - now) > 1e-4)
    })
}

/// Renders one or more `CompressedHistoryGraph` series using actual cubic Bezier control points,
/// gradient `egui::epaint::Mesh` area fills, optional phosphor bloom stroke, optional top legend,
/// 4-band non-linear time compression, and combined multi-series hover scrub tooltip.
#[allow(clippy::too_many_arguments)]
pub fn draw_multi_series_history_canvas(
    ui: &mut egui::Ui,
    title: &str,
    series: &[(&str, Color32, &CompressedHistoryGraph)],
    accent: Color32,
    height: f32,
    show_legend: bool,
    fill_opacity: u8,
    grid_lines: bool,
    smooth_curves: bool,
    visual_bloom: bool,
    bloom_level: u32,
    range_auto_y: bool,
    range_from: f64,
    range_to: f64,
    unit: &str,
) {
    if series.is_empty() {
        draw_multi_series_history_canvas_with_units(
            ui,
            title,
            &[],
            accent,
            height,
            show_legend,
            fill_opacity,
            grid_lines,
            smooth_curves,
            visual_bloom,
            bloom_level,
            range_auto_y,
            range_from,
            range_to,
            unit,
        );
        return;
    }
    if series.len() <= 8 {
        let placeholder = ("", Color32::TRANSPARENT, "", series[0].2);
        let mut buf = [placeholder; 8];
        for (dst, &(lbl, col, graph)) in buf.iter_mut().zip(series.iter()) {
            *dst = (lbl, col, unit, graph);
        }
        draw_multi_series_history_canvas_with_units(
            ui,
            title,
            &buf[..series.len()],
            accent,
            height,
            show_legend,
            fill_opacity,
            grid_lines,
            smooth_curves,
            visual_bloom,
            bloom_level,
            range_auto_y,
            range_from,
            range_to,
            unit,
        );
        return;
    }
    let with_units: Vec<(&str, Color32, &str, &CompressedHistoryGraph)> = series
        .iter()
        .map(|&(lbl, col, graph)| (lbl, col, unit, graph))
        .collect();
    draw_multi_series_history_canvas_with_units(
        ui,
        title,
        &with_units,
        accent,
        height,
        show_legend,
        fill_opacity,
        grid_lines,
        smooth_curves,
        visual_bloom,
        bloom_level,
        range_auto_y,
        range_from,
        range_to,
        unit,
    );
}

/// Renders one or more `CompressedHistoryGraph` series where each series specifies its own
/// legend/tooltip unit while `y_axis_unit` labels the shared Y-axis bounds.
#[allow(clippy::too_many_arguments)]
pub fn draw_multi_series_history_canvas_with_units(
    ui: &mut egui::Ui,
    title: &str,
    series: &[(&str, Color32, &str, &CompressedHistoryGraph)],
    _accent: Color32,
    height: f32,
    show_legend: bool,
    fill_opacity: u8,
    grid_lines: bool,
    smooth_curves: bool,
    visual_bloom: bool,
    bloom_level: u32,
    range_auto_y: bool,
    range_from: f64,
    range_to: f64,
    y_axis_unit: &str,
) {
    if !title.is_empty() {
        ui.label(
            RichText::new(title)
                .font(FontId::proportional(TEXT_SECTION))
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
    }
    if !series.is_empty() && (show_legend || height >= 80.0) {
        // One row of chips that fits the tile width; the series that do not fit (or past
        // LEGEND_MAX) go into a "+N" label that lists them on hover. A first chip wider than
        // the tile truncates. A long legend never runs past the tile edge.
        const LEGEND_MAX: usize = 6;
        let font = FontId::proportional(TEXT_CAPTION);
        let text_col = ui.visuals().text_color();
        let gap = ui.spacing().item_spacing.x;
        let avail = ui.available_width();
        // Stats are computed once per snapshot mutation and cached in `CompressedHistoryGraph`.
        let chip_text = |&(lbl, _col, s_unit, graph): &(
            &str,
            Color32,
            &str,
            &CompressedHistoryGraph,
        )|
         -> String {
            let name = if lbl.is_empty() { "Current" } else { lbl };
            if let Some((cur, avg, peak)) = graph.stats() {
                format!(
                    "{name}: {} (Avg {} · Peak {})",
                    format_chart_value(cur, s_unit, 1),
                    format_chart_value(avg, s_unit, 1),
                    format_chart_value(peak, s_unit, 1),
                )
            } else {
                format!("{name}: No data")
            }
        };
        // Chip width: text + dot (8) + inner gap + margins (2 x 8) + stroke (2).
        let chip_w = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), text_col)
                .size()
                .x
                + 8.0
                + gap
                + 18.0
        };
        let more_w = 36.0;
        let mut shown_chips: Vec<(String, Color32)> = Vec::new();
        let mut used = 0.0_f32;
        for (i, item) in series.iter().enumerate().take(LEGEND_MAX) {
            let text = chip_text(item);
            let w = chip_w(&text) + if i > 0 { gap } else { 0.0 };
            let reserve = if i + 1 < series.len() { more_w } else { 0.0 };
            if i > 0 && used + w + reserve > avail {
                break;
            }
            used += w;
            shown_chips.push((text, item.1));
        }
        let shown = shown_chips.len();
        let chip_max_w = (avail - 30.0 - if series.len() > 1 { more_w } else { 0.0 }).max(40.0);
        ui.horizontal(|ui| {
            for (text, col) in &shown_chips {
                let col = *col;
                let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 28);
                let border = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 96);
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Width is set before the dot is allocated so the truncating
                            // label starts after the dot instead of under it.
                            ui.set_max_width(chip_max_w);
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_r.center(), 3.6, col);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(text.as_str())
                                        .font(font.clone())
                                        .color(text_col),
                                )
                                .truncate(),
                            );
                        });
                    });
            }
            let more = series.len().saturating_sub(shown);
            if more > 0 {
                ui.label(
                    RichText::new(format!("+{more}"))
                        .font(font.clone())
                        .color(ui.visuals().weak_text_color()),
                )
                .on_hover_ui(|ui| {
                    for item in &series[shown..] {
                        ui.label(chip_text(item));
                    }
                });
            }
        });
        ui.add_space(4.0);
    }

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(120.0), height),
        egui::Sense::hover(),
    );
    let top_pad = if height >= 72.0 { 14.0 } else { 4.0 };
    let bot_pad = if height >= 72.0 { 14.0 } else { 4.0 };
    let plot_rect = Rect::from_min_max(
        Pos2::new(rect.min.x + 2.0, rect.min.y + top_pad),
        Pos2::new(
            (rect.max.x - 2.0).max(rect.min.x + 12.0),
            (rect.max.y - bot_pad).max(rect.min.y + top_pad + 8.0),
        ),
    );
    let painter = ui.painter_at(rect);
    let dark = ui.visuals().dark_mode;
    let kde = kde_scheme_of(ui.ctx());
    let canvas_bg = kde
        .map(|s| rgb8(s.view.background_normal))
        .unwrap_or(if dark {
            Color32::from_rgb(10, 14, 20)
        } else {
            Color32::from_rgb(244, 247, 252)
        });
    let canvas_border = kde.map(|s| rgb8(s.separator(0.2))).unwrap_or(if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
    } else {
        Color32::from_rgba_unmultiplied(15, 23, 42, 26)
    });
    let grid_col = kde.map(|s| rgb8(s.separator(0.2))).unwrap_or(if dark {
        Color32::from_rgba_unmultiplied(148, 163, 184, 30)
    } else {
        Color32::from_rgba_unmultiplied(100, 116, 139, 36)
    });
    painter.rect_filled(rect, CornerRadius::same(6), canvas_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, canvas_border),
        StrokeKind::Inside,
    );

    if grid_lines {
        let grid_stroke = Stroke::new(1.0, grid_col);
        for band in 1..4 {
            let frac = band as f32 * 0.25;
            let x = plot_rect.min.x + plot_rect.width() * frac;
            painter.line_segment(
                [Pos2::new(x, plot_rect.min.y), Pos2::new(x, plot_rect.max.y)],
                grid_stroke,
            );
            let y = plot_rect.min.y + plot_rect.height() * frac;
            painter.line_segment(
                [Pos2::new(plot_rect.min.x, y), Pos2::new(plot_rect.max.x, y)],
                grid_stroke,
            );
        }
    }

    let newest_t = series
        .iter()
        .filter_map(|(_, _, _, g)| g.samples.back().map(|s| s.sampled_at_sec))
        .fold(0.0_f64, f64::max);
    let oldest_t = series
        .iter()
        .filter_map(|(_, _, _, g)| g.samples.front().map(|s| s.sampled_at_sec))
        .fold(newest_t, f64::min);
    // Smooth time-based scrolling: when opt-in `SMOOTH_GRAPH_SCROLLING_ID` is enabled, x comes
    // from age relative to the frame clock so the curve slides every frame instead of stepping
    // per sample. Off by default to keep idle CPU near zero.
    let smooth_scrolling = ui.ctx().data(|d| {
        d.get_temp::<bool>(egui::Id::unique(SMOOTH_GRAPH_SCROLLING_ID))
            .unwrap_or(false)
    });
    let frame_time = ui.input(|i| i.time);
    let key = series
        .first()
        .map_or(0, |(_, _, _, g)| std::ptr::from_ref(*g) as usize);
    let sample_interval = series
        .first()
        .and_then(|(_, _, _, g)| {
            let n = g.samples.len();
            (n >= 2).then(|| g.samples[n - 1].sampled_at_sec - g.samples[n - 2].sampled_at_sec)
        })
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(1.0);
    let (now_t, scrolling) =
        scroll_clock_now(key, newest_t, frame_time, sample_interval, smooth_scrolling);
    let window_sec = (now_t - oldest_t).max(1.0);
    let age_mapper = AgeToXMapper::new(window_sec, 15.0);

    let all_percent = y_axis_unit == "%"
        && !series.is_empty()
        && series.iter().all(|(_, _, s_unit, _)| *s_unit == "%");
    let (y_floor, y_ceiling) = if !range_auto_y && range_to > range_from {
        (range_from, range_to)
    } else if all_percent {
        let max_sample_val = series
            .iter()
            .filter_map(|(_, _, _, g)| g.stats().map(|(_, _, peak)| peak))
            .fold(100.0_f64, f64::max);
        let ceil = if max_sample_val > 100.5 {
            (max_sample_val * 1.15).max(100.0)
        } else {
            100.0
        };
        (0.0, ceil)
    } else {
        let max_sample_val = series
            .iter()
            .filter_map(|(_, _, _, g)| g.stats().map(|(_, _, peak)| peak))
            .fold(1.0_f64, f64::max);
        let ceil = (max_sample_val * 1.20).max(1.0);
        (0.0, ceil)
    };
    let y_span = (y_ceiling - y_floor).max(1e-6);

    let map_pt = |t_sec: f64, val: f64| -> Pos2 {
        let age = (now_t - t_sec).max(0.0);
        let nx = age_mapper.map(age) as f32;
        let ny = ((val - y_floor) / y_span).clamp(0.0, 1.0) as f32;
        Pos2::new(
            plot_rect.min.x + nx * plot_rect.width(),
            plot_rect.max.y - ny * plot_rect.height(),
        )
    };

    for &(_, col, _, graph) in series {
        let subpaths = graph.curve_subpaths();
        let top_fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), fill_opacity);
        let bot_fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 4);
        let stroke = Stroke::new(1.8, col);
        let latest_val = graph.stats().map(|(cur, _, _)| cur);

        if subpaths.is_empty() || (newest_t - oldest_t) < 0.05 {
            if let Some(val) = latest_val {
                let ny = ((val - y_floor) / y_span).clamp(0.0, 1.0) as f32;
                let y = plot_rect.max.y - ny * plot_rect.height();
                let p0 = Pos2::new(plot_rect.min.x, y);
                let p1 = Pos2::new(plot_rect.max.x, y);
                let pts = vec![p0, p1];
                if fill_opacity > 0 {
                    let mut mesh = egui::Mesh::default();
                    mesh.colored_vertex(p0, top_fill);
                    mesh.colored_vertex(Pos2::new(p0.x, plot_rect.max.y), bot_fill);
                    mesh.colored_vertex(p1, top_fill);
                    mesh.colored_vertex(Pos2::new(p1.x, plot_rect.max.y), bot_fill);
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(1, 3, 2);
                    painter.add(egui::Shape::mesh(mesh));
                }
                if visual_bloom {
                    let bloom_w = 3.4 + (bloom_level.clamp(1, 11) as f32) * 0.25;
                    let bloom_c = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 46);
                    painter.add(egui::Shape::line(
                        pts.clone(),
                        Stroke::new(bloom_w, bloom_c),
                    ));
                }
                painter.add(egui::Shape::line(pts, stroke));
            }
            continue;
        }

        let mut latest_drawn_pt: Option<Pos2> = None;
        for segs in subpaths {
            let mut raw = SCRATCH_POINTS.with(|c| std::mem::take(&mut *c.borrow_mut()));
            raw.clear();
            let points = &mut raw;
            for (idx, seg) in segs.iter().enumerate() {
                let p0 = map_pt(seg.p0[0], seg.p0[1]);
                let p1 = map_pt(seg.p1[0], seg.p1[1]);
                let seg_w = (p1.x - p0.x).abs();
                if seg.is_straight || !smooth_curves || seg_w <= BEZIER_MIN_SEGMENT_PX {
                    if idx == 0 {
                        points.push(p0);
                    }
                    points.push(p1);
                } else {
                    let steps = bezier_steps_for_width(seg_w);
                    let start_k = usize::from(idx != 0);
                    for k in start_k..=steps {
                        let u = (k as f64) / (steps as f64);
                        let inv = 1.0 - u;
                        let w0 = inv * inv * inv;
                        let w1 = 3.0 * inv * inv * u;
                        let w2 = 3.0 * inv * u * u;
                        let w3 = u * u * u;
                        let tx = w0 * seg.p0[0] + w1 * seg.c1[0] + w2 * seg.c2[0] + w3 * seg.p1[0];
                        let vy = w0 * seg.p0[1] + w1 * seg.c1[1] + w2 * seg.c2[1] + w3 * seg.p1[1];
                        let mut pt = map_pt(tx, vy);
                        if let Some(prev) = points.last()
                            && pt.x < prev.x
                        {
                            pt.x = prev.x;
                        }
                        points.push(pt);
                    }
                }
            }
            let mut points: Vec<Pos2> =
                Vec::with_capacity(raw.len().min((plot_rect.width().max(1.0) as usize) * 2 + 4));
            decimate_min_max_per_column(&raw, &mut points);
            SCRATCH_POINTS.with(|c| *c.borrow_mut() = raw);
            if points.len() >= 2 {
                latest_drawn_pt = points.last().copied();
                if fill_opacity > 0 {
                    let mut mesh = egui::Mesh::default();
                    for p in &points {
                        mesh.colored_vertex(*p, top_fill);
                        mesh.colored_vertex(Pos2::new(p.x, plot_rect.max.y), bot_fill);
                    }
                    for i in 0..(points.len() - 1) {
                        let v = (i * 2) as u32;
                        mesh.add_triangle(v, v + 1, v + 2);
                        mesh.add_triangle(v + 1, v + 3, v + 2);
                    }
                    painter.add(egui::Shape::mesh(mesh));
                }

                if visual_bloom && plot_rect.height() >= BLOOM_MIN_GRAPH_HEIGHT {
                    // A wide soft halo hides sub-pixel detail: draw it from every other
                    // point (endpoints kept), halving its tessellation cost.
                    let bloom_w = 3.4 + (bloom_level.clamp(1, 11) as f32) * 0.25;
                    let bloom_c = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 46);
                    let mut half: Vec<Pos2> = points.iter().step_by(2).copied().collect();
                    if points.len().is_multiple_of(2)
                        && let Some(last) = points.last()
                    {
                        half.push(*last);
                    }
                    painter.add(egui::Shape::line(half, Stroke::new(bloom_w, bloom_c)));
                }
                painter.add(egui::Shape::line(points, stroke));
            }
        }
        if let Some(last_pt) = latest_drawn_pt {
            // Extend the last value to "now" (right edge) so the newest segment never leaves
            // a gap while the curve slides between samples.
            if last_pt.x < plot_rect.max.x - 0.5 {
                let edge = Pos2::new(plot_rect.max.x, last_pt.y);
                if fill_opacity > 0 {
                    let mut mesh = egui::Mesh::default();
                    mesh.colored_vertex(last_pt, top_fill);
                    mesh.colored_vertex(Pos2::new(last_pt.x, plot_rect.max.y), bot_fill);
                    mesh.colored_vertex(edge, top_fill);
                    mesh.colored_vertex(Pos2::new(edge.x, plot_rect.max.y), bot_fill);
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(1, 3, 2);
                    painter.add(egui::Shape::mesh(mesh));
                }
                painter.line_segment([last_pt, edge], stroke);
            }
        }
    }

    // Paint Y-axis labels AFTER series curves/fills inside the top/bottom padding bands so
    // `"0%"` never collides with plot lines.
    if height >= 72.0 {
        let axis_col = if dark {
            Color32::from_rgba_unmultiplied(214, 224, 238, 210)
        } else {
            Color32::from_rgba_unmultiplied(51, 65, 85, 220)
        };
        painter.text(
            rect.min + Vec2::new(6.0, 2.0),
            egui::Align2::LEFT_TOP,
            format_chart_value(y_ceiling, y_axis_unit, 0),
            FontId::proportional(TEXT_CAPTION),
            axis_col,
        );
        painter.text(
            Pos2::new(rect.min.x + 6.0, rect.max.y - 2.0),
            egui::Align2::LEFT_BOTTOM,
            format_chart_value(y_floor, y_axis_unit, 0),
            FontId::proportional(TEXT_CAPTION),
            axis_col,
        );
    }

    // Continuous repaint only when opt-in smooth scrolling is enabled, this graph is on
    // screen, and the clock is advancing. Hidden tabs never call this drawer;
    // minimized/occluded windows are idled by the loop.
    if smooth_scrolling && scrolling && ui.is_rect_visible(rect) {
        let interval = ui
            .ctx()
            .data(|d| d.get_temp::<Duration>(egui::Id::unique(SCROLL_REPAINT_INTERVAL_ID)))
            .unwrap_or_else(|| scroll_repaint_interval(60, true));
        ui.ctx().request_repaint_after(interval);
    }

    // Combined multi-series hover scrub crosshair + dots + tooltip
    if let Some(hover) = resp.hover_pos()
        && rect.contains(hover)
    {
        let mut tip_lines = Vec::new();
        let mut scrub_x: Option<f32> = None;
        let mut scrub_age = 0.0_f64;

        for &(lbl, col, s_unit, graph) in series {
            let mut best: Option<(f32, Pos2, f64, f64)> = None;
            for s in &graph.samples {
                if let Some(v) = s.value {
                    let p = map_pt(s.sampled_at_sec, v);
                    let dx = (p.x - hover.x).abs();
                    let age = (now_t - s.sampled_at_sec).max(0.0);
                    if best.is_none_or(|(bd, ..)| dx < bd) {
                        best = Some((dx, p, v, age));
                    }
                }
            }
            if let Some((_, pt, val, age)) = best {
                if scrub_x.is_none() {
                    scrub_x = Some(pt.x);
                    scrub_age = age;
                }
                painter.circle_filled(pt, 3.8, col);
                painter.circle_stroke(pt, 5.0, Stroke::new(1.1, Color32::WHITE));
                let name = if lbl.is_empty() { "Sample" } else { lbl };
                tip_lines.push(format!("{name}: {}", format_chart_value(val, s_unit, 1)));
            }
        }

        if let Some(sx) = scrub_x {
            let cross = Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 240, 255, 110));
            painter.line_segment(
                [
                    Pos2::new(sx, plot_rect.min.y),
                    Pos2::new(sx, plot_rect.max.y),
                ],
                cross,
            );
            tip_lines.push(format!("({scrub_age:.1}s ago)"));
            resp.on_hover_text(tip_lines.join(" | "));
        }
    }
}

/// Renders a single `CompressedHistoryGraph` delegating to `draw_multi_series_history_canvas`.
#[allow(clippy::too_many_arguments)]
pub fn draw_compressed_history_canvas(
    ui: &mut egui::Ui,
    title: &str,
    graph: &CompressedHistoryGraph,
    accent: Color32,
    height: f32,
    smooth_curves: bool,
    visual_bloom: bool,
    bloom_level: u32,
) {
    let label = if title.is_empty() { "Sample" } else { title };
    let unit = if title.contains('%') { "%" } else { "" };
    draw_multi_series_history_canvas(
        ui,
        title,
        &[(label, accent, graph)],
        accent,
        height,
        true,
        64,
        true,
        smooth_curves,
        visual_bloom,
        bloom_level,
        true,
        0.0,
        100.0,
        unit,
    );
}

#[cfg(test)]
mod scroll_perf_tests {
    use super::*;

    #[test]
    fn decimation_bounds_count_and_keeps_peaks() {
        // 2,000 points squeezed into 100 px columns, with one spike and one dip.
        let mut pts: Vec<Pos2> = (0..2000)
            .map(|i| Pos2::new(i as f32 * 0.05, 50.0 + ((i % 7) as f32)))
            .collect();
        pts[777].y = 2.0;
        pts[1333].y = 97.0;
        let mut out = Vec::new();
        decimate_min_max_per_column(&pts, &mut out);
        assert!(out.len() <= 2 * 100 + 2, "len {}", out.len());
        assert!(out.contains(&pts[777]));
        assert!(out.contains(&pts[1333]));
        assert_eq!(out.first(), pts.first());
        assert_eq!(out.last(), pts.last());
        assert!(out.windows(2).all(|w| w[0].x <= w[1].x));
    }

    #[test]
    fn decimation_passes_sparse_input_through() {
        let pts: Vec<Pos2> = (0..10)
            .map(|i| Pos2::new(i as f32 * 5.0, i as f32))
            .collect();
        let mut out = Vec::new();
        decimate_min_max_per_column(&pts, &mut out);
        assert_eq!(out, pts);
    }

    #[test]
    fn repaint_interval_clamps_and_halves_when_unfocused() {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        assert!((ms(scroll_repaint_interval(60, true)) - 16.667).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(60, false)) - 33.333).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(1000, true)) - 1000.0 / 144.0).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(5, true)) - 1000.0 / 15.0).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(20, false)) - 1000.0 / 15.0).abs() < 0.01);
        assert!((ms(scroll_repaint_interval(0, true)) - 16.667).abs() < 0.01);
    }

    #[test]
    fn smooth_scroll_repaint_interval_respects_toggle_and_focus() {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        assert_eq!(smooth_scroll_repaint_interval(false, 60, true), None);
        assert_eq!(smooth_scroll_repaint_interval(false, 60, false), None);
        assert_eq!(smooth_scroll_repaint_interval(true, 0, true), None);
        let focused = smooth_scroll_repaint_interval(true, 60, true).expect("focused interval");
        let unfocused =
            smooth_scroll_repaint_interval(true, 60, false).expect("unfocused interval");
        assert!((ms(focused) - 16.667).abs() < 0.01);
        assert!((ms(unfocused) - 33.333).abs() < 0.01);
    }

    #[test]
    fn scroll_clock_stops_scrolling_when_caught_up_to_newest_t() {
        let key = 0xDEAD_BEEF_usize;
        let (now1, s1) = scroll_clock_now(key, 100.0, 10.0, 1.0, false);
        assert!((now1 - 100.0).abs() < 1e-6);
        assert!(
            !s1,
            "default static mode must not schedule continuous scrolling"
        );

        // 1s idle later, next 1Hz snapshot arrives -> still caught up immediately
        let (now2, s2) = scroll_clock_now(key, 101.0, 11.0, 1.0, false);
        assert!((now2 - 101.0).abs() < 1e-6);
        assert!(!s2);
    }

    #[test]
    fn scroll_clock_advances_between_snapshots_when_smooth_scrolling_enabled() {
        let key = 0xCAFE_BABE_usize;
        let (now1, s1) = scroll_clock_now(key, 100.0, 10.0, 1.0, true);
        assert!((now1 - 100.0).abs() < 1e-6);
        assert!(
            s1,
            "opt-in smooth scrolling should advance between snapshots"
        );

        // 16.67ms later without a new snapshot, now advances smoothly.
        let (now2, s2) = scroll_clock_now(key, 100.0, 10.0 + (1.0 / 60.0), 1.0, true);
        assert!(now2 > now1);
        assert!((now2 - (100.0 + 1.0 / 60.0)).abs() < 1e-5);
        assert!(s2);

        // Once paused past cap (newest_t + max(2*interval, 3.0)), scrolling freezes.
        let mut now_final = now2;
        let mut scrolling_final = s2;
        for step in 1..=20 {
            let (n, s) = scroll_clock_now(key, 100.0, 10.0 + f64::from(step) * 0.25, 1.0, true);
            now_final = n;
            scrolling_final = s;
        }
        assert!((now_final - 103.0).abs() < 1e-6);
        assert!(!scrolling_final);
    }

    #[test]
    fn bezier_steps_scale_with_width() {
        assert_eq!(bezier_steps_for_width(5.0), 2);
        assert_eq!(bezier_steps_for_width(16.0), 4);
        assert_eq!(bezier_steps_for_width(400.0), 8);
    }

    #[test]
    fn history_canvas_schedules_repaint_only_when_smooth_scrolling_enabled() {
        let mut graph = CompressedHistoryGraph::new(32);
        graph.push_raw(100.0, Some(25.0));
        graph.push_raw(101.0, Some(50.0));

        let run_canvas = |ctx: &egui::Context, time: f64, smooth: bool, focused: bool| {
            if let Some(interval) = smooth_scroll_repaint_interval(smooth, 60, focused) {
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique(SMOOTH_GRAPH_SCROLLING_ID), true);
                    d.insert_temp(egui::Id::unique(SCROLL_REPAINT_INTERVAL_ID), interval);
                });
            } else {
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::unique(SMOOTH_GRAPH_SCROLLING_ID), false);
                    d.remove::<Duration>(egui::Id::unique(SCROLL_REPAINT_INTERVAL_ID));
                });
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::Vec2::new(600.0, 300.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    draw_multi_series_history_canvas(
                        ui,
                        "CPU",
                        &[("CPU", Color32::LIGHT_BLUE, &graph)],
                        Color32::LIGHT_BLUE,
                        120.0,
                        true,
                        40,
                        true,
                        true,
                        false,
                        5,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(Duration::MAX, |v| v.repaint_delay)
        };

        // Disabled (default): after initial layout settles, no continuous repaint is scheduled.
        let ctx_off = egui::Context::default();
        let mut delay_off = Duration::ZERO;
        for step in 0..5 {
            delay_off = run_canvas(&ctx_off, 10.0 + f64::from(step) * 0.5, false, true);
        }
        assert!(
            delay_off > Duration::from_secs(60),
            "expected idle repaint_delay when off, got {delay_off:?}"
        );

        // Enabled (focused): ~16.67 ms repaint delay.
        let ctx_on = egui::Context::default();
        for step in 0..4 {
            let _ = run_canvas(&ctx_on, 10.0 + f64::from(step) * 0.017, true, true);
        }
        let delay_focused = run_canvas(&ctx_on, 10.100, true, true);
        let focused_ms = delay_focused.as_secs_f64() * 1000.0;
        assert!(
            (focused_ms - 16.667).abs() < 1.0,
            "expected ~16.67ms focused repaint delay, got {focused_ms:.2}ms"
        );

        // Enabled (unfocused): ~33.33 ms repaint delay.
        let delay_unfocused = run_canvas(&ctx_on, 10.133, true, false);
        let unfocused_ms = delay_unfocused.as_secs_f64() * 1000.0;
        assert!(
            (unfocused_ms - 33.333).abs() < 1.0,
            "expected ~33.33ms unfocused repaint delay, got {unfocused_ms:.2}ms"
        );
    }
}
