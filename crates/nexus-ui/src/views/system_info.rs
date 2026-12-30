#![forbid(unsafe_code)]

use crate::theme::spacing::{SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION};
use crate::views::platform_cache::{
    HealthTimeTravelSelection, HealthTimeTravelState, PlatformDataCache, SysInfoCategory,
    SysInfoExportMode, SysInfoGroup,
};
use crate::views::startup::startup_scope_label;
use crate::widgets::banners::provenance_badge_label;
use crate::widgets::cards::{
    draw_striped_kv_grid, hig_amber, hig_blue, hig_card, hig_card_header,
    hig_card_header_with_pill, hig_gray, hig_green, hig_purple, hig_red, hig_status_pill,
    hig_view_header, kde_scheme_of, rgb8,
};
use crate::widgets::format::{format_bytes, format_metric_bytes, format_unix_timestamp_utc};
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use nexus_collectors_macos::system_ops::{StorageInspectorEntry, scan_wifi};
use nexus_core::{
    BottleneckSeverity, HealthLevel, HealthScoring, HostPlatform, Metric, MetricReading,
    ServiceState, SystemHardwareSummary, SystemHealthTracker, SystemSnapshot, TrendDirection,
    VolumeSpaceSummary, WirelessScanReport, format_perf_levels,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn health_level_hig_color(ui: &egui::Ui, level: HealthLevel) -> Color32 {
    match level {
        HealthLevel::Excellent | HealthLevel::Good => hig_green(ui),
        HealthLevel::Fair => hig_amber(ui),
        HealthLevel::Poor | HealthLevel::Critical => hig_red(ui),
    }
}

fn draw_health_ring_gauge(
    ui: &mut egui::Ui,
    score: f64,
    level: HealthLevel,
    trend: TrendDirection,
) {
    let size = Vec2::new(136.0, 136.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = 52.0_f32;
    let ring_col = health_level_hig_color(ui, level);

    painter.circle_stroke(
        center,
        radius,
        Stroke::new(10.0, Color32::from_rgba_unmultiplied(120, 140, 165, 42)),
    );

    let frac = (score / 100.0).clamp(0.0, 1.0) as f32;
    let steps = ((frac * 64.0).ceil() as usize).max(2);
    let start_angle = -std::f32::consts::FRAC_PI_2;
    let total_sweep = std::f32::consts::TAU * frac;
    let mut arc_pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let a = start_angle + total_sweep * t;
        arc_pts.push(Pos2::new(
            center.x + a.cos() * radius,
            center.y + a.sin() * radius,
        ));
    }
    if frac > 0.005 {
        painter.add(egui::Shape::line(
            arc_pts.clone(),
            Stroke::new(
                14.0,
                Color32::from_rgba_unmultiplied(ring_col.r(), ring_col.g(), ring_col.b(), 36),
            ),
        ));
        painter.add(egui::Shape::line(arc_pts, Stroke::new(9.0, ring_col)));
    }

    painter.text(
        center + Vec2::new(0.0, -8.0),
        egui::Align2::CENTER_CENTER,
        format!("{score:.0}"),
        crate::theme::spacing::font_semibold(28.0),
        ring_col,
    );
    painter.text(
        center + Vec2::new(0.0, 13.0),
        egui::Align2::CENTER_CENTER,
        level.as_str(),
        FontId::proportional(12.0),
        ui.visuals().text_color(),
    );
    let trend_col = match trend {
        TrendDirection::Improving => Color32::from_rgb(48, 209, 88),
        TrendDirection::Stable => Color32::from_rgb(130, 180, 240),
        TrendDirection::Degrading => Color32::from_rgb(255, 69, 58),
    };
    painter.text(
        center + Vec2::new(0.0, 27.0),
        egui::Align2::CENTER_CENTER,
        format!("Trend: {}", trend.as_str()),
        FontId::proportional(11.5),
        trend_col,
    );
}

fn bucket_composite_health(cpu: f64, mem: f64, temp: f64) -> f64 {
    let cpu_s = HealthScoring::score_cpu(cpu);
    let mem_s = HealthScoring::score_memory(mem);
    let mut weighted = cpu_s * HealthScoring::CPU_WEIGHT + mem_s * HealthScoring::MEM_WEIGHT;
    let mut total_w = HealthScoring::CPU_WEIGHT + HealthScoring::MEM_WEIGHT;
    if temp > 0.0 && temp.is_finite() {
        weighted += HealthScoring::score_thermal(temp) * HealthScoring::THERMAL_WEIGHT;
        total_w += HealthScoring::THERMAL_WEIGHT;
    }
    (weighted / total_w).clamp(0.0, 100.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HealthTrendAction {
    None,
    PinMoment(i64),
    SelectRange(i64, i64),
}

fn chart_pos_to_ts_sec(pos_x: f32, rect: Rect, points: &[(i64, f64, f64, f64)]) -> Option<i64> {
    if points.len() < 2 {
        return None;
    }
    let nx = ((pos_x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
    let idx = ((nx * ((points.len() - 1) as f32)).round() as usize).min(points.len() - 1);
    Some(points[idx].0 / 1000)
}

fn ts_sec_to_chart_x(ts_sec: i64, rect: Rect, points: &[(i64, f64, f64, f64)]) -> Option<f32> {
    let n = points.len();
    if n < 2 {
        return None;
    }
    let first_s = points[0].0 / 1000;
    let last_s = points[n - 1].0 / 1000;
    if ts_sec <= first_s {
        return Some(rect.min.x);
    }
    if ts_sec >= last_s {
        return Some(rect.max.x);
    }
    for i in 0..(n - 1) {
        let t0 = points[i].0 / 1000;
        let t1 = points[i + 1].0 / 1000;
        if ts_sec >= t0 && ts_sec <= t1 {
            let frac = if t1 > t0 {
                (ts_sec - t0) as f32 / (t1 - t0) as f32
            } else {
                0.0
            };
            let nx = ((i as f32) + frac.clamp(0.0, 1.0)) / ((n - 1) as f32);
            return Some(rect.min.x + nx * rect.width());
        }
    }
    Some(rect.max.x)
}

fn draw_health_trend_sparkline(
    ui: &mut egui::Ui,
    points: &[(i64, f64, f64, f64)],
    live_tracker: &SystemHealthTracker,
    time_travel: &mut HealthTimeTravelState,
    accent: Color32,
) -> HealthTrendAction {
    let health_col = Color32::from_rgb(48, 209, 88);
    let cpu_col = Color32::from_rgb(255, 214, 10);
    let mem_col = Color32::from_rgb(10, 132, 255);
    let label_col = if ui.visuals().dark_mode {
        Color32::from_gray(210)
    } else {
        Color32::from_gray(55)
    };

    // Dedicated legend row above the chart so high-value curves (e.g. 90-100%
    // Health) never collide with legend text.
    if points.len() >= 2 {
        let n = points.len();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (dot_col, name) in [(health_col, "Health"), (cpu_col, "CPU%"), (mem_col, "Mem%")] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 3.5, dot_col);
                    ui.label(
                        RichText::new(name)
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(label_col),
                    );
                });
            }
            ui.label(
                RichText::new(format!("SQLite Buckets: {n} · Click=Pin, Drag=Range"))
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
        });
        ui.add_space(4.0);
    } else if live_tracker.points().len() >= 2 {
        let n = live_tracker.points().len();
        ui.label(
            RichText::new(format!(
                "Live Session Health Trajectory ({n} samples · Ref: 70/90)"
            ))
            .font(FontId::proportional(TEXT_CAPTION))
            .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(4.0);
    }

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(160.0), 96.0),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    let kde = kde_scheme_of(ui.ctx());
    let canvas_bg =
        kde.map(|s| rgb8(s.view.background_normal))
            .unwrap_or(if ui.visuals().dark_mode {
                Color32::from_rgb(10, 14, 20)
            } else {
                Color32::from_rgb(244, 247, 252)
            });
    let canvas_border = kde
        .map(|s| rgb8(s.separator(0.2)))
        .unwrap_or(if ui.visuals().dark_mode {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 26)
        });
    painter.rect_filled(rect, CornerRadius::same(6), canvas_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, canvas_border),
        StrokeKind::Inside,
    );

    let plot_pad_y = 6.0_f32;
    let plot_top = rect.min.y + plot_pad_y;
    let plot_bottom = rect.max.y - plot_pad_y;
    let plot_h = (plot_bottom - plot_top).max(1.0);

    // 70 and 90 health threshold reference lines
    for (ref_val, col) in [
        (70.0_f32, Color32::from_rgba_unmultiplied(255, 214, 10, 65)),
        (90.0_f32, Color32::from_rgba_unmultiplied(48, 209, 88, 65)),
    ] {
        let ry = plot_bottom - (ref_val / 100.0) * plot_h;
        painter.line_segment(
            [Pos2::new(rect.min.x, ry), Pos2::new(rect.max.x, ry)],
            Stroke::new(1.0, col),
        );
    }

    let mut action = HealthTrendAction::None;

    if points.len() >= 2 {
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.drag_started()
            && let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(ts) = chart_pos_to_ts_sec(pos.x, rect, points)
        {
            time_travel.drag_anchor_ts = Some(ts);
            time_travel.drag_current_ts = Some(ts);
        }
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(ts) = chart_pos_to_ts_sec(pos.x, rect, points)
        {
            if time_travel.drag_anchor_ts.is_none() {
                time_travel.drag_anchor_ts = Some(ts);
            }
            time_travel.drag_current_ts = Some(ts);
        }
        if resp.drag_stopped() {
            let anchor = time_travel.drag_anchor_ts.take();
            let current = time_travel.drag_current_ts.take();
            if let (Some(a), Some(b)) = (anchor, current) {
                action = if a != b {
                    HealthTrendAction::SelectRange(a, b)
                } else {
                    HealthTrendAction::PinMoment(a)
                };
            }
        } else if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
            && let Some(ts) = chart_pos_to_ts_sec(pos.x, rect, points)
        {
            action = HealthTrendAction::PinMoment(ts);
        }

        let n = points.len();
        let mut health_pts = Vec::with_capacity(n);
        let mut cpu_pts = Vec::with_capacity(n);
        let mut mem_pts = Vec::with_capacity(n);
        for (idx, &(_ts, cpu, mem, temp)) in points.iter().enumerate() {
            let nx = (idx as f32) / ((n - 1) as f32);
            let x = rect.min.x + nx * rect.width();
            let hs = bucket_composite_health(cpu, mem, temp);
            health_pts.push(Pos2::new(x, plot_bottom - (hs as f32 / 100.0) * plot_h));
            cpu_pts.push(Pos2::new(
                x,
                plot_bottom - (cpu.clamp(0.0, 100.0) as f32 / 100.0) * plot_h,
            ));
            mem_pts.push(Pos2::new(
                x,
                plot_bottom - (mem.clamp(0.0, 100.0) as f32 / 100.0) * plot_h,
            ));
        }

        // Draw active drag preview band or committed historical range/pin overlay
        let active_band = match (time_travel.drag_anchor_ts, time_travel.drag_current_ts) {
            (Some(a), Some(b)) => Some((a.min(b), a.max(b))),
            _ => match time_travel.selection {
                HealthTimeTravelSelection::Range { from_ts, to_ts } => Some((from_ts, to_ts)),
                _ => None,
            },
        };
        if let Some((from_ts, to_ts)) = active_band
            && let (Some(x0), Some(x1)) = (
                ts_sec_to_chart_x(from_ts, rect, points),
                ts_sec_to_chart_x(to_ts, rect, points),
            )
        {
            let band_min = x0.min(x1);
            let band_max = x0.max(x1).max(band_min + 2.0);
            let band_rect = Rect::from_min_max(
                Pos2::new(band_min, rect.min.y),
                Pos2::new(band_max, rect.max.y),
            );
            painter.rect_filled(
                band_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44),
            );
            let edge_stroke = Stroke::new(1.5, accent);
            painter.line_segment(
                [
                    Pos2::new(band_min, rect.min.y),
                    Pos2::new(band_min, rect.max.y),
                ],
                edge_stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(band_max, rect.min.y),
                    Pos2::new(band_max, rect.max.y),
                ],
                edge_stroke,
            );
        } else if let HealthTimeTravelSelection::PinnedMoment {
            target_ts,
            resolved_bucket_ts,
        } = time_travel.selection
        {
            let pin_ts = resolved_bucket_ts.unwrap_or(target_ts);
            if let Some(px) = ts_sec_to_chart_x(pin_ts, rect, points) {
                painter.line_segment(
                    [Pos2::new(px, rect.min.y), Pos2::new(px, rect.max.y)],
                    Stroke::new(2.0, accent),
                );
                painter.circle_filled(Pos2::new(px, rect.min.y + 5.0), 3.5, accent);
            }
        }

        painter.add(egui::Shape::line(mem_pts, Stroke::new(1.3, mem_col)));
        painter.add(egui::Shape::line(cpu_pts, Stroke::new(1.3, cpu_col)));
        painter.add(egui::Shape::line(health_pts, Stroke::new(2.0, health_col)));
        if let Some(hover) = resp.hover_pos()
            && rect.contains(hover)
        {
            let nx = ((hover.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
            let idx = ((nx * ((n - 1) as f32)).round() as usize).min(n - 1);
            let (ts_ms, cpu, mem, temp) = points[idx];
            let hs = bucket_composite_health(cpu, mem, temp);
            let hx = rect.min.x + (idx as f32 / (n - 1) as f32) * rect.width();
            painter.line_segment(
                [Pos2::new(hx, rect.min.y), Pos2::new(hx, rect.max.y)],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 240, 255, 110)),
            );
            let ts_label = format_unix_timestamp_utc(ts_ms / 1000);
            resp.on_hover_text(format!(
                "{ts_label} | Health {hs:.1}/100 | CPU {cpu:.1}% | Mem {mem:.1}% | Temp {temp:.1} C\nClick to pin moment or drag to inspect window"
            ));
        }
    } else if live_tracker.points().len() >= 2 {
        let live = live_tracker.points();
        let n = live.len();
        let mut pts = Vec::with_capacity(n);
        for (idx, &(_ts, score)) in live.iter().enumerate() {
            let nx = (idx as f32) / ((n - 1) as f32);
            pts.push(Pos2::new(
                rect.min.x + nx * rect.width(),
                plot_bottom - (score.clamp(0.0, 100.0) as f32 / 100.0) * plot_h,
            ));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(2.0, accent)));
    } else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Collecting telemetry trend samples...",
            FontId::proportional(12.0),
            label_col,
        );
    }

    action
}

