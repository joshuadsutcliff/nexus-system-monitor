//! Default Dashboard body for the two workspace layouts.
//!
//! * Concept A, [`WorkspaceLayout::InstrumentConsole`]: KPI strip, CPU chart + ranked top
//!   processes (65/35), memory composition bar, storage / network / NPU-GPU summary.
//! * Concept B, [`WorkspaceLayout::BentoStudio`]: live vital card + CPU and memory overlay
//!   chart (50/50), 3-column bento, collapsible hardware diagnostics ribbon.
//!
//! The body is a free function over [`DashInputs`] so it renders in a headless
//! `egui::Context` (tests below). It returns at most one [`DashAction`]; the app applies it.
//! Animation state lives in egui temp data. Missing telemetry renders as "Unavailable"
//! or an em dash, never as a fabricated value.

use egui::{Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use nexus_core::{InstrumentStyle, Metric, MetricReading, ProcessKey, SystemSnapshot};

use super::SummaryTileTarget;
use crate::desktop_views::{format_bytes, hig_amber, hig_blue, hig_green, hig_purple, hig_red};
use crate::faces::CompressedHistoryGraph;
use crate::style::{InstrumentStyleOverride, ResolvedStyleTokens, StyleSpec, WorkspaceLayout};
use crate::style_painters::{
    critically_damped_step, draw_focus_ring, draw_styled_card_chrome, draw_styled_meter,
    format_slashed_zero_telemetry, paint_rolling_odometer, rolling_odometer_value,
};

const GAP: f32 = 10.0;
const PAD: f32 = 12.0;
const UNAVAILABLE: &str = "Unavailable";
const DASH: &str = "\u{2014}";
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Everything the dashboard body reads. Borrowed from the app each frame.
pub(super) struct DashInputs<'a> {
    pub snap: &'a SystemSnapshot,
    pub cpu_history: &'a CompressedHistoryGraph,
    pub mem_history: &'a CompressedHistoryGraph,
    pub layout: WorkspaceLayout,
    pub spec: &'static StyleSpec,
    pub tokens: &'a ResolvedStyleTokens,
    pub instrument: InstrumentStyle,
    pub instrument_override: InstrumentStyleOverride,
    pub reduced_motion: bool,
    pub accent: Color32,
    /// Indices into `snap.processes`, ranked by CPU.
    pub top_cpu: &'a [usize],
    /// Indices into `snap.processes`, ranked by memory footprint.
    pub top_mem: &'a [usize],
    /// Root volume `(total_bytes, available_bytes)` when measured.
    pub volume: Option<(f64, f64)>,
    /// OS power source. `true` = running on battery.
    pub on_battery: bool,
    /// Label for the neural engine / NPU subtab.
    pub npu_label: &'static str,
}

/// One user intent from the dashboard body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DashAction {
    Open(SummaryTileTarget),
    Inspect(ProcessKey),
    JumpToProcess(ProcessKey),
    OpenProcesses,
    SetInstrument(InstrumentStyleOverride),
}

/// KPI card: label, value, unit, subtext, status value, warn, critical, route.
type KpiSpec<'a> = (
    &'a str,
    Option<f64>,
    &'a str,
    String,
    Option<f64>,
    f64,
    f64,
    SummaryTileTarget,
);

/// Vital row: label, value, unit, meter fraction, route.
type VitalSpec<'a> = (
    &'a str,
    Option<f64>,
    &'a str,
    Option<f32>,
    SummaryTileTarget,
);

fn measured(m: &Metric<f64>) -> Option<f64> {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => Some(value),
        _ => None,
    }
}

fn sum_measured<'a>(it: impl IntoIterator<Item = &'a Metric<f64>>) -> Option<f64> {
    let mut any = false;
    let mut s = 0.0;
    for m in it {
        if let Some(v) = measured(m) {
            s += v;
            any = true;
        }
    }
    any.then_some(s)
}

fn gb(bytes: f64) -> String {
    format_slashed_zero_telemetry(&format!("{:.1} GB", bytes / GIB))
}

fn rate(bytes_per_sec: Option<f64>) -> String {
    bytes_per_sec.map_or_else(
        || UNAVAILABLE.to_owned(),
        |b| format!("{}/s", format_bytes(b.max(0.0) as u64)),
    )
}

/// Semantic status colour; gray-ish muted text colour when the value is unknown.
fn status_color(
    ui: &egui::Ui,
    tokens: &ResolvedStyleTokens,
    v: Option<f64>,
    warn: f64,
    crit: f64,
) -> Color32 {
    match v {
        None => tokens.text_muted,
        Some(x) if x >= crit => hig_red(ui),
        Some(x) if x >= warn => hig_amber(ui),
        Some(_) => hig_green(ui),
    }
}

fn title_color(inp: &DashInputs<'_>) -> Color32 {
    // Card headings sit on the card body fill on every chrome, XP Luna included, so
    // `classic_header_fg` (white for the Luna toolbar) would be white-on-white here.
    inp.tokens.text_primary
}

/// Lead series colour: the VFD-lit text accent under Retro VFD, else the accent.
fn lead_color(inp: &DashInputs<'_>) -> Color32 {
    match inp.instrument {
        InstrumentStyle::RetroVfd => inp.tokens.text_accent,
        InstrumentStyle::Modern => inp.accent,
    }
}

/// Paints the style chrome at `rect` and runs `add` in an inset child ui. Returns whether
/// the pointer hovers the card.
fn card_at(
    ui: &mut egui::Ui,
    rect: Rect,
    inp: &DashInputs<'_>,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let hovered = ui.rect_contains_pointer(rect);
    draw_styled_card_chrome(ui.painter(), rect, inp.spec, inp.tokens, hovered, false);
    let inner = rect.shrink(PAD);
    if inner.width() > 0.0 && inner.height() > 0.0 {
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.shrink_clip_rect(inner);
        add(&mut child);
    }
    hovered
}