fn format_uptime_hms(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "Unavailable".to_string();
    }
    let total = secs as u64;
    let days = total / 86_400;
    let hours = (total % 86_400) / 3600;
    let mins = (total % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours:02}h {mins:02}m")
    } else {
        format!("{hours:02}h {mins:02}m")
    }
}

pub(crate) fn measured_val_f64(m: &Metric<f64>) -> f64 {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => value.max(0.0),
        _ => 0.0,
    }
}

fn append_sysinfo_hardware_section(
    out: &mut String,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
) {
    use std::fmt::Write;
    let uptime_str = match snap.system.uptime_seconds.reading {
        MetricReading::Measured { value, .. } => format_uptime_hms(value),
        _ => snap.system.uptime_seconds.format_with_unit(0, "s"),
    };
    let tier_summary = if !hw.perf_levels.is_empty() {
        format_perf_levels(&hw.perf_levels)
    } else if !snap.system.perf_levels.is_empty() {
        format_perf_levels(&snap.system.perf_levels)
    } else if hw.p_cores > 0 || hw.e_cores > 0 {
        format!("{}P + {}E", hw.p_cores, hw.e_cores)
    } else {
        format!("{} logical", hw.logical_cores)
    };
    let l3_text = if hw.l3_cache_kb == 0 && hw.architecture.eq_ignore_ascii_case("arm64") {
        "System Level Cache (Unified)".to_string()
    } else {
        format!("{} KiB", hw.l3_cache_kb)
    };

    let _ = writeln!(out, "=== HOST & OS ===");
    let _ = writeln!(out, "Hostname: {}", hw.hostname);
    let _ = writeln!(
        out,
        "OS: {} {} ({})",
        hw.os_name, hw.os_version, hw.architecture
    );
    let _ = writeln!(
        out,
        "Firmware / Model: {}",
        if hw.firmware_version.is_empty() {
            "Unavailable"
        } else {
            hw.firmware_version.as_str()
        }
    );
    let _ = writeln!(out, "Uptime: {uptime_str}");
    let _ = writeln!(out);

    let _ = writeln!(out, "=== PROCESSOR & TOPOLOGY ===");
    let _ = writeln!(out, "Chip: {}", hw.chip_model);
    let _ = writeln!(
        out,
        "Cores: {} physical / {} logical ({tier_summary})",
        hw.physical_cores, hw.logical_cores
    );
    let _ = writeln!(out, "L2 Cache: {} KiB", hw.l2_cache_kb);
    let _ = writeln!(out, "L3 / SLC Cache: {l3_text}");
    let _ = writeln!(
        out,
        "CPU Load (Total / User / System): {} / {} / {}",
        snap.system.cpu_percent.format_with_unit(1, "%"),
        snap.system.cpu_user_percent.format_with_unit(1, "%"),
        snap.system.cpu_kernel_percent.format_with_unit(1, "%"),
    );
    let _ = writeln!(
        out,
        "Load Average (1m / 5m / 15m): {} / {} / {}",
        snap.system.load_avg_1m.format_with_unit(2, ""),
        snap.system.load_avg_5m.format_with_unit(2, ""),
        snap.system.load_avg_15m.format_with_unit(2, ""),
    );
    let _ = writeln!(out);
}

fn append_sysinfo_memory_section(
    out: &mut String,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== MEMORY ===");
    let _ = writeln!(out, "Installed RAM: {}", format_bytes(hw.total_ram_bytes));
    let _ = writeln!(
        out,
        "Used / Pressure: {} ({} used, {} pressure)",
        format_metric_bytes(&snap.system.mem_used_bytes),
        snap.system.mem_used_percent.format_with_unit(1, "%"),
        snap.system.system_pressure_percent.format_with_unit(1, "%"),
    );
    let _ = writeln!(
        out,
        "Active: {} | Wired: {} | Compressed: {} | Cached: {} | Free: {}",
        format_metric_bytes(&snap.system.mem_active_bytes),
        format_metric_bytes(&snap.system.mem_wired_bytes),
        format_metric_bytes(&snap.system.mem_compressed_bytes),
        format_metric_bytes(&snap.system.mem_cached_files_bytes),
        format_metric_bytes(&snap.system.mem_free_bytes),
    );
    let _ = writeln!(
        out,
        "Swap Used: {} / {} ({})",
        format_metric_bytes(&snap.system.swap_used_bytes),
        format_metric_bytes(&snap.system.swap_total_bytes),
        snap.system.swap_used_percent.format_with_unit(1, "%"),
    );
    let _ = writeln!(out);
}

fn append_sysinfo_graphics_section(
    out: &mut String,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== GRAPHICS & ANE ===");
    let gpu_label = if !snap.system.gpu_model.is_empty()
        && snap.system.gpu_model != "Windows Display Adapter"
    {
        snap.system.gpu_model.as_str()
    } else {
        hw.gpu_model.as_str()
    };
    let sp = &snap.hardware_telemetry.soc_power;
    let _ = writeln!(
        out,
        "GPU: {} ({})",
        gpu_label,
        hw.gpu_cores
            .map_or_else(|| "cores N/A".to_string(), |c| format!("{c} cores"))
    );
    let _ = writeln!(
        out,
        "GPU Utilization / Clock: {} @ {}",
        snap.system.gpu_utilization_percent.format_with_unit(1, "%"),
        sp.gpu_clock_mhz.format_with_unit(0, "MHz"),
    );
    let _ = writeln!(
        out,
        "GPU Memory (In-Use / Allocated): {} / {}",
        format_metric_bytes(&snap.system.gpu_in_use_memory_bytes),
        format_metric_bytes(&snap.system.gpu_alloc_memory_bytes),
    );
    let _ = writeln!(
        out,
        "ANE Residency / Power: {} / {}",
        sp.ane_active_residency_percent.format_with_unit(1, "%"),
        sp.ane_watts.format_with_unit(2, "W"),
    );
    let _ = writeln!(out);
}