fn card_title(ui: &mut egui::Ui, inp: &DashInputs<'_>, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::proportional(13.0))
            .strong()
            .color(title_color(inp)),
    );
}

fn caption(ui: &mut egui::Ui, inp: &DashInputs<'_>, text: &str) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(FontId::proportional(11.0))
                .color(inp.tokens.text_secondary),
        )
        .truncate(),
    );
}

/// Splits `rect` horizontally by `weights` with `GAP` between parts.
fn split_h(rect: Rect, weights: &[f32]) -> Vec<Rect> {
    let total: f32 = weights.iter().sum::<f32>().max(f32::EPSILON);
    let gaps = GAP * weights.len().saturating_sub(1) as f32;
    let avail = (rect.width() - gaps).max(0.0);
    let mut x = rect.left();
    weights
        .iter()
        .map(|w| {
            let wd = avail * w / total;
            let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(wd, rect.height()));
            x += wd + GAP;
            r
        })
        .collect()
}

fn alloc_row(ui: &mut egui::Ui, h: f32) -> Rect {
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    ui.add_space(GAP);
    rect
}

/// Big tabular odometer figure plus unit. `None` paints an em dash.
fn odometer_figure(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
    key: &str,
    value: Option<f64>,
    unit: &str,
    size: f32,
    color: Color32,
) {
    let font = FontId::monospace(size);
    let Some(v) = value else {
        ui.label(RichText::new(DASH).font(font).color(inp.tokens.text_muted));
        return;
    };
    let target = v.max(0.0).round() as f32;
    let snap = inp.reduced_motion || !inp.tokens.odometer_enabled;
    let id = ui.scope_id().with(("dash_odo", key));
    let (prev, mut vel) = ui
        .ctx()
        .data(|d| d.get_temp::<(f32, f32)>(id))
        .unwrap_or((target, 0.0));
    let dt = ui.input(|i| i.stable_dt);
    let shown = rolling_odometer_value(prev, &mut vel, target, dt, 14.0, snap);
    ui.ctx().data_mut(|d| d.insert_temp(id, (shown, vel)));
    if shown != target {
        ui.ctx().request_repaint();
    }
    let digits = (target.max(shown).max(1.0) as u64).to_string().len() as u32;
    let cell_w = size * 0.62;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(cell_w * digits as f32, size * 1.2),
            Sense::hover(),
        );
        paint_rolling_odometer(ui.painter(), rect, shown, digits, font.clone(), color, snap);
        if !unit.is_empty() {
            ui.label(
                RichText::new(unit)
                    .font(FontId::monospace(size * 0.5))
                    .color(inp.tokens.text_secondary),
            );
        }
    });
}

fn status_dot(ui: &mut egui::Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, color);
}

/// Meter row: label, styled meter, value text. `fraction` `None` draws an empty track
/// and "Unavailable".
fn meter_row(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
    label: &str,
    fraction: Option<f32>,
    value: &str,
    color: Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(FontId::proportional(12.0))
                .color(inp.tokens.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let txt = if fraction.is_some() {
                value
            } else {
                UNAVAILABLE
            };
            ui.label(
                RichText::new(format_slashed_zero_telemetry(txt))
                    .font(FontId::monospace(12.0))
                    .color(inp.tokens.text_primary),
            );
        });
    });
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    draw_styled_meter(
        ui.painter(),
        rect,
        fraction.unwrap_or(0.0),
        inp.spec,
        inp.tokens,
        color,
    );
    ui.add_space(4.0);
}

/// A clickable area; returns true when clicked. Paints a 2 px focus ring on focus.
fn click_area(ui: &mut egui::Ui, inp: &DashInputs<'_>, rect: Rect, id: &str, hint: &str) -> bool {
    click_area_resp(ui, inp, rect, id, hint).clicked()
}