fn append_sysinfo_storage_section(
    out: &mut String,
    storage_inspector: &[StorageInspectorEntry],
    volumes: &[VolumeSpaceSummary],
) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== STORAGE & SMART ===");
    if storage_inspector.is_empty() && volumes.is_empty() {
        let _ = writeln!(out, "No storage volumes reported.");
    } else {
        for dev in storage_inspector {
            let _ = writeln!(
                out,
                "Device {} [{}] ({}) | SMART: {} | Mount: {} | {} free / {}",
                dev.model_name,
                dev.bsd_name,
                dev.protocol,
                dev.smart_status,
                dev.mount_point.as_deref().unwrap_or("-"),
                format_bytes(dev.available_bytes),
                format_bytes(dev.total_bytes),
            );
        }
        for v in volumes {
            let _ = writeln!(
                out,
                "Volume {} ({}) | {} free / {}",
                v.mount_point,
                v.filesystem,
                format_metric_bytes(&v.available_bytes),
                format_metric_bytes(&v.total_bytes),
            );
        }
    }
    let _ = writeln!(out);
}

fn append_sysinfo_network_section(out: &mut String, snap: &SystemSnapshot) {
    use std::fmt::Write;
    let _ = writeln!(out, "=== NETWORK ===");
    if snap.networks.is_empty() {
        let _ = writeln!(out, "No active network interfaces reported.");
    } else {
        for net in &snap.networks {
            let _ = writeln!(
                out,
                "{}: Rx {}/s | Tx {}/s | Total Rx {} / Tx {}",
                net.interface,
                format_metric_bytes(&net.rx_bytes_per_sec),
                format_metric_bytes(&net.tx_bytes_per_sec),
                format_metric_bytes(&net.rx_bytes_total),
                format_metric_bytes(&net.tx_bytes_total),
            );
        }
    }
    let _ = writeln!(out);
}

fn append_sysinfo_provenance_section(out: &mut String, snap: &SystemSnapshot) {
    use std::fmt::Write;
    let sp = &snap.hardware_telemetry.soc_power;
    let _ = writeln!(out, "=== SENSOR PROVENANCE ===");
    let _ = writeln!(
        out,
        "CPU: {} ({})",
        provenance_badge_label(
            snap,
            snap.system.cpu_percent.provenance.source,
            "Mach + IOReport"
        ),
        snap.source_name(snap.system.cpu_percent.provenance.source)
    );
    let _ = writeln!(
        out,
        "Memory: {} ({})",
        provenance_badge_label(
            snap,
            snap.system.mem_used_percent.provenance.source,
            "Mach vm_statistics64"
        ),
        snap.source_name(snap.system.mem_used_percent.provenance.source)
    );
    let _ = writeln!(
        out,
        "GPU: {} ({})",
        provenance_badge_label(
            snap,
            snap.system.gpu_utilization_percent.provenance.source,
            "IOReport GPU"
        ),
        snap.source_name(snap.system.gpu_utilization_percent.provenance.source)
    );
    let _ = writeln!(
        out,
        "Power / ANE: {} ({})",
        provenance_badge_label(snap, sp.package_watts.provenance.source, "IOReport Energy"),
        snap.source_name(sp.package_watts.provenance.source)
    );
    let _ = writeln!(
        out,
        "Thermals: {} ({})",
        provenance_badge_label(
            snap,
            snap.hardware_telemetry
                .thermals
                .max_die_celsius
                .provenance
                .source,
            "AppleSMC"
        ),
        snap.source_name(
            snap.hardware_telemetry
                .thermals
                .max_die_celsius
                .provenance
                .source
        )
    );
    if let Some(d) = snap.disks.first() {
        let _ = writeln!(
            out,
            "Disks: {} ({})",
            provenance_badge_label(
                snap,
                d.read_bytes_per_sec.provenance.source,
                "IOKit BlockStorage"
            ),
            snap.source_name(d.read_bytes_per_sec.provenance.source)
        );
    }
    if let Some(n) = snap.networks.first() {
        let _ = writeln!(
            out,
            "Network: {} ({})",
            provenance_badge_label(
                snap,
                n.rx_bytes_per_sec.provenance.source,
                "sysctl / if_data"
            ),
            snap.source_name(n.rx_bytes_per_sec.provenance.source)
        );
    }
}

/// Formats a structured plain-text system hardware, telemetry, and provenance report.
pub fn format_system_info_report(
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    volumes: &[VolumeSpaceSummary],
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(2048);
    let _ = writeln!(out, "Nexus System Information Report");
    let _ = writeln!(out, "Snapshot Generation: {}", snap.generation);
    let _ = writeln!(out);

    append_sysinfo_hardware_section(&mut out, snap, hw);
    append_sysinfo_memory_section(&mut out, snap, hw);
    append_sysinfo_graphics_section(&mut out, snap, hw);
    append_sysinfo_storage_section(&mut out, storage_inspector, volumes);
    append_sysinfo_network_section(&mut out, snap);
    append_sysinfo_provenance_section(&mut out, snap);
    out
}

/// Formats a single System Info category into a plain-text report.
pub fn format_system_info_category_report(
    category: SysInfoCategory,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    cache: &PlatformDataCache,
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "Nexus System Information — {}", category.label());
    let _ = writeln!(out, "Snapshot Generation: {}", snap.generation);
    let _ = writeln!(out);

    match category {
        SysInfoCategory::HardwareOverview => append_sysinfo_hardware_section(&mut out, snap, hw),
        SysInfoCategory::Memory => append_sysinfo_memory_section(&mut out, snap, hw),
        SysInfoCategory::GraphicsDisplays => append_sysinfo_graphics_section(&mut out, snap, hw),
        SysInfoCategory::Storage => {
            append_sysinfo_storage_section(&mut out, storage_inspector, &cache.volumes);
        }
        SysInfoCategory::PowerThermals => {
            let sp = &snap.hardware_telemetry.soc_power;
            let th = &snap.hardware_telemetry.thermals;
            let _ = writeln!(out, "=== POWER & THERMALS ===");
            let _ = writeln!(
                out,
                "Package Power: {} | System Input: {}",
                sp.package_watts.format_with_unit(2, "W"),
                sp.system_power_in_watts.format_with_unit(2, "W")
            );
            let _ = writeln!(
                out,
                "Rails (CPU / GPU / ANE / DRAM): {} / {} / {} / {}",
                sp.cpu_watts.format_with_unit(2, "W"),
                sp.gpu_watts.format_with_unit(2, "W"),
                sp.ane_watts.format_with_unit(2, "W"),
                sp.dram_watts.format_with_unit(2, "W"),
            );
            let _ = writeln!(
                out,
                "Max Die Temp: {} | Warning Level: {}",
                th.max_die_celsius.format_with_unit(1, "C"),
                th.warning_level.format_with_unit(0, "")
            );
            for s in &th.sensors {
                let _ = writeln!(
                    out,
                    "Sensor {}: {}",
                    s.name,
                    s.celsius.format_with_unit(1, "C")
                );
            }
        }
        SysInfoCategory::Wifi => {
            let _ = writeln!(out, "=== WI-FI ===");
            if let Some(ref rep) = cache.wifi_report {
                let _ = writeln!(
                    out,
                    "Interface: {} | Connected SSID: {}",
                    rep.interface,
                    rep.connected_ssid.as_deref().unwrap_or("None / Redacted")
                );
                for n in &rep.networks {
                    let _ = writeln!(
                        out,
                        "SSID {} | {} Ch {} | RSSI {} | Noise {} | {}",
                        n.ssid,
                        n.band.as_str(),
                        n.channel,
                        n.rssi_dbm.format_with_unit(0, "dBm"),
                        n.noise_dbm.format_with_unit(0, "dBm"),
                        n.security
                    );
                }
            } else {
                let _ = writeln!(out, "No Wi-Fi scan report cached yet.");
            }
        }
        SysInfoCategory::EthernetInterfaces => {
            let _ = writeln!(
                out,
                "Primary IP: {} | Subnet: {}",
                cache.primary_ip.as_deref().unwrap_or("Unavailable"),
                cache.subnet_input
            );
            append_sysinfo_network_section(&mut out, snap);
        }
        SysInfoCategory::OsHealthDiagnosis => {
            let health = HealthScoring::evaluate_snapshot(snap);
            let _ = writeln!(out, "=== OS & HEALTH DIAGNOSIS ===");
            let _ = writeln!(
                out,
                "Host: {} | OS: {} {} ({})",
                hw.hostname, hw.os_name, hw.os_version, hw.architecture
            );
            let _ = writeln!(
                out,
                "System Health: {:.0}/100 ({})",
                health.overall_score,
                health.overall_level.as_str()
            );
            let _ = writeln!(
                out,
                "Diagnosis: {} — {}",
                health.bottleneck.headline, health.bottleneck.explanation
            );
            for sub in [
                &health.cpu,
                &health.memory,
                &health.disk,
                &health.gpu,
                &health.thermal,
            ] {
                let _ = writeln!(
                    out,
                    "Subsystem {}: {} — {}",
                    sub.name,
                    sub.score
                        .map_or_else(|| "N/A".to_string(), |v| format!("{v:.0}/100")),
                    sub.summary
                );
            }
        }
        SysInfoCategory::StartupServices => {
            let _ = writeln!(out, "=== STARTUP & SERVICES ===");
            let _ = writeln!(
                out,
                "Startup Items: {} ({} enabled) | Services: {} ({} running)",
                cache.startup_items.len(),
                cache.startup_items.iter().filter(|i| i.is_enabled).count(),
                cache.services.len(),
                cache
                    .services
                    .iter()
                    .filter(|s| s.state == ServiceState::Running)
                    .count()
            );
            for i in cache.startup_items.iter().take(40) {
                let _ = writeln!(
                    out,
                    "[Startup] {} ({}) -> {}",
                    i.name,
                    if i.is_enabled { "Enabled" } else { "Disabled" },
                    i.command
                );
            }
            for s in cache.services.iter().take(40) {
                let _ = writeln!(
                    out,
                    "[Service] {} ({}) PID={}",
                    s.name,
                    s.state.as_str(),
                    s.pid.map_or_else(|| "-".to_string(), |p| p.to_string())
                );
            }
        }
        SysInfoCategory::Applications => {
            let _ = writeln!(out, "=== APPLICATIONS ===");
            let _ = writeln!(
                out,
                "Installed Applications: {}",
                cache.installed_apps.len()
            );
            for a in cache.installed_apps.iter().take(80) {
                let _ = writeln!(
                    out,
                    "{} (v{}) | {} | {}",
                    a.name,
                    a.version,
                    a.size_bytes
                        .map_or_else(|| "Unknown".to_string(), format_bytes),
                    a.bundle_id
                );
            }
        }
    }
    out
}