fn click_area_resp(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
    rect: Rect,
    id: &str,
    hint: &str,
) -> egui::Response {
    let resp = ui
        .interact(rect, ui.scope_id().with(("dash_click", id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    if resp.has_focus() {
        draw_focus_ring(
            ui.painter(),
            rect,
            inp.spec.geometry.card_radius,
            inp.tokens,
        );
    }
    resp
}

// ---------------------------------------------------------------------------
// Charts (painted directly so there is no nested framed canvas inside the card)
// ---------------------------------------------------------------------------

/// Interpolated segments per span for hero chart curves (bounded cost).
const CURVE_SEGMENTS: usize = 6;

/// Uniform Catmull-Rom spline through `points` (endpoints duplicated). The output passes
/// through every input point and has `(n - 1) * segments_per_span + 1` points. Interpolated Y
/// is clamped to `[y_min, y_max]` so the curve never overshoots the plot. Fewer than 3
/// points, or zero segments, return the input unchanged.
fn catmull_rom_points(
    points: &[Pos2],
    segments_per_span: usize,
    y_min: f32,
    y_max: f32,
) -> Vec<Pos2> {
    let n = points.len();
    if n < 3 || segments_per_span == 0 {
        return points.to_vec();
    }
    let (lo, hi) = if y_min <= y_max {
        (y_min, y_max)
    } else {
        (y_max, y_min)
    };
    let mut out = Vec::with_capacity((n - 1) * segments_per_span + 1);
    for i in 0..n - 1 {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points[(i + 2).min(n - 1)];
        for s in 0..segments_per_span {
            let t = s as f32 / segments_per_span as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let blend = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            let x = blend(p0.x, p1.x, p2.x, p3.x);
            let y = blend(p0.y, p1.y, p2.y, p3.y);
            // Keep exact knots untouched; clamp only interpolated points.
            let y = if s == 0 { p1.y } else { y.clamp(lo, hi) };
            out.push(Pos2::new(if s == 0 { p1.x } else { x }, y));
        }
    }
    out.push(points[n - 1]);
    out
}

fn paint_series(
    painter: &egui::Painter,
    plot: Rect,
    graph: &CompressedHistoryGraph,
    color: Color32,
    width: f32,
    t_end: f64,
    span: f64,
) {
    let mut pts: Vec<Pos2> = Vec::new();
    let flush = |pts: &mut Vec<Pos2>| {
        if pts.len() >= 2 {
            let smooth = catmull_rom_points(pts, CURVE_SEGMENTS, plot.top(), plot.bottom());
            pts.clear();
            painter.add(egui::Shape::line(smooth, Stroke::new(width, color)));
        } else {
            pts.clear();
        }
    };
    for s in &graph.samples {
        if s.break_before {
            flush(&mut pts);
        }
        let Some(v) = s.value.filter(|v| v.is_finite()) else {
            flush(&mut pts);
            continue;
        };
        let age = t_end - s.sampled_at_sec;
        if !(0.0..=span).contains(&age) {
            continue;
        }
        let x = plot.right() - (age / span) as f32 * plot.width();
        let y = plot.bottom() - (v.clamp(0.0, 100.0) / 100.0) as f32 * plot.height();
        pts.push(Pos2::new(x, y));
    }
    flush(&mut pts);
}

/// Percent chart (0..100) with muted gridlines and one or more series.
fn percent_chart(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
    series: &[(&str, Color32, &CompressedHistoryGraph)],
    height: f32,
) {
    // Clean legend.
    ui.horizontal(|ui| {
        for (name, col, _) in series {
            status_dot(ui, *col);
            ui.label(
                RichText::new(*name)
                    .font(FontId::proportional(11.0))
                    .color(inp.tokens.text_secondary),
            );
            ui.add_space(6.0);
        }
    });
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height.max(1.0)), Sense::hover());
    let painter = ui.painter_at(rect);
    let grid = Color32::from_rgba_unmultiplied(
        inp.tokens.border.r(),
        inp.tokens.border.g(),
        inp.tokens.border.b(),
        48,
    );
    for i in 1..4 {
        let y = rect.top() + rect.height() * i as f32 / 4.0;
        painter.hline(rect.x_range(), y, Stroke::new(1.0, grid));
    }
    let t_end = series
        .iter()
        .filter_map(|(_, _, g)| g.samples.back().map(|s| s.sampled_at_sec))
        .fold(f64::NAN, f64::max);
    if !t_end.is_finite() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Collecting samples",
            FontId::proportional(11.0),
            inp.tokens.text_muted,
        );
        return;
    }
    let span = 120.0;
    let lead_w = if inp.instrument == InstrumentStyle::RetroVfd {
        2.5
    } else {
        2.0
    };
    for (i, (_, col, g)) in series.iter().enumerate() {
        let w = if i == 0 { lead_w } else { 1.5 };
        if inp.instrument == InstrumentStyle::RetroVfd && i == 0 {
            // Phosphor halo under the lead VFD trace.
            let halo = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 60);
            paint_series(&painter, rect, g, halo, w + 3.0, t_end, span);
        }
        paint_series(&painter, rect, g, *col, w, t_end, span);
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Draws the default Dashboard for `inp.layout`.
pub(super) fn draw_dashboard_concept(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
) -> Option<DashAction> {
    let mut action = None;
    egui::ScrollArea::vertical()
        .id_salt("dashboard_concept_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            action = match inp.layout {
                WorkspaceLayout::InstrumentConsole => draw_instrument_console(ui, inp),
                WorkspaceLayout::BentoStudio => draw_bento_studio(ui, inp),
            };
        });
    action
}

// ---------------------------------------------------------------------------
// Concept A: Instrument Console
// ---------------------------------------------------------------------------

fn draw_instrument_console(ui: &mut egui::Ui, inp: &DashInputs<'_>) -> Option<DashAction> {
    let mut act: Option<DashAction> = None;
    let sys = &inp.snap.system;
    let th = &inp.snap.hardware_telemetry.thermals;
    let sp = &inp.snap.hardware_telemetry.soc_power;

    // Row 1: quiet KPI strip.
    let row = alloc_row(ui, 112.0);
    let cells = split_h(row, &[1.0, 1.0, 1.0, 1.0]);
    let cpu = measured(&sys.cpu_percent);
    let mem_pct = measured(&sys.mem_used_percent);
    let temp = measured(&th.max_die_celsius);
    let disk_pct = inp
        .volume
        .filter(|(t, _)| *t > 0.0)
        .map(|(t, a)| ((t - a) / t * 100.0).clamp(0.0, 100.0));
    let net_down = sum_measured(inp.snap.networks.iter().map(|n| &n.rx_bytes_per_sec));
    let net_up = sum_measured(inp.snap.networks.iter().map(|n| &n.tx_bytes_per_sec));
    let mem_sub = match (
        measured(&sys.mem_used_bytes),
        measured(&sys.mem_total_bytes),
    ) {
        (Some(u), Some(t)) => format!("{} of {}", gb(u), gb(t)),
        _ => UNAVAILABLE.to_owned(),
    };
    let kpis: [KpiSpec<'_>; 4] = [
        (
            "CPU",
            cpu,
            "%",
            format!("Load {}", sys.load_avg_1m.format_with_unit(2, "")),
            cpu,
            60.0,
            85.0,
            SummaryTileTarget::CpuMeter,
        ),
        (
            "Memory",
            mem_pct,
            "%",
            mem_sub,
            mem_pct,
            75.0,
            88.0,
            SummaryTileTarget::MemoryUtilization,
        ),
        (
            "Power and temperature",
            temp,
            "\u{b0}C",
            format!("Package {}", sp.package_watts.format_with_unit(1, "W")),
            temp,
            80.0,
            95.0,
            SummaryTileTarget::TempMeter,
        ),
        (
            "Disk and network",
            disk_pct,
            "% used",
            format!("Down {} \u{b7} up {}", rate(net_down), rate(net_up)),
            disk_pct,
            85.0,
            95.0,
            SummaryTileTarget::Disks,
        ),
    ];
    for (rect, (label, value, unit, sub, status, warn, crit, target)) in cells.into_iter().zip(kpis)
    {
        let lead = lead_color(inp);
        card_at(ui, rect, inp, |ui| {
            ui.horizontal(|ui| {
                status_dot(ui, status_color(ui, inp.tokens, status, warn, crit));
                caption(ui, inp, label);
            });
            odometer_figure(ui, inp, label, value, unit, 30.0, lead);
            caption(ui, inp, &format_slashed_zero_telemetry(&sub));
        });
        if click_area(ui, inp, rect, label, "Open in Performance") {
            act = Some(DashAction::Open(target));
        }
    }

    // Row 2: CPU chart 65% | top processes 35%.
    let row = alloc_row(ui, 252.0);
    let parts = split_h(row, &[65.0, 35.0]);
    let lead = lead_color(inp);
    card_at(ui, parts[0], inp, |ui| {
        ui.horizontal(|ui| {
            card_title(ui, inp, "CPU and load");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Details").clicked() {
                    act = Some(DashAction::Open(SummaryTileTarget::CpuOverview));
                }
            });
        });
        let h = ui.available_height() - 24.0;
        percent_chart(ui, inp, &[("Total CPU", lead, inp.cpu_history)], h);
    });
    card_at(ui, parts[1], inp, |ui| {
        if let Some(a) = top_process_list(
            ui,
            inp,
            "Top processes",
            inp.top_cpu,
            false,
            CONSOLE_TOP_PROCESS_ROWS,
        ) {
            act = Some(a);
        }
    });

    // Row 3: memory composition.
    let row = alloc_row(ui, 92.0);
    card_at(ui, row, inp, |ui| {
        card_title(ui, inp, "Memory composition");
        memory_composition(ui, inp);
    });
    if click_area(
        ui,
        inp,
        Rect::from_min_size(row.min, Vec2::new(row.width(), 26.0)),
        "mem_comp",
        "Open memory in Performance",
    ) {
        act = Some(DashAction::Open(SummaryTileTarget::MemoryUtilization));
    }

    // Row 4: storage · network · NPU / GPU.
    let row = alloc_row(ui, 130.0);
    let parts = split_h(row, &[1.0, 1.0, 1.0]);
    card_at(ui, parts[0], inp, |ui| storage_body(ui, inp));
    if click_area(ui, inp, parts[0], "storage", "Open disks in Performance") {
        act = Some(DashAction::Open(SummaryTileTarget::Disks));
    }
    card_at(ui, parts[1], inp, |ui| {
        network_body(ui, inp, net_down, net_up)
    });
    if click_area(ui, inp, parts[1], "network", "Open network in Performance") {
        act = Some(DashAction::Open(SummaryTileTarget::Network));
    }
    card_at(ui, parts[2], inp, |ui| npu_gpu_body(ui, inp));
    if click_area(
        ui,
        inp,
        parts[2],
        "npu_gpu",
        "Open neural engine / NPU in Performance",
    ) {
        act = Some(DashAction::Open(SummaryTileTarget::AneNpu));
    }
    act
}

/// Ranked process list with styled bar meters. `by_memory` ranks by footprint.
fn top_process_list(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
    title: &str,
    indices: &[usize],
    by_memory: bool,
    max_rows: usize,
) -> Option<DashAction> {
    let mut act = None;
    ui.horizontal(|ui| {
        card_title(ui, inp, title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("All processes").clicked() {
                act = Some(DashAction::OpenProcesses);
            }
        });
    });
    let total_mem = measured(&inp.snap.system.mem_total_bytes).filter(|t| *t > 0.0);
    let procs: Vec<_> = indices
        .iter()
        .filter_map(|&i| inp.snap.processes.get(i))
        .take(max_rows)
        .collect();
    if procs.is_empty() {
        caption(ui, inp, "No process metrics in this snapshot");
        return act;
    }
    let max_cpu = procs
        .iter()
        .filter_map(|p| measured(&p.cpu_percent))
        .fold(1.0_f64, f64::max);
    for p in procs {
        let (frac, val) = if by_memory {
            let b = measured(&p.phys_footprint_bytes);
            (
                b.zip(total_mem).map(|(b, t)| (b / t) as f32),
                b.map_or_else(
                    || UNAVAILABLE.to_owned(),
                    |b| format_bytes(b.max(0.0) as u64),
                ),
            )
        } else {
            let c = measured(&p.cpu_percent);
            (
                c.map(|c| (c / max_cpu) as f32),
                p.cpu_percent.format_with_unit(1, "%"),
            )
        };
        let top = ui.cursor().min;
        ui.push_id(p.key, |ui| {
            meter_row(ui, inp, p.name.as_str(), frac, &val, lead_color(inp));
        });
        let rect = Rect::from_min_max(top, Pos2::new(ui.max_rect().right(), ui.cursor().min.y));
        let id = format!("proc_{}_{by_memory}", p.key.pid);
        let resp = click_area_resp(
            ui,
            inp,
            rect,
            &id,
            "Click to inspect. Right-click to show it in Processes.",
        );
        if resp.clicked() {
            act = Some(DashAction::Inspect(p.key));
        } else if resp.secondary_clicked() {
            act = Some(DashAction::JumpToProcess(p.key));
        }
    }
    act
}