/// Formats a full Nexus diagnostics bundle combining System Info, Health Diagnosis, and Provider Provenance.
pub fn format_nexus_diagnostics_report(
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    cache: &PlatformDataCache,
) -> String {
    use std::fmt::Write;
    let mut out = format_system_info_report(snap, hw, storage_inspector, &cache.volumes);
    let health = HealthScoring::evaluate_snapshot(snap);
    let _ = writeln!(out);
    let _ = writeln!(out, "=== HEALTH & BOTTLENECK DIAGNOSTICS ===");
    let _ = writeln!(
        out,
        "Score: {:.0}/100 ({}) | Trend: {}",
        health.overall_score,
        health.overall_level.as_str(),
        cache.health_tracker.trend().as_str()
    );
    let _ = writeln!(
        out,
        "Bottleneck: {} — {}",
        health.bottleneck.headline, health.bottleneck.explanation
    );
    let _ = writeln!(
        out,
        "Coherence Contract: {} (clamped={}, unavailable={}, dedup={})",
        snap.first_coherence_fault().unwrap_or("Passed"),
        snap.coherence_repairs.percentages_clamped,
        snap.coherence_repairs.marked_unavailable,
        snap.coherence_repairs.duplicate_rows_dropped
    );
    let _ = writeln!(out, "=== PROVIDER HEALTH ===");
    for ph in &snap.provider_health {
        let _ = writeln!(
            out,
            "{}: {:?} (failures={}, err={})",
            ph.id,
            ph.state,
            ph.consecutive_failures,
            ph.last_error.as_deref().unwrap_or("none")
        );
    }
    out
}

/// Builds `(content, suggested_filename)` for the requested `SysInfoExportMode`.
pub fn format_system_info_export(
    mode: SysInfoExportMode,
    category: SysInfoCategory,
    snap: &SystemSnapshot,
    hw: &SystemHardwareSummary,
    storage_inspector: &[StorageInspectorEntry],
    cache: &PlatformDataCache,
) -> (String, String) {
    match mode {
        SysInfoExportMode::SelectedCategory => (
            format_system_info_category_report(category, snap, hw, storage_inspector, cache),
            format!("nexus-sysinfo-{}.txt", category.slug()),
        ),
        SysInfoExportMode::AllCategories => (
            format_system_info_report(snap, hw, storage_inspector, &cache.volumes),
            "nexus-system-info.txt".to_string(),
        ),
        SysInfoExportMode::NexusDiagnostics => (
            format_nexus_diagnostics_report(snap, hw, storage_inspector, cache),
            "nexus-diagnostics.txt".to_string(),
        ),
    }
}