/// Stacked memory bar + legend with exact GB figures. Parts that are not measured are
/// listed as unavailable and left out of the bar.
fn memory_composition(ui: &mut egui::Ui, inp: &DashInputs<'_>) {
    let sys = &inp.snap.system;
    let parts: [(&str, Option<f64>, Color32); 5] = [
        ("Active", measured(&sys.mem_active_bytes), hig_blue(ui)),
        ("Wired", measured(&sys.mem_wired_bytes), hig_amber(ui)),
        (
            "Compressed",
            measured(&sys.mem_compressed_bytes),
            hig_purple(ui),
        ),
        (
            "Cache",
            measured(&sys.mem_cached_files_bytes),
            inp.tokens.text_accent,
        ),
        ("Free", measured(&sys.mem_free_bytes), hig_green(ui)),
    ];
    let total = measured(&sys.mem_total_bytes).filter(|t| *t > 0.0);
    let w = ui.available_width().max(1.0);
    let (bar, _) = ui.allocate_exact_size(Vec2::new(w, 10.0), Sense::hover());
    let track = Color32::from_rgba_unmultiplied(
        inp.tokens.border.r(),
        inp.tokens.border.g(),
        inp.tokens.border.b(),
        70,
    );
    ui.painter().rect_filled(bar, 3.0, track);
    if let Some(t) = total {
        let mut x = bar.left();
        for (_, v, col) in &parts {
            if let Some(v) = v {
                let wd = ((v / t) as f32 * bar.width()).max(0.0).min(bar.right() - x);
                if wd > 0.0 {
                    let seg =
                        Rect::from_min_size(Pos2::new(x, bar.top()), Vec2::new(wd, bar.height()));
                    ui.painter().rect_filled(seg, 0.0, *col);
                    x += wd;
                }
            }
        }
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (name, v, col) in &parts {
            status_dot(ui, *col);
            let txt = v.map_or_else(
                || format!("{name} {UNAVAILABLE}"),
                |v| format!("{name} {}", gb(v)),
            );
            ui.label(
                RichText::new(txt)
                    .font(FontId::monospace(11.0))
                    .color(inp.tokens.text_secondary),
            );
            ui.add_space(6.0);
        }
        if total.is_none() {
            caption(ui, inp, "Total memory unavailable");
        }
    });
}

/// Rows shown in the Instrument Console `Top processes` card (4 rows clear the card bottom).
const CONSOLE_TOP_PROCESS_ROWS: usize = 4;

/// Trims 2.5 px of vertical item spacing inside the bottom-row cards so the last caption
/// keeps at least 10 px of bottom padding.
fn tighten_card_spacing(ui: &mut egui::Ui) {
    let s = ui.spacing_mut();
    s.item_spacing.y = (s.item_spacing.y - 2.5).max(1.0);
}

fn storage_body(ui: &mut egui::Ui, inp: &DashInputs<'_>) {
    tighten_card_spacing(ui);
    card_title(ui, inp, "Storage");
    match inp.volume.filter(|(t, _)| *t > 0.0) {
        Some((t, a)) => {
            let used = (t - a).max(0.0);
            meter_row(
                ui,
                inp,
                "System volume",
                Some((used / t) as f32),
                &format!("{} free", gb(a)),
                lead_color(inp),
            );
            caption(ui, inp, &format!("{} of {} used", gb(used), gb(t)));
        }
        None => meter_row(ui, inp, "System volume", None, "", lead_color(inp)),
    }
    let r = sum_measured(inp.snap.disks.iter().map(|d| &d.read_bytes_per_sec));
    let w = sum_measured(inp.snap.disks.iter().map(|d| &d.write_bytes_per_sec));
    caption(
        ui,
        inp,
        &format!("Read {} \u{b7} write {}", rate(r), rate(w)),
    );
}

fn network_body(ui: &mut egui::Ui, inp: &DashInputs<'_>, down: Option<f64>, up: Option<f64>) {
    tighten_card_spacing(ui);
    card_title(ui, inp, "Network");
    // Relative to the busier direction; no assumed link capacity.
    let peak = down.unwrap_or(0.0).max(up.unwrap_or(0.0)).max(1.0);
    meter_row(
        ui,
        inp,
        "Download",
        down.map(|d| (d / peak) as f32),
        &rate(down),
        lead_color(inp),
    );
    meter_row(
        ui,
        inp,
        "Upload",
        up.map(|u| (u / peak) as f32),
        &rate(up),
        hig_blue(ui),
    );
    caption(
        ui,
        inp,
        &format!(
            "{} interfaces \u{b7} link speed {UNAVAILABLE}",
            inp.snap.networks.len()
        ),
    );
}

fn npu_gpu_body(ui: &mut egui::Ui, inp: &DashInputs<'_>) {
    let sys = &inp.snap.system;
    let sp = &inp.snap.hardware_telemetry.soc_power;
    tighten_card_spacing(ui);
    card_title(ui, inp, &format!("{} and GPU", inp.npu_label));
    let npu = measured(&sp.ane_active_residency_percent);
    meter_row(
        ui,
        inp,
        inp.npu_label,
        npu.map(|v| (v / 100.0) as f32),
        &sp.ane_active_residency_percent.format_with_unit(1, "%"),
        hig_purple(ui),
    );
    let gpu = measured(&sys.gpu_utilization_percent);
    meter_row(
        ui,
        inp,
        "GPU",
        gpu.map(|v| (v / 100.0) as f32),
        &sys.gpu_utilization_percent.format_with_unit(1, "%"),
        lead_color(inp),
    );
}

// ---------------------------------------------------------------------------
// Concept B: Bento Studio
// ---------------------------------------------------------------------------

fn draw_bento_studio(ui: &mut egui::Ui, inp: &DashInputs<'_>) -> Option<DashAction> {
    let mut act: Option<DashAction> = None;
    let sys = &inp.snap.system;
    let th = &inp.snap.hardware_telemetry.thermals;
    let sp = &inp.snap.hardware_telemetry.soc_power;

    // Row 1: live vital | CPU and memory overlay.
    let row = alloc_row(ui, 260.0);
    let parts = split_h(row, &[1.0, 1.0]);
    card_at(ui, parts[0], inp, |ui| {
        ui.horizontal(|ui| {
            card_title(ui, inp, "Live system vital");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (o, label) in [
                    (InstrumentStyleOverride::RetroVfd, "VFD"),
                    (InstrumentStyleOverride::Modern, "Modern"),
                    (InstrumentStyleOverride::Auto, "Auto"),
                ] {
                    if ui
                        .selectable_label(inp.instrument_override == o, label)
                        .clicked()
                        && inp.instrument_override != o
                    {
                        act = Some(DashAction::SetInstrument(o));
                    }
                }
            });
        });
        let npu = measured(&sp.ane_active_residency_percent);
        let gpu = measured(&sys.gpu_utilization_percent);
        let (accel_label, accel, accel_target) = match (gpu, npu) {
            (Some(g), _) => ("GPU", Some(g), SummaryTileTarget::GpuMeter),
            (None, Some(n)) => (inp.npu_label, Some(n), SummaryTileTarget::AneNpu),
            (None, None) => ("GPU and NPU", None, SummaryTileTarget::GpuMeter),
        };
        let temp = measured(&th.max_die_celsius);
        let vitals: [VitalSpec<'_>; 4] = [
            (
                "CPU",
                measured(&sys.cpu_percent),
                "%",
                measured(&sys.cpu_percent).map(|v| (v / 100.0) as f32),
                SummaryTileTarget::CpuMeter,
            ),
            (
                "Memory",
                measured(&sys.mem_used_percent),
                "%",
                measured(&sys.mem_used_percent).map(|v| (v / 100.0) as f32),
                SummaryTileTarget::SystemPressureHealth,
            ),
            (
                accel_label,
                accel,
                "%",
                accel.map(|v| (v / 100.0) as f32),
                accel_target,
            ),
            // Die temperature on a 20..105 C scale.
            (
                "Thermal",
                temp,
                "\u{b0}C",
                temp.map(|c| ((c - 20.0) / 85.0) as f32),
                SummaryTileTarget::TempMeter,
            ),
        ];
        for (label, value, unit, frac, target) in vitals {
            let top = ui.cursor().min;
            ui.horizontal(|ui| {
                ui.allocate_ui(Vec2::new(110.0, 30.0), |ui| {
                    caption(ui, inp, label);
                });
                odometer_figure(
                    ui,
                    inp,
                    &format!("vital_{label}"),
                    value,
                    unit,
                    20.0,
                    lead_color(inp),
                );
            });
            let w = ui.available_width().max(1.0);
            let (bar, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
            draw_styled_meter(
                ui.painter(),
                bar,
                frac.unwrap_or(0.0),
                inp.spec,
                inp.tokens,
                lead_color(inp),
            );
            let rect = Rect::from_min_max(top, Pos2::new(ui.max_rect().right(), ui.cursor().min.y));
            if click_area(
                ui,
                inp,
                rect,
                &format!("vital_{label}"),
                "Open in Performance",
            ) {
                act = Some(DashAction::Open(target));
            }
            ui.add_space(4.0);
        }
    });
    card_at(ui, parts[1], inp, |ui| {
        card_title(ui, inp, "CPU and memory");
        let h = ui.available_height() - 24.0;
        percent_chart(
            ui,
            inp,
            &[
                ("CPU", lead_color(inp), inp.cpu_history),
                ("Memory", hig_blue(ui), inp.mem_history),
            ],
            h,
        );
    });
    if click_area(
        ui,
        inp,
        Rect::from_min_size(parts[1].min, Vec2::new(parts[1].width(), 30.0)),
        "overlay",
        "Open CPU in Performance",
    ) {
        act = Some(DashAction::Open(SummaryTileTarget::CpuOverview));
    }

    // Row 2: 3-column bento.
    let row = alloc_row(ui, 200.0);
    let parts = split_h(row, &[1.0, 1.0, 1.0]);
    card_at(ui, parts[0], inp, |ui| {
        if let Some(a) = top_process_list(ui, inp, "Top CPU", inp.top_cpu, false, 5) {
            act = Some(a);
        }
    });
    card_at(ui, parts[1], inp, |ui| {
        if let Some(a) = top_process_list(ui, inp, "Top memory", inp.top_mem, true, 5) {
            act = Some(a);
        }
    });
    let net_down = sum_measured(inp.snap.networks.iter().map(|n| &n.rx_bytes_per_sec));
    let net_up = sum_measured(inp.snap.networks.iter().map(|n| &n.tx_bytes_per_sec));
    card_at(ui, parts[2], inp, |ui| {
        storage_body(ui, inp);
        ui.add_space(4.0);
        network_body(ui, inp, net_down, net_up);
    });
    if click_area(
        ui,
        inp,
        Rect::from_min_size(parts[2].min, Vec2::new(parts[2].width(), 30.0)),
        "io",
        "Open network in Performance",
    ) {
        act = Some(DashAction::Open(SummaryTileTarget::Network));
    }

    // Row 3: collapsible hardware diagnostics ribbon.
    let id = ui.scope_id().with("dash_diag_ribbon");
    let (open, mut t, mut vel) = ui
        .ctx()
        .data(|d| d.get_temp::<(bool, f32, f32)>(id))
        // Starts expanded so the diagnostics are visible on first run.
        .unwrap_or((true, 1.0, 0.0));
    let header_h = 40.0;
    let body_h = 96.0;
    let target = if open { 1.0 } else { 0.0 };
    let dt = ui.input(|i| i.stable_dt);
    t = critically_damped_step(t, &mut vel, target, dt, 18.0, inp.reduced_motion).clamp(0.0, 1.0);
    if (t - target).abs() < 0.001 {
        t = target;
        vel = 0.0;
    } else {
        ui.ctx().request_repaint();
    }
    let row = alloc_row(ui, header_h + body_h * t);
    let mut toggled = false;
    card_at(ui, row, inp, |ui| {
        ui.horizontal(|ui| {
            card_title(ui, inp, "Hardware diagnostics");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(if open { "Hide" } else { "Show" })
                    .clicked()
                {
                    toggled = true;
                }
            });
        });
        if t > 0.0 {
            ui.add_space(6.0);
            let w = ui.available_width();
            let (strip, _) =
                ui.allocate_exact_size(Vec2::new(w, (body_h - 24.0).max(1.0) * t), Sense::hover());
            let cols = split_h(strip, &[1.0, 1.0, 1.0, 1.0]);
            let power = if inp.on_battery {
                "On battery"
            } else {
                "External power"
            };
            let entries: [(&str, String, String, SummaryTileTarget); 4] = [
                (
                    "Battery and power",
                    power.to_owned(),
                    format!(
                        "Charge {UNAVAILABLE} \u{b7} system {}",
                        sp.system_power_in_watts.format_with_unit(1, "W")
                    ),
                    SummaryTileTarget::PowerMeter,
                ),
                (
                    "Thermals",
                    th.max_die_celsius.format_with_unit(1, "\u{b0}C"),
                    format!("{} sensors", th.sensors.len()),
                    SummaryTileTarget::TempMeter,
                ),
                (
                    "Fans and NPU",
                    format!("Fans {UNAVAILABLE}"),
                    format!(
                        "{} {}",
                        inp.npu_label,
                        sp.ane_watts.format_with_unit(1, "W")
                    ),
                    SummaryTileTarget::AneNpu,
                ),
                (
                    "Network link",
                    inp.snap
                        .networks
                        .iter()
                        .find(|n| measured(&n.rx_bytes_per_sec).is_some_and(|v| v > 0.0))
                        .or_else(|| inp.snap.networks.first())
                        .map_or_else(|| UNAVAILABLE.to_owned(), |n| n.interface.to_string()),
                    format!("Link speed {UNAVAILABLE}"),
                    SummaryTileTarget::Network,
                ),
            ];
            for (rect, (title, value, sub, target)) in cols.into_iter().zip(entries) {
                let mut cu = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                cu.shrink_clip_rect(rect);
                caption(&mut cu, inp, title);
                cu.label(
                    RichText::new(format_slashed_zero_telemetry(&value))
                        .font(FontId::monospace(14.0))
                        .color(inp.tokens.text_primary),
                );
                caption(&mut cu, inp, &format_slashed_zero_telemetry(&sub));
                if click_area(ui, inp, rect, title, "Open in Performance") {
                    act = Some(DashAction::Open(target));
                }
            }
        }
    });
    let open = if toggled { !open } else { open };
    ui.ctx().data_mut(|d| d.insert_temp(id, (open, t, vel)));
    act
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::UiStyle;
    use nexus_core::{MetricProvenance, MetricQuality, NetworkSnapshot, ProcessSnapshot, SourceId};

    #[test]
    fn catmull_rom_passes_through_points_and_stays_in_bounds() {
        let pts = [
            Pos2::new(0.0, 90.0),
            Pos2::new(10.0, 10.0),
            Pos2::new(20.0, 95.0),
            Pos2::new(30.0, 5.0),
            Pos2::new(40.0, 50.0),
        ];
        let seg = 6;
        let out = catmull_rom_points(&pts, seg, 0.0, 100.0);
        assert_eq!(out.len(), (pts.len() - 1) * seg + 1);
        for (i, p) in pts.iter().enumerate() {
            assert_eq!(out[i * seg], *p);
        }
        assert!(out.iter().all(|p| (0.0..=100.0).contains(&p.y)));
    }

    #[test]
    fn catmull_rom_clamps_overshoot() {
        let pts = [
            Pos2::new(0.0, 100.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(20.0, 0.0),
            Pos2::new(30.0, 100.0),
        ];
        let out = catmull_rom_points(&pts, 8, 0.0, 100.0);
        assert!(out.iter().all(|p| (0.0..=100.0).contains(&p.y)));
    }

    #[test]
    fn catmull_rom_short_input_unchanged() {
        assert!(catmull_rom_points(&[], 6, 0.0, 1.0).is_empty());
        let two = [Pos2::new(0.0, 1.0), Pos2::new(1.0, 2.0)];
        assert_eq!(catmull_rom_points(&two, 6, 0.0, 10.0), two.to_vec());
    }

    fn prov() -> MetricProvenance {
        MetricProvenance {
            source: SourceId(0),
            unit_tag: None,
            sampled_at_ns: 1,
            window_ns: 0,
            quality: MetricQuality::Unknown,
            contributed_by_stale: false,
        }
    }

    fn populated() -> SystemSnapshot {
        let m = |v| Metric::measured(v, prov());
        let mut s = SystemSnapshot::new_empty(1, 1);
        s.system.cpu_percent = m(42.5);
        s.system.mem_total_bytes = m(32.0 * GIB);
        s.system.mem_used_bytes = m(20.0 * GIB);
        s.system.mem_used_percent = m(62.5);
        s.system.mem_active_bytes = m(10.0 * GIB);
        s.system.mem_wired_bytes = m(4.0 * GIB);
        s.system.mem_compressed_bytes = m(2.0 * GIB);
        s.system.mem_cached_files_bytes = m(6.0 * GIB);
        s.system.mem_free_bytes = m(10.0 * GIB);
        s.system.gpu_utilization_percent = m(12.0);
        s.hardware_telemetry.thermals.max_die_celsius = m(64.0);
        s.networks.push(NetworkSnapshot {
            interface: "en0".into(),
            rx_bytes_total: m(1.0),
            tx_bytes_total: m(1.0),
            rx_packets_total: m(1.0),
            tx_packets_total: m(1.0),
            rx_bytes_per_sec: m(125_000.0),
            tx_bytes_per_sec: m(9_000.0),
        });
        for (pid, cpu) in [(10, 30.0), (11, 5.0)] {
            s.processes.push(ProcessSnapshot {
                key: ProcessKey {
                    pid,
                    creation_token_us: 0,
                    uid: None,
                },
                ppid: 1,
                name: format!("proc{pid}").into(),
                cpu_percent: m(cpu),
                phys_footprint_bytes: m(GIB),
                resident_bytes: m(GIB),
                disk_read_bytes: m(0.0),
                disk_write_bytes: m(0.0),
                exited_at_ns: None,
            });
        }
        s
    }

    /// Runs the real dashboard body for `layout` x `style` in a headless context: empty and
    /// populated snapshots, wide and narrow viewports, normal and reduced motion, 2 frames each.
    fn run_case(layout: WorkspaceLayout, style: UiStyle) {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::super::build_bundled_font_definitions());
        let mut theme = crate::theme::ThemeEngine::new();
        theme.ui_style = style;
        theme.workspace_layout = layout;
        let mut cpu_hist = CompressedHistoryGraph::new(64);
        let mut mem_hist = CompressedHistoryGraph::new(64);
        for i in 0..20 {
            cpu_hist.push_raw(f64::from(i), Some(f64::from(i) * 4.0));
            mem_hist.push_raw(f64::from(i), Some(55.0));
        }
        let empty_hist = CompressedHistoryGraph::new(8);
        for (snap, populated) in [
            (SystemSnapshot::new_empty(0, 0), false),
            (populated(), true),
        ] {
            for reduced_motion in [false, true] {
                let (tokens, spec) =
                    super::super::resolve_theme_tokens(&theme, 255, reduced_motion, false);
                for size in [Vec2::new(1280.0, 900.0), Vec2::new(360.0, 300.0)] {
                    for _frame in 0..2 {
                        let inp = DashInputs {
                            snap: &snap,
                            cpu_history: if populated { &cpu_hist } else { &empty_hist },
                            mem_history: if populated { &mem_hist } else { &empty_hist },
                            layout,
                            spec,
                            tokens: &tokens,
                            instrument: theme.effective_instrument_style(),
                            instrument_override: theme.instrument_style_override,
                            reduced_motion,
                            accent: tokens.accent,
                            top_cpu: if populated { &[0, 1] } else { &[] },
                            top_mem: if populated { &[1, 0] } else { &[] },
                            volume: populated.then_some((500.0 * GIB, 120.0 * GIB)),
                            on_battery: false,
                            npu_label: "Neural engine",
                        };
                        let raw = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            ..Default::default()
                        };
                        let mut out = ctx.run_ui(raw, |ui| {
                            egui::CentralPanel::default().show(ui, |ui| {
                                let _ = draw_dashboard_concept(ui, &inp);
                            });
                        });
                        assert!(
                            !out.shapes.is_empty(),
                            "{layout:?}/{style:?} painted nothing"
                        );
                        out.textures_delta.clear();
                    }
                }
            }
        }
    }

    #[test]
    fn console_modern_glass_renders() {
        run_case(WorkspaceLayout::InstrumentConsole, UiStyle::ModernGlass);
    }
    #[test]
    fn console_retro_renders() {
        run_case(WorkspaceLayout::InstrumentConsole, UiStyle::Retro);
    }
    #[test]
    fn console_windows_xp_renders() {
        run_case(WorkspaceLayout::InstrumentConsole, UiStyle::WindowsXp);
    }
    #[test]
    fn console_minimalist_renders() {
        run_case(WorkspaceLayout::InstrumentConsole, UiStyle::Minimalist);
    }
    #[test]
    fn bento_modern_glass_renders() {
        run_case(WorkspaceLayout::BentoStudio, UiStyle::ModernGlass);
    }
    #[test]
    fn bento_retro_renders() {
        run_case(WorkspaceLayout::BentoStudio, UiStyle::Retro);
    }
    #[test]
    fn bento_windows_xp_renders() {
        run_case(WorkspaceLayout::BentoStudio, UiStyle::WindowsXp);
    }
    #[test]
    fn bento_minimalist_renders() {
        run_case(WorkspaceLayout::BentoStudio, UiStyle::Minimalist);
    }

    #[test]
    fn monospace_family_starts_with_jetbrains_mono() {
        let fonts = super::super::build_bundled_font_definitions();
        let mono = &fonts.families[&egui::FontFamily::Monospace];
        assert_eq!(mono[0], crate::assets::BUNDLED_MONO_FONT_KEY);
    }
}