/// Renders the System Information & Health view as a master-detail layout with a ~210px left
/// category rail (`Hardware`, `Network`, `Software`) and a clean right detail canvas.
/// Returns `Some((content, filename))` when the user triggers a `.txt` export.
#[allow(clippy::too_many_arguments)]
pub fn draw_system_info_and_health_view(
    ui: &mut egui::Ui,
    snap: &SystemSnapshot,
    cache: &mut PlatformDataCache,
    storage_inspector: &[StorageInspectorEntry],
    active_category: &mut SysInfoCategory,
    wifi_slot: &Arc<Mutex<Option<WirelessScanReport>>>,
    accent: Color32,
) -> Option<(String, String)> {
    cache.poll_async_workers();
    cache.ensure_volumes();
    cache.refresh_health_trends();
    let hw = cache.ensure_hardware().clone();
    let plat = HostPlatform::current();
    let mut export_request: Option<(String, String)> = None;

    if let Some((_, _, at)) = &cache.sysinfo_export_status
        && at.elapsed() > Duration::from_secs(6)
    {
        cache.sysinfo_export_status = None;
    }

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            hig_view_header(
                ui,
                "System Information",
                "Hardware profile, network interfaces, OS health diagnostics, and installed software inventory.",
                accent,
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            ui.menu_button("Export...", |ui| {
                for mode in [
                    SysInfoExportMode::SelectedCategory,
                    SysInfoExportMode::AllCategories,
                    SysInfoExportMode::NexusDiagnostics,
                ] {
                    if ui.button(mode.label()).clicked() {
                        export_request = Some(format_system_info_export(
                            mode,
                            *active_category,
                            snap,
                            &hw,
                            storage_inspector,
                            cache,
                        ));
                        ui.close();
                    }
                }
            });
            if ui.button("Copy Report").clicked() {
                let report = format_system_info_report(snap, &hw, storage_inspector, &cache.volumes);
                ui.ctx().copy_text(report);
                cache.sysinfo_export_status = Some((
                    "Copied report to clipboard.".to_string(),
                    false,
                    Instant::now(),
                ));
            }
            if let Some((msg, is_err, _)) = &cache.sysinfo_export_status {
                let col = if *is_err { hig_red(ui) } else { hig_green(ui) };
                hig_status_pill(ui, msg, col);
            }
        });
    });

    let host_prov = match plat {
        HostPlatform::MacOs => "sysctl + IOKit",
        HostPlatform::Windows => "Win32 / WMI",
        HostPlatform::Linux => "procfs / sysfs",
    };
    let cpu_prov = provenance_badge_label(
        snap,
        snap.system.cpu_percent.provenance.source,
        "Mach + IOReport",
    );
    let mem_prov = provenance_badge_label(
        snap,
        snap.system.mem_used_percent.provenance.source,
        "Mach vm_statistics64",
    );
    let gpu_prov = provenance_badge_label(
        snap,
        snap.system.gpu_utilization_percent.provenance.source,
        "IOReport GPU",
    );
    let disk_prov = snap.disks.first().map_or("IOKit BlockStorage", |d| {
        provenance_badge_label(
            snap,
            d.read_bytes_per_sec.provenance.source,
            "IOKit BlockStorage",
        )
    });
    let net_prov = snap.networks.first().map_or("sysctl / if_data", |n| {
        provenance_badge_label(
            snap,
            n.rx_bytes_per_sec.provenance.source,
            "sysctl / if_data",
        )
    });
    let power_prov = provenance_badge_label(
        snap,
        snap.hardware_telemetry
            .soc_power
            .package_watts
            .provenance
            .source,
        "IOReport Energy",
    );

    let content_h = (ui.available_height() - 4.0).max(240.0);
    let avail_w = ui.available_width().max(440.0);
    let rail_w = 210.0_f32.min((avail_w * 0.34).max(175.0));

    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, content_h),
        egui::Layout::left_to_right(egui::Align::TOP),
        |ui| {
            // Left ~210px Category Rail (matching Performance master-detail style)
            ui.allocate_ui_with_layout(
                Vec2::new(rail_w, content_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("sysinfo_category_rail_scroll")
                        .max_height(content_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_min_width(rail_w);
                            for group in SysInfoGroup::ALL {
                                ui.add_space(SPACE_XS);
                                ui.label(
                                    RichText::new(group.label().to_ascii_uppercase())
                                        .font(FontId::proportional(11.0))
                                        .strong()
                                        .color(ui.visuals().weak_text_color()),
                                );
                                ui.add_space(3.0);
                                for &cat in group.categories() {
                                    let selected = *active_category == cat;
                                    let fill = if selected {
                                        Color32::from_rgba_unmultiplied(
                                            accent.r(),
                                            accent.g(),
                                            accent.b(),
                                            if ui.visuals().dark_mode { 38 } else { 26 },
                                        )
                                    } else {
                                        ui.visuals().extreme_bg_color
                                    };
                                    let stroke = if selected {
                                        Stroke::new(
                                            1.25,
                                            Color32::from_rgba_unmultiplied(
                                                accent.r(),
                                                accent.g(),
                                                accent.b(),
                                                160,
                                            ),
                                        )
                                    } else {
                                        ui.visuals().widgets.noninteractive.bg_stroke
                                    };
                                    let resp = egui::Frame::new()
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 7))
                                        .show(ui, |ui| {
                                            ui.set_min_width((rail_w - 22.0).max(140.0));
                                            ui.horizontal(|ui| {
                                                let (dot_rect, _) = ui.allocate_exact_size(
                                                    Vec2::new(6.0, 14.0),
                                                    egui::Sense::hover(),
                                                );
                                                if selected {
                                                    ui.painter().rect_filled(
                                                        dot_rect,
                                                        CornerRadius::same(3),
                                                        accent,
                                                    );
                                                } else {
                                                    ui.painter().circle_filled(
                                                        dot_rect.center(),
                                                        3.0,
                                                        ui.visuals().weak_text_color(),
                                                    );
                                                }
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(cat.label())
                                                            .font(FontId::proportional(TEXT_BODY))
                                                            .strong()
                                                            .color(if selected {
                                                                ui.visuals().strong_text_color()
                                                            } else {
                                                                ui.visuals().text_color()
                                                            }),
                                                    )
                                                    .truncate(),
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        *active_category = cat;
                                    }
                                    ui.add_space(SPACE_XS);
                                }
                            }
                        });
                },
            );

            ui.add_space(SPACE_SM);

            // Right Detail Canvas
            let detail_w = ui.available_width().max(260.0);
            ui.allocate_ui_with_layout(
                Vec2::new(detail_w, content_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("sysinfo_detail_canvas_scroll")
                        .max_height(content_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_min_width((detail_w - 6.0).max(240.0));
                            match *active_category {
                                SysInfoCategory::HardwareOverview => {
                                    let uptime_str = match snap.system.uptime_seconds.reading {
                                        MetricReading::Measured { value, .. } => {
                                            format_uptime_hms(value)
                                        }
                                        _ => snap.system.uptime_seconds.format_with_unit(0, "s"),
                                    };
                                    let tier_summary = if !hw.perf_levels.is_empty() {
                                        format_perf_levels(&hw.perf_levels)
                                    } else {
                                        format!("{}P + {}E", hw.p_cores, hw.e_cores)
                                    };
                                    let l3_text = if hw.l3_cache_kb == 0
                                        && hw.architecture.eq_ignore_ascii_case("arm64")
                                    {
                                        "System Level Cache (Unified)".to_string()
                                    } else {
                                        format!("{} KiB", hw.l3_cache_kb)
                                    };
                                    let startup_disk_summary = if let Some(dev) = storage_inspector
                                        .iter()
                                        .find(|s| s.mount_point.as_deref() == Some("/") || s.is_internal)
                                        .or_else(|| storage_inspector.first())
                                    {
                                        format!(
                                            "{} ({} free)",
                                            format_bytes(dev.total_bytes),
                                            format_bytes(dev.available_bytes)
                                        )
                                    } else if let Some(vol) = cache
                                        .volumes
                                        .iter()
                                        .find(|v| v.mount_point == "/")
                                        .or_else(|| cache.volumes.first())
                                    {
                                        format!(
                                            "{} ({} free)",
                                            format_metric_bytes(&vol.total_bytes),
                                            format_metric_bytes(&vol.available_bytes)
                                        )
                                    } else {
                                        "Measuring...".to_string()
                                    };
                                    let sp = &snap.hardware_telemetry.soc_power;

                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Hardware Overview",
                                            &format!("{} · {} {}", hw.hostname, hw.os_name, hw.os_version),
                                            host_prov,
                                            hig_gray(ui),
                                        );
                                        let proc_str = if plat.is_macos() {
                                            format!("{} ({} cores: {})", hw.chip_model, hw.physical_cores, tier_summary)
                                        } else {
                                            format!("{} ({} physical / {} logical threads)", hw.chip_model, hw.physical_cores, hw.logical_cores)
                                        };
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_hw_overview_grid",
                                            &[
                                                ("Model / Firmware", if hw.firmware_version.is_empty() { "Unavailable".into() } else { hw.firmware_version.to_string() }),
                                                ("Processor", proc_str),
                                                ("Memory", format!("{} {}", format_bytes(hw.total_ram_bytes), if plat.is_macos() { "Unified" } else { "Physical RAM" })),
                                                ("Startup Disk", startup_disk_summary),
                                                ("Architecture", hw.architecture.to_string()),
                                                ("L2 / L3 Cache", format!("{} KiB / {}", hw.l2_cache_kb, l3_text)),
                                                ("Uptime", uptime_str),
                                            ],
                                        );
                                    });
                                    ui.add_space(SPACE_SM);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Processor Activity & Clusters",
                                            "Live CPU load distribution and cluster operating clocks.",
                                            cpu_prov,
                                            hig_blue(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_hw_cpu_grid",
                                            &[
                                                ("Total / User / System", format!("{} / {} / {}", snap.system.cpu_percent.format_with_unit(1, "%"), snap.system.cpu_user_percent.format_with_unit(1, "%"), snap.system.cpu_kernel_percent.format_with_unit(1, "%"))),
                                                ("Load Average (1m / 5m / 15m)", format!("{} / {} / {}", snap.system.load_avg_1m.format_with_unit(2, ""), snap.system.load_avg_5m.format_with_unit(2, ""), snap.system.load_avg_15m.format_with_unit(2, ""))),
                                                ("P-Cluster Clock / Residency", format!("{} · {}", sp.p_cluster_mhz.format_with_unit(0, "MHz"), sp.p_cluster_active_residency_percent.format_with_unit(1, "%"))),
                                                ("E-Cluster Clock / Residency", format!("{} · {}", sp.e_cluster_mhz.format_with_unit(0, "MHz"), sp.e_cluster_active_residency_percent.format_with_unit(1, "%"))),
                                            ],
                                        );
                                    });
                                }
                                SysInfoCategory::Memory => {
                                    let total_b = measured_val_f64(&snap.system.mem_total_bytes)
                                        .max(hw.total_ram_bytes as f64)
                                        .max(1.0);
                                    let active_b = measured_val_f64(&snap.system.mem_active_bytes);
                                    let wired_b = measured_val_f64(&snap.system.mem_wired_bytes);
                                    let comp_b = measured_val_f64(&snap.system.mem_compressed_bytes);
                                    let cached_b = measured_val_f64(&snap.system.mem_cached_files_bytes);
                                    let free_b = measured_val_f64(&snap.system.mem_free_bytes);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            if plat.is_macos() { "Unified Memory" } else { "Physical Memory" },
                                            if plat.is_macos() {
                                                "Unified LPDDR pool shared across CPU, GPU, and Neural Engine."
                                            } else {
                                                "Physical RAM composition across active, wired, compressed, and cached pages."
                                            },
                                            mem_prov,
                                            hig_purple(ui),
                                        );
                                        let segs = [
                                            ("Active", active_b, Color32::from_rgb(10, 132, 255)),
                                            ("Wired", wired_b, Color32::from_rgb(255, 159, 10)),
                                            ("Compressed", comp_b, Color32::from_rgb(191, 90, 242)),
                                            ("Cached", cached_b, Color32::from_rgb(48, 209, 88)),
                                            ("Free", free_b, Color32::from_rgb(72, 82, 96)),
                                        ];
                                        let sum_b: f64 = segs.iter().map(|s| s.1).sum::<f64>().max(total_b);
                                        let (bar_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width().max(120.0), 16.0),
                                            egui::Sense::hover(),
                                        );
                                        let painter = ui.painter_at(bar_rect);
                                        let bar_bg = if ui.visuals().dark_mode {
                                            Color32::from_rgb(14, 18, 26)
                                        } else {
                                            Color32::from_rgb(230, 234, 240)
                                        };
                                        painter.rect_filled(bar_rect, CornerRadius::same(4), bar_bg);
                                        let mut x = bar_rect.min.x;
                                        for (_name, bytes, col) in segs {
                                            let w = ((bytes / sum_b) as f32) * bar_rect.width();
                                            if w > 0.5 {
                                                painter.rect_filled(
                                                    Rect::from_min_size(Pos2::new(x, bar_rect.min.y), Vec2::new(w, bar_rect.height())),
                                                    CornerRadius::ZERO,
                                                    col,
                                                );
                                                x += w;
                                            }
                                        }
                                        ui.add_space(SPACE_SM);
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_memory_grid",
                                            &[
                                                ("Installed RAM", format_bytes(total_b as u64)),
                                                ("Used / Pressure", format!("{} ({} used, {} pressure)", format_metric_bytes(&snap.system.mem_used_bytes), snap.system.mem_used_percent.format_with_unit(1, "%"), snap.system.system_pressure_percent.format_with_unit(1, "%"))),
                                                ("Active", format_bytes(active_b as u64)),
                                                ("Wired", format_bytes(wired_b as u64)),
                                                ("Compressed", format_bytes(comp_b as u64)),
                                                ("Cached Files", format_bytes(cached_b as u64)),
                                                ("Free", format_bytes(free_b as u64)),
                                                ("Swap Used / Total", format!("{} / {} ({})", format_metric_bytes(&snap.system.swap_used_bytes), format_metric_bytes(&snap.system.swap_total_bytes), snap.system.swap_used_percent.format_with_unit(1, "%"))),
                                            ],
                                        );
                                    });
                                }
                                SysInfoCategory::GraphicsDisplays => {
                                    let sp = &snap.hardware_telemetry.soc_power;
                                    let gpu_label = if !snap.system.gpu_model.is_empty()
                                        && snap.system.gpu_model != "Windows Display Adapter"
                                    {
                                        snap.system.gpu_model.as_str()
                                    } else {
                                        hw.gpu_model.as_str()
                                    };
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Graphics / Displays & Neural Engine",
                                            "GPU accelerator hardware, clock, memory allocation, and media/ANE engines.",
                                            gpu_prov,
                                            hig_green(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_gpu_grid",
                                            &[
                                                ("Graphics Adapter", gpu_label.to_string()),
                                                ("GPU Cores", hw.gpu_cores.map_or_else(|| "Unavailable".to_string(), |c| format!("{c} cores"))),
                                                ("GPU Utilization", snap.system.gpu_utilization_percent.format_with_unit(1, "%")),
                                                ("GPU Clock", sp.gpu_clock_mhz.format_with_unit(0, "MHz")),
                                                ("GPU Memory In-Use", format_metric_bytes(&snap.system.gpu_in_use_memory_bytes)),
                                                ("GPU Memory Allocated", format_metric_bytes(&snap.system.gpu_alloc_memory_bytes)),
                                                ("GPU Power", sp.gpu_watts.format_with_unit(2, "W")),
                                                ("ANE Active Residency", sp.ane_active_residency_percent.format_with_unit(1, "%")),
                                                ("ANE Power", sp.ane_watts.format_with_unit(2, "W")),
                                            ],
                                        );
                                        if !sp.media_blocks.is_empty() {
                                            ui.add_space(SPACE_SM);
                                            egui::CollapsingHeader::new("Media Engine Blocks")
                                                .default_open(false)
                                                .show(ui, |ui| {
                                                    let rows: Vec<(&str, String)> = sp
                                                        .media_blocks
                                                        .iter()
                                                        .map(|m| (m.label.as_str(), m.active_residency_percent.format_with_unit(1, "%")))
                                                        .collect();
                                                    draw_striped_kv_grid(ui, "sysinfo_media_blocks_grid", &rows);
                                                });
                                        }
                                    });
                                }
                                SysInfoCategory::Storage => {
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Storage Devices & SMART",
                                            "Physical block devices, bus protocols, SMART health, and mounted filesystems.",
                                            disk_prov,
                                            hig_amber(ui),
                                        );
                                        if storage_inspector.is_empty() {
                                            ui.label("Inspecting physical storage devices...");
                                        } else {
                                            for (idx, dev) in storage_inspector.iter().enumerate() {
                                                let title = format!(
                                                    "{} [{}] · {} · SMART: {}",
                                                    dev.model_name, dev.bsd_name, dev.protocol, dev.smart_status
                                                );
                                                egui::CollapsingHeader::new(RichText::new(title).strong())
                                                    .id_salt(("sysinfo_storage_dev", idx))
                                                    .default_open(idx == 0)
                                                    .show(ui, |ui| {
                                                        draw_striped_kv_grid(
                                                            ui,
                                                            &format!("sysinfo_storage_dev_grid_{idx}"),
                                                            &[
                                                                ("BSD Device", dev.bsd_name.to_string()),
                                                                ("Protocol / Bus", dev.protocol.to_string()),
                                                                ("SMART Status", dev.smart_status.to_string()),
                                                                ("File System", dev.file_system.as_deref().unwrap_or("Unknown").to_string()),
                                                                ("Mount Point", dev.mount_point.as_deref().unwrap_or("-").to_string()),
                                                                ("Capacity", format!("{} free / {}", format_bytes(dev.available_bytes), format_bytes(dev.total_bytes))),
                                                                ("Location", if dev.is_internal { "Internal" } else { "External" }.to_string()),
                                                            ],
                                                        );
                                                    });
                                            }
                                        }
                                    });
                                    ui.add_space(SPACE_SM);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Mounted Volumes",
                                            "Logical filesystems and free capacity across active mount points.",
                                            disk_prov,
                                            hig_blue(ui),
                                        );
                                        egui::Grid::new("sysinfo_volumes_grid")
                                            .num_columns(5)
                                            .striped(true)
                                            .spacing([14.0, 5.0])
                                            .show(ui, |ui| {
                                                ui.label(RichText::new("Mount").strong());
                                                ui.label(RichText::new("FS").strong());
                                                ui.label(RichText::new("Total").strong());
                                                ui.label(RichText::new("Available").strong());
                                                ui.label(RichText::new("Used %").strong());
                                                ui.end_row();
                                                for v in &cache.volumes {
                                                    ui.label(v.mount_point.as_str());
                                                    ui.label(v.filesystem.as_str());
                                                    ui.label(format_metric_bytes(&v.total_bytes));
                                                    ui.label(format_metric_bytes(&v.available_bytes));
                                                    ui.label(v.used_percent.format_with_unit(1, "%"));
                                                    ui.end_row();
                                                }
                                            });
                                    });
                                }
                                SysInfoCategory::PowerThermals => {
                                    let sp = &snap.hardware_telemetry.soc_power;
                                    let th = &snap.hardware_telemetry.thermals;
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Power & Thermals",
                                            "SoC package rails, system input power, cluster clocks, and SMC thermal sensors.",
                                            power_prov,
                                            hig_amber(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_power_grid",
                                            &[
                                                ("Package Power", sp.package_watts.format_with_unit(2, "W")),
                                                ("System Power Input", sp.system_power_in_watts.format_with_unit(2, "W")),
                                                ("CPU / GPU / ANE / DRAM", format!("{} / {} / {} / {}", sp.cpu_watts.format_with_unit(2, "W"), sp.gpu_watts.format_with_unit(2, "W"), sp.ane_watts.format_with_unit(2, "W"), sp.dram_watts.format_with_unit(2, "W"))),
                                                ("Max Die Temperature", th.max_die_celsius.format_with_unit(1, "°C")),
                                                ("Thermal Warning Level", th.warning_level.format_with_unit(0, "")),
                                                ("SoC Floor Residency", sp.soc_floor_residency_percent.format_with_unit(1, "%")),
                                            ],
                                        );
                                        if !th.sensors.is_empty() {
                                            ui.add_space(SPACE_SM);
                                            egui::CollapsingHeader::new(format!("Thermal Sensors ({})", th.sensors.len()))
                                                .default_open(true)
                                                .show(ui, |ui| {
                                                    let rows: Vec<(&str, String)> = th
                                                        .sensors
                                                        .iter()
                                                        .take(24)
                                                        .map(|s| (s.name.as_str(), s.celsius.format_with_unit(1, "°C")))
                                                        .collect();
                                                    draw_striped_kv_grid(ui, "sysinfo_thermal_sensors_grid", &rows);
                                                });
                                        }
                                    });
                                }
                                SysInfoCategory::Wifi => {
                                    if cache.wifi_report.is_none() && !cache.wifi_scanning {
                                        if cache.screenshot_redact {
                                            cache.wifi_report =
                                                Some(crate::views::redact::demo_wifi_report());
                                        } else {
                                            cache.wifi_scanning = true;
                                            let slot = Arc::clone(wifi_slot);
                                            std::thread::spawn(move || {
                                                let rep = scan_wifi();
                                                *slot.lock().unwrap_or_else(|e| e.into_inner()) =
                                                    Some(rep);
                                            });
                                        }
                                    }
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                hig_card_header_with_pill(
                                                    ui,
                                                    "Wi-Fi Interface & Spectrum",
                                                    "Current wireless association, RF signal-to-noise metrics, and nearby APs.",
                                                    net_prov,
                                                    hig_green(ui),
                                                );
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                                if ui.add_enabled(!cache.wifi_scanning, egui::Button::new("Rescan Wi-Fi")).clicked() {
                                                    if cache.screenshot_redact {
                                                        cache.wifi_report = Some(
                                                            crate::views::redact::demo_wifi_report(),
                                                        );
                                                    } else {
                                                        cache.wifi_scanning = true;
                                                        let slot = Arc::clone(wifi_slot);
                                                        std::thread::spawn(move || {
                                                            let rep = scan_wifi();
                                                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rep);
                                                        });
                                                    }
                                                }
                                            });
                                        });
                                        if let Some(ref rep) = cache.wifi_report {
                                            let conn = rep.networks.iter().find(|n| n.is_connected);
                                            draw_striped_kv_grid(
                                                ui,
                                                "sysinfo_wifi_kv",
                                                &[
                                                    ("Interface", rep.interface.to_string()),
                                                    ("Connected SSID", rep.connected_ssid.as_deref().unwrap_or("Redacted / None").to_string()),
                                                    ("Band / Channel", conn.map_or_else(|| "-".into(), |c| format!("{} · Ch {}", c.band.as_str(), c.channel))),
                                                    ("Signal / Noise", conn.map_or_else(|| "-".into(), |c| format!("{} / {}", c.rssi_dbm.format_with_unit(0, "dBm"), c.noise_dbm.format_with_unit(0, "dBm")))),
                                                    ("Nearby Access Points", rep.networks.len().to_string()),
                                                ],
                                            );
                                            if !rep.networks.is_empty() {
                                                ui.add_space(SPACE_SM);
                                                egui::CollapsingHeader::new(format!("Nearby Networks ({})", rep.networks.len()))
                                                    .default_open(true)
                                                    .show(ui, |ui| {
                                                        egui::Grid::new("sysinfo_wifi_ap_grid")
                                                            .num_columns(5)
                                                            .striped(true)
                                                            .spacing([12.0, 5.0])
                                                            .show(ui, |ui| {
                                                                ui.label(RichText::new("SSID").strong());
                                                                ui.label(RichText::new("Band").strong());
                                                                ui.label(RichText::new("Ch").strong());
                                                                ui.label(RichText::new("RSSI").strong());
                                                                ui.label(RichText::new("Security").strong());
                                                                ui.end_row();
                                                                for n in rep.networks.iter().take(20) {
                                                                    ui.label(n.ssid.as_str());
                                                                    ui.label(n.band.as_str());
                                                                    ui.label(n.channel.to_string());
                                                                    ui.label(n.rssi_dbm.format_with_unit(0, "dBm"));
                                                                    ui.label(n.security.as_str());
                                                                    ui.end_row();
                                                                }
                                                            });
                                                    });
                                            }
                                        } else {
                                            ui.label("Scanning Wi-Fi interface in background...");
                                        }
                                    });
                                }
                                SysInfoCategory::EthernetInterfaces => {
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Ethernet / Network Interfaces",
                                            "Primary IP assignment, subnet, live Rx/Tx rates, and cumulative byte counters.",
                                            net_prov,
                                            hig_green(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_eth_summary_kv",
                                            &[
                                                ("Primary IP", cache.primary_ip.clone().unwrap_or_else(|| "Unavailable".into())),
                                                ("Detected Subnet", cache.subnet_input.clone()),
                                                ("Active Interfaces", snap.networks.len().to_string()),
                                            ],
                                        );
                                        ui.add_space(SPACE_SM);
                                        if snap.networks.is_empty() {
                                            ui.label("No active network interface metrics available.");
                                        } else {
                                            egui::Grid::new("sysinfo_net_grid")
                                                .num_columns(4)
                                                .striped(true)
                                                .spacing([14.0, 5.0])
                                                .show(ui, |ui| {
                                                    ui.label(RichText::new("Interface").strong());
                                                    ui.label(RichText::new("Rx / sec").strong());
                                                    ui.label(RichText::new("Tx / sec").strong());
                                                    ui.label(RichText::new("Total Rx / Tx").strong());
                                                    ui.end_row();
                                                    for net in &snap.networks {
                                                        ui.label(net.interface.as_str());
                                                        ui.label(format!("{}/s", format_metric_bytes(&net.rx_bytes_per_sec)));
                                                        ui.label(format!("{}/s", format_metric_bytes(&net.tx_bytes_per_sec)));
                                                        ui.label(format!(
                                                            "{} / {}",
                                                            format_metric_bytes(&net.rx_bytes_total),
                                                            format_metric_bytes(&net.tx_bytes_total)
                                                        ));
                                                        ui.end_row();
                                                    }
                                                });
                                        }
                                    });
                                }
                                SysInfoCategory::OsHealthDiagnosis => {
                                    let health = HealthScoring::evaluate_snapshot(snap);
                                    let trend = cache.health_tracker.trend();
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "OS & Health Diagnosis",
                                            "Operating system build, composite health score, bottleneck diagnosis, and subsystem grades.",
                                            host_prov,
                                            health_level_hig_color(ui, health.overall_level),
                                        );
                                        ui.horizontal(|ui| {
                                            draw_health_ring_gauge(ui, health.overall_score, health.overall_level, trend);
                                            ui.add_space(SPACE_MD);
                                            ui.vertical(|ui| {
                                                let (sev_label, sev_col) = match health.bottleneck.severity {
                                                    BottleneckSeverity::None => ("Healthy", hig_green(ui)),
                                                    BottleneckSeverity::Mild => ("Mild Load", hig_blue(ui)),
                                                    BottleneckSeverity::Moderate => ("Moderate Bottleneck", hig_amber(ui)),
                                                    BottleneckSeverity::Severe => ("Severe Bottleneck", hig_red(ui)),
                                                };
                                                ui.horizontal(|ui| {
                                                    ui.label(RichText::new(format!("Score: {:.0}/100 ({})", health.overall_score, health.overall_level.as_str())).strong());
                                                    hig_status_pill(ui, sev_label, sev_col);
                                                });
                                                ui.label(RichText::new(health.bottleneck.headline.as_str()).strong());
                                                ui.label(RichText::new(health.bottleneck.explanation.as_str()).font(FontId::proportional(TEXT_CAPTION)).color(ui.visuals().weak_text_color()));
                                                if !health.bottleneck.upgrade_advice.is_empty() {
                                                    ui.label(RichText::new(format!("Tip: {}", health.bottleneck.upgrade_advice)).font(FontId::proportional(TEXT_CAPTION)).color(accent));
                                                }
                                            });
                                        });
                                        ui.add_space(SPACE_SM);
                                        egui::Grid::new("sysinfo_subhealth_grid")
                                            .num_columns(3)
                                            .striped(true)
                                            .spacing([14.0, 5.0])
                                            .show(ui, |ui| {
                                                ui.label(RichText::new("Subsystem").strong());
                                                ui.label(RichText::new("Grade").strong());
                                                ui.label(RichText::new("Assessment").strong());
                                                ui.end_row();
                                                for sub in [&health.cpu, &health.memory, &health.disk, &health.gpu, &health.thermal] {
                                                    ui.label(RichText::new(sub.name.as_str()).strong());
                                                    let badge = sub.score.map_or_else(|| "N/A".to_string(), |v| format!("{v:.0}/100"));
                                                    let col = match sub.score {
                                                        Some(v) if v >= 80.0 => hig_green(ui),
                                                        Some(v) if v >= 60.0 => hig_amber(ui),
                                                        Some(_) => hig_red(ui),
                                                        None => hig_gray(ui),
                                                    };
                                                    hig_status_pill(ui, &badge, col);
                                                    ui.label(sub.summary.as_str());
                                                    ui.end_row();
                                                }
                                            });
                                    });
                                    ui.add_space(SPACE_SM);
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                hig_card_header(ui, "Health Trends", "Composite health, CPU, and memory trajectory over time.", accent);
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                                for (idx, lbl) in [(2usize, "30d"), (1, "7d"), (0, "24h")] {
                                                    if ui.selectable_label(cache.health_trend_window == idx, lbl).clicked() {
                                                        cache.health_trend_window = idx;
                                                        cache.refresh_health_trends();
                                                    }
                                                }
                                            });
                                        });
                                        let trend_action = draw_health_trend_sparkline(
                                            ui,
                                            &cache.health_trend_points,
                                            &cache.health_tracker,
                                            &mut cache.health_time_travel,
                                            accent,
                                        );
                                        match trend_action {
                                            HealthTrendAction::PinMoment(ts) => {
                                                cache.request_process_moment(ts);
                                            }
                                            HealthTrendAction::SelectRange(a, b) => {
                                                cache.request_process_range(a, b);
                                            }
                                            HealthTrendAction::None => {}
                                        }
                                    });
                                    match cache.health_time_travel.selection.clone() {
                                        HealthTimeTravelSelection::PinnedMoment {
                                            target_ts,
                                            resolved_bucket_ts,
                                        } => {
                                            ui.add_space(SPACE_SM);
                                            let display_ts = resolved_bucket_ts.unwrap_or(target_ts);
                                            let banner_detail = format!(
                                                "Pinned Moment · {}",
                                                format_unix_timestamp_utc(display_ts)
                                            );
                                            let mut return_live = false;
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    hig_status_pill(ui, "Pinned Moment", accent);
                                                    ui.label(RichText::new(banner_detail).strong());
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if ui.button("Return to Live").clicked() {
                                                                return_live = true;
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                            ui.add_space(SPACE_SM);
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                hig_card_header_with_pill(
                                                    ui,
                                                    "Top Resource Consumers",
                                                    "Recorded top processes at the pinned historical bucket.",
                                                    "Pinned Moment",
                                                    accent,
                                                );
                                                if cache.health_time_travel.loading {
                                                    ui.label("Loading historical process snapshot...");
                                                } else if cache.health_time_travel.moment_rows.is_empty() {
                                                    ui.label("No process rollup samples found within ±120s of this timestamp.");
                                                } else {
                                                    egui::Grid::new("health_top_consumers_moment")
                                                        .num_columns(6)
                                                        .striped(true)
                                                        .spacing([12.0, 5.0])
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new("Process").strong());
                                                            ui.label(RichText::new("CPU %").strong());
                                                            ui.label(RichText::new("Memory").strong());
                                                            ui.label(RichText::new("GPU %").strong());
                                                            ui.label(RichText::new("Disk").strong());
                                                            ui.label(RichText::new("Net").strong());
                                                            ui.end_row();
                                                            for row in &cache.health_time_travel.moment_rows {
                                                                ui.label(format!("{} (PID {})", row.process_name, row.pid));
                                                                ui.label(format!("{:.1}%", row.cpu_percent));
                                                                ui.label(format_bytes(row.memory_bytes));
                                                                ui.label(format!("{:.1}%", row.gpu_percent));
                                                                ui.label(format!("{}/s", format_bytes(row.disk_bps)));
                                                                ui.label(format!("{}/s", format_bytes(row.net_bps)));
                                                                ui.end_row();
                                                            }
                                                        });
                                                }
                                            });
                                            if return_live {
                                                cache.health_time_travel.return_to_live();
                                            }
                                        }
                                        HealthTimeTravelSelection::Range { from_ts, to_ts } => {
                                            ui.add_space(SPACE_SM);
                                            let banner_detail = format!(
                                                "Historical Window · {} to {}",
                                                format_unix_timestamp_utc(from_ts),
                                                format_unix_timestamp_utc(to_ts)
                                            );
                                            let mut return_live = false;
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    hig_status_pill(ui, "Historical Window", hig_amber(ui));
                                                    ui.label(RichText::new(banner_detail).strong());
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if ui.button("Return to Live").clicked() {
                                                                return_live = true;
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                            ui.add_space(SPACE_SM);
                                            hig_card(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                hig_card_header_with_pill(
                                                    ui,
                                                    "Top Resource Consumers",
                                                    "Aggregated process CPU, memory, GPU, disk, and network peaks across the selected window.",
                                                    "Historical Window",
                                                    hig_amber(ui),
                                                );
                                                if cache.health_time_travel.loading {
                                                    ui.label("Loading historical window rollups...");
                                                } else if cache.health_time_travel.range_rows.is_empty() {
                                                    ui.label("No process rollup samples recorded in this time window.");
                                                } else {
                                                    egui::Grid::new("health_top_consumers_range")
                                                        .num_columns(6)
                                                        .striped(true)
                                                        .spacing([12.0, 5.0])
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new("Process").strong());
                                                            ui.label(RichText::new("Avg / Peak CPU").strong());
                                                            ui.label(RichText::new("Peak Memory").strong());
                                                            ui.label(RichText::new("Avg GPU").strong());
                                                            ui.label(RichText::new("Peak Disk").strong());
                                                            ui.label(RichText::new("Peak Net").strong());
                                                            ui.end_row();
                                                            for row in &cache.health_time_travel.range_rows {
                                                                ui.label(&row.process_name);
                                                                ui.label(format!(
                                                                    "{:.1}% / {:.1}%",
                                                                    row.avg_cpu_percent, row.peak_cpu_percent
                                                                ));
                                                                ui.label(format_bytes(row.peak_memory_bytes));
                                                                ui.label(format!("{:.1}%", row.avg_gpu_percent));
                                                                ui.label(format!("{}/s", format_bytes(row.peak_disk_bps)));
                                                                ui.label(format!("{}/s", format_bytes(row.peak_net_bps)));
                                                                ui.end_row();
                                                            }
                                                        });
                                                }
                                            });
                                            if return_live {
                                                cache.health_time_travel.return_to_live();
                                            }
                                        }
                                        HealthTimeTravelSelection::Live => {
                                            if !health.top_consumers.is_empty() {
                                                ui.add_space(SPACE_SM);
                                                hig_card(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    hig_card_header_with_pill(ui, "Top Resource Consumers", "Active processes ranked by combined CPU and memory impact.", "Live Snapshot", hig_blue(ui));
                                                    egui::Grid::new("health_top_consumers")
                                                        .num_columns(5)
                                                        .striped(true)
                                                        .spacing([12.0, 5.0])
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new("Process").strong());
                                                            ui.label(RichText::new("PID").strong());
                                                            ui.label(RichText::new("CPU %").strong());
                                                            ui.label(RichText::new("Memory").strong());
                                                            ui.label(RichText::new("Impact").strong());
                                                            ui.end_row();
                                                            for c in health.top_consumers.iter().take(6) {
                                                                ui.label(c.name.as_str());
                                                                ui.label(c.key.pid.to_string());
                                                                ui.label(c.cpu_percent.map_or_else(|| "n/a".into(), |v| format!("{v:.1}%")));
                                                                ui.label(c.memory_bytes.map_or_else(|| "n/a".into(), |b| format_bytes(b as u64)));
                                                                ui.label(format!("{:.0}", c.impact_score));
                                                                ui.end_row();
                                                            }
                                                        });
                                                });
                                            }
                                        }
                                    }
                                }
                                SysInfoCategory::StartupServices => {
                                    if cache.startup_items.is_empty() {
                                        cache.refresh_startup_items();
                                    }
                                    if cache.services.is_empty() {
                                        cache.refresh_services();
                                    }
                                    let running_svcs = cache.services.iter().filter(|s| s.state == ServiceState::Running).count();
                                    let enabled_startup = cache.startup_items.iter().filter(|i| i.is_enabled).count();
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Startup & Services",
                                            "Registered login items, LaunchAgents/Daemons, and active background services.",
                                            host_prov,
                                            hig_blue(ui),
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_startup_svc_summary",
                                            &[
                                                ("Startup Items", format!("{} total ({} enabled)", cache.startup_items.len(), enabled_startup)),
                                                ("Background Services", format!("{} total ({} running)", cache.services.len(), running_svcs)),
                                            ],
                                        );
                                        ui.add_space(SPACE_SM);
                                        egui::CollapsingHeader::new(format!("Startup Items ({})", cache.startup_items.len()))
                                            .default_open(true)
                                            .show(ui, |ui| {
                                                egui::Grid::new("sysinfo_startup_grid")
                                                    .num_columns(3)
                                                    .striped(true)
                                                    .spacing([14.0, 5.0])
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new("Name").strong());
                                                        ui.label(RichText::new("Scope").strong());
                                                        ui.label(RichText::new("Status").strong());
                                                        ui.end_row();
                                                        for item in cache.startup_items.iter().take(25) {
                                                            ui.label(item.name.as_str());
                                                            ui.label(startup_scope_label(item));
                                                            hig_status_pill(
                                                                ui,
                                                                if item.is_enabled { "Enabled" } else { "Disabled" },
                                                                if item.is_enabled { hig_green(ui) } else { hig_gray(ui) },
                                                            );
                                                            ui.end_row();
                                                        }
                                                    });
                                            });
                                        ui.add_space(SPACE_XS);
                                        egui::CollapsingHeader::new(format!("Background Services ({})", cache.services.len()))
                                            .default_open(false)
                                            .show(ui, |ui| {
                                                egui::Grid::new("sysinfo_services_grid")
                                                    .num_columns(3)
                                                    .striped(true)
                                                    .spacing([14.0, 5.0])
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new("Service").strong());
                                                        ui.label(RichText::new("State").strong());
                                                        ui.label(RichText::new("PID").strong());
                                                        ui.end_row();
                                                        for svc in cache.services.iter().take(30) {
                                                            ui.label(svc.name.as_str());
                                                            hig_status_pill(
                                                                ui,
                                                                svc.state.as_str(),
                                                                if svc.state == ServiceState::Running { hig_green(ui) } else { hig_gray(ui) },
                                                            );
                                                            ui.label(svc.pid.map_or_else(|| "—".into(), |p| p.to_string()));
                                                            ui.end_row();
                                                        }
                                                    });
                                            });
                                    });
                                }
                                SysInfoCategory::Applications => {
                                    if cache.installed_apps.is_empty() && !cache.apps_loading {
                                        cache.trigger_apps_refresh();
                                    }
                                    let combined_bytes: u64 = cache.installed_apps.iter().filter_map(|a| a.size_bytes).sum();
                                    hig_card(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        hig_card_header_with_pill(
                                            ui,
                                            "Installed Applications",
                                            "Discovered desktop applications, bundle identifiers, versions, and disk footprints.",
                                            if plat.is_macos() { "/Applications" } else { "OS Inventory" },
                                            accent,
                                        );
                                        draw_striped_kv_grid(
                                            ui,
                                            "sysinfo_apps_summary",
                                            &[
                                                ("Installed Apps", cache.installed_apps.len().to_string()),
                                                ("Measured Footprint", format_bytes(combined_bytes)),
                                            ],
                                        );
                                        ui.add_space(SPACE_SM);
                                        if cache.installed_apps.is_empty() && cache.apps_loading {
                                            ui.label("Scanning installed applications...");
                                        } else {
                                            egui::Grid::new("sysinfo_apps_grid")
                                                .num_columns(4)
                                                .striped(true)
                                                .spacing([14.0, 5.0])
                                                .show(ui, |ui| {
                                                    ui.label(RichText::new("Application").strong());
                                                    ui.label(RichText::new("Version").strong());
                                                    ui.label(RichText::new("Size").strong());
                                                    ui.label(RichText::new("Identifier").strong());
                                                    ui.end_row();
                                                    for app in cache.installed_apps.iter().take(60) {
                                                        ui.label(app.name.as_str());
                                                        ui.label(app.version.as_str());
                                                        ui.label(app.size_bytes.map_or_else(|| "Measuring...".into(), format_bytes));
                                                        ui.label(RichText::new(app.bundle_id.as_str()).color(ui.visuals().weak_text_color()));
                                                        ui.end_row();
                                                    }
                                                });
                                        }
                                    });
                                }
                            }
                        });
                },
            );
        },
    );

    export_request
}

#[cfg(test)]
mod system_info_tests {
    use super::*;
    use crate::views::platform_cache::WirelessRadarTab;
    use compact_str::CompactString;
    use nexus_core::{Metric, SystemHardwareSummary, SystemSnapshot};
    #[test]
    fn health_level_hig_color_maps_good_to_green_not_amber() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(
                health_level_hig_color(ui, HealthLevel::Excellent),
                hig_green(ui)
            );
            assert_eq!(health_level_hig_color(ui, HealthLevel::Good), hig_green(ui));
            assert_eq!(health_level_hig_color(ui, HealthLevel::Fair), hig_amber(ui));
            assert_eq!(health_level_hig_color(ui, HealthLevel::Poor), hig_red(ui));
            assert_eq!(
                health_level_hig_color(ui, HealthLevel::Critical),
                hig_red(ui)
            );
        });
        out.textures_delta.clear();
    }

    #[test]
    fn format_system_info_report_includes_all_sections_and_three_tier_topology() {
        let mut snap = SystemSnapshot::new_empty(42, 1_700_000_000_000_000_000);
        let src_cpu = snap.intern_source("macos.cpu.host_processor_info");
        let src_mem = snap.intern_source("macos.memory.host_statistics64");
        let prov_cpu = nexus_core::MetricProvenance {
            source: src_cpu,
            unit_tag: None,
            sampled_at_ns: snap.sampled_at_ns,
            window_ns: 0,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let prov_mem = nexus_core::MetricProvenance {
            source: src_mem,
            unit_tag: None,
            sampled_at_ns: snap.sampled_at_ns,
            window_ns: 0,
            quality: nexus_core::MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        snap.system.cpu_percent = Metric::measured(18.5, prov_cpu);
        snap.system.mem_used_percent = Metric::measured(44.2, prov_mem);
        snap.system.gpu_model = CompactString::from("Apple M6 Pro");
        snap.networks.push(nexus_core::NetworkSnapshot {
            interface: CompactString::from("en0"),
            rx_bytes_total: Metric::measured(1024.0, prov_cpu),
            tx_bytes_total: Metric::measured(512.0, prov_cpu),
            rx_packets_total: Metric::measured(10.0, prov_cpu),
            tx_packets_total: Metric::measured(5.0, prov_cpu),
            rx_bytes_per_sec: Metric::measured(2048.0, prov_cpu),
            tx_bytes_per_sec: Metric::measured(1024.0, prov_cpu),
        });
        let hw = SystemHardwareSummary {
            hostname: CompactString::from("workstation-demo"),
            os_name: CompactString::from("macOS"),
            os_version: CompactString::from("26.0"),
            architecture: CompactString::from("arm64"),
            chip_model: CompactString::from("Apple M6 Pro"),
            physical_cores: 12,
            logical_cores: 12,
            p_cores: 6,
            e_cores: 6,
            perf_levels: vec![
                nexus_core::PerfLevelCount {
                    name: CompactString::from("Super"),
                    physical_cores: 2,
                    logical_cores: 2,
                },
                nexus_core::PerfLevelCount {
                    name: CompactString::from("Performance"),
                    physical_cores: 4,
                    logical_cores: 4,
                },
                nexus_core::PerfLevelCount {
                    name: CompactString::from("Efficiency"),
                    physical_cores: 6,
                    logical_cores: 6,
                },
            ],
            l2_cache_kb: 16384,
            l3_cache_kb: 0,
            total_ram_bytes: 32 * 1024 * 1024 * 1024,
            gpu_model: CompactString::from("Apple M6 Pro"),
            gpu_cores: Some(20),
            firmware_version: CompactString::from("Mac16,1"),
        };
        let storage = vec![StorageInspectorEntry {
            bsd_name: CompactString::from("disk0"),
            device_node: CompactString::from("/dev/disk0"),
            model_name: CompactString::from("APPLE SSD AP1024"),
            protocol: CompactString::from("Apple Fabric"),
            smart_status: CompactString::from("Verified"),
            mount_point: Some(CompactString::from("/")),
            volume_name: Some(CompactString::from("Macintosh HD")),
            file_system: Some(CompactString::from("APFS")),
            total_bytes: 1_000_000_000_000,
            available_bytes: 500_000_000_000,
            container_total_bytes: None,
            container_free_bytes: None,
            is_internal: true,
            is_ejectable: false,
        }];

        let report = format_system_info_report(&snap, &hw, &storage, &[]);
        for section in [
            "=== HOST & OS ===",
            "=== PROCESSOR & TOPOLOGY ===",
            "=== MEMORY ===",
            "=== GRAPHICS & ANE ===",
            "=== STORAGE & SMART ===",
            "=== NETWORK ===",
            "=== SENSOR PROVENANCE ===",
        ] {
            assert!(report.contains(section), "missing section {section}");
        }
        assert!(report.contains("2 Super, 4 Performance, 6 Efficiency"));
        assert!(report.contains("APPLE SSD AP1024"));
        assert!(report.contains("en0:"));
        assert!(report.contains("Mach + IOReport"));
        assert!(report.contains("Mach vm_statistics64"));
    }

    #[test]
    fn sysinfo_categories_groups_and_export_modes_match_spec() {
        assert_eq!(
            SysInfoCategory::default(),
            SysInfoCategory::HardwareOverview
        );
        assert_eq!(SysInfoCategory::ALL.len(), 10);
        assert_eq!(SysInfoGroup::Hardware.categories().len(), 5);
        assert_eq!(SysInfoGroup::Network.categories().len(), 2);
        assert_eq!(SysInfoGroup::Software.categories().len(), 3);
        assert_eq!(WirelessRadarTab::default(), WirelessRadarTab::LanRadar);

        let snap = SystemSnapshot::new_empty(1, 100);
        let hw = SystemHardwareSummary {
            hostname: CompactString::from("workstation-demo"),
            os_name: CompactString::from("macOS"),
            os_version: CompactString::from("26.0"),
            architecture: CompactString::from("arm64"),
            chip_model: CompactString::from("Apple M6 Pro"),
            physical_cores: 12,
            logical_cores: 12,
            p_cores: 6,
            e_cores: 6,
            perf_levels: Vec::new(),
            l2_cache_kb: 16384,
            l3_cache_kb: 0,
            total_ram_bytes: 32 * 1024 * 1024 * 1024,
            gpu_model: CompactString::from("Apple M6 Pro"),
            gpu_cores: Some(20),
            firmware_version: CompactString::from("Mac16,1"),
        };
        let cache = PlatformDataCache::default();

        let (sel_body, sel_name) = format_system_info_export(
            SysInfoExportMode::SelectedCategory,
            SysInfoCategory::Memory,
            &snap,
            &hw,
            &[],
            &cache,
        );
        assert_eq!(sel_name, "nexus-sysinfo-memory.txt");
        assert!(sel_body.contains("=== MEMORY ==="));
        assert!(!sel_body.contains("=== STORAGE & SMART ==="));

        let (all_body, all_name) = format_system_info_export(
            SysInfoExportMode::AllCategories,
            SysInfoCategory::HardwareOverview,
            &snap,
            &hw,
            &[],
            &cache,
        );
        assert_eq!(all_name, "nexus-system-info.txt");
        assert!(all_body.contains("=== HOST & OS ==="));
        assert!(all_body.contains("=== STORAGE & SMART ==="));

        let (diag_body, diag_name) = format_system_info_export(
            SysInfoExportMode::NexusDiagnostics,
            SysInfoCategory::HardwareOverview,
            &snap,
            &hw,
            &[],
            &cache,
        );
        assert_eq!(diag_name, "nexus-diagnostics.txt");
        assert!(diag_body.contains("=== HEALTH & BOTTLENECK DIAGNOSTICS ==="));
        assert!(diag_body.contains("Coherence Contract:"));
        assert!(diag_body.contains("=== SENSOR PROVENANCE ==="));
    }
}
