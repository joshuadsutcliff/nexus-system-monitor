#![forbid(unsafe_code)]

use crate::style::{ResolvedStyleTokens, StyleSpec};
use crate::style_painters::format_slashed_zero_telemetry;
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, font_semibold};
use crate::views::GuiView;
use crate::views::platform_cache::{PlatformDataCache, WirelessRadarTab, trigger_wireless_scans};
use crate::widgets::banners::{
    SlimBannerSpec, draw_slim_permission_banner, open_macos_privacy_pane,
};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_gray, hig_green, hig_red, hig_status_pill,
    hig_view_header,
};
use crate::widgets::kit::{
    KitButtonKind, StatusTone, kit_button, kit_meter, kit_status_pill, kit_sub_tab_strip,
};
use crate::widgets::motion::view_motion_key;
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind,
    Vec2,
};
use nexus_core::{
    HostPlatform, LanHostEntry, LanRadarReport, Metric, MetricReading, WifiBand, WirelessScanReport,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Ring stops for the Gateview-style concentric latency radar canvas (`< 1 ms` to `50 ms`).
pub const RADAR_RING_LABELS: [&str; 4] = ["< 1 ms", "5 ms", "20 ms", "50 ms"];
/// Normalized radii for the four concentric radar rings (`< 1 ms` to `50 ms`).
pub const RADAR_RING_FRACTIONS: [f32; 4] = [0.40, 0.58, 0.74, 0.90];

/// Pure geometry record placing a LAN endpoint on the radar canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarNodeLayout {
    pub host_index: usize,
    pub pos: Pos2,
    pub control_a: Pos2,
    pub control_b: Pos2,
    pub latency_ms: Option<f64>,
    pub ring_fraction: f32,
}

/// Deterministic, non-overlapping label and pill placement geometry for the radar canvas.
#[derive(Debug, Clone)]
pub struct RadarLabelGeometry {
    pub ring_ticks: Vec<(Pos2, Rect, &'static str)>,
    pub gateway_rect: Rect,
    pub host_labels: Vec<(Pos2, Align2, Rect, String)>,
    pub latency_pills: Vec<(usize, Rect, String)>,
}

/// Maps round-trip latency in milliseconds to a normalized radius fraction in `[0.36, 0.90]`.
/// Finite, monotonic, and clamped for `None`, `NaN`, negative, or huge latencies.
pub fn radar_ring_fraction(latency_ms: Option<f64>) -> f32 {
    let Some(ms) = latency_ms.filter(|v| v.is_finite() && *v >= 0.0) else {
        return 0.88;
    };
    if ms < 1.0 {
        0.36 + (ms as f32) * 0.04
    } else if ms < 5.0 {
        0.40 + ((ms - 1.0) as f32 / 4.0) * 0.18
    } else if ms < 20.0 {
        0.58 + ((ms - 5.0) as f32 / 15.0) * 0.16
    } else if ms < 50.0 {
        0.74 + ((ms - 20.0) as f32 / 30.0) * 0.14
    } else {
        0.90
    }
}

/// Computes deterministic, zero-size-safe radar node positions and Bezier arc control points.
pub fn layout_radar_nodes(rect: Rect, hosts: &[LanHostEntry], zoom: f32) -> Vec<RadarNodeLayout> {
    if !rect.width().is_finite()
        || !rect.height().is_finite()
        || rect.width() <= 16.0
        || rect.height() <= 16.0
        || hosts.is_empty()
    {
        return Vec::new();
    }
    let z = if zoom.is_finite() {
        zoom.clamp(0.6, 2.0)
    } else {
        1.0
    };
    let center = rect.center();
    let max_r = (rect.width().min(rect.height()) * 0.44 * z).max(16.0);
    let n = hosts.len();
    let start_angle = -std::f32::consts::FRAC_PI_2 - 0.55;
    hosts
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let lat = match h.latency_ms.reading {
                MetricReading::Measured { value, .. } if value.is_finite() && value >= 0.0 => {
                    Some(value)
                }
                _ => None,
            };
            let rf = radar_ring_fraction(lat);
            let r = (rf * max_r).clamp(18.0, max_r);
            let angle = start_angle + (i as f32 / n as f32) * std::f32::consts::TAU;
            let pos = Pos2::new(center.x + angle.cos() * r, center.y + angle.sin() * r);
            // Gentle perpendicular S-curve control points matching Gateview arcs.
            let perp = Vec2::new(-angle.sin(), angle.cos());
            let curve = (r * 0.16).clamp(8.0, 26.0);
            let p1 = center + (pos - center) * 0.34 + perp * curve;
            let p2 = center + (pos - center) * 0.68 - perp * curve;
            RadarNodeLayout {
                host_index: i,
                pos,
                control_a: p1,
                control_b: p2,
                latency_ms: lat,
                ring_fraction: rf,
            }
        })
        .collect()
}

fn latency_tone(lat: Option<f64>) -> StatusTone {
    match lat {
        Some(ms) if ms < 10.0 => StatusTone::Healthy,
        Some(ms) if ms < 50.0 => StatusTone::Warning,
        Some(_) => StatusTone::Critical,
        None => StatusTone::Neutral,
    }
}

fn latency_color(ui: &egui::Ui, lat: Option<f64>) -> Color32 {
    match lat {
        Some(ms) if ms < 10.0 => hig_green(ui),
        Some(ms) if ms < 50.0 => hig_amber(ui),
        Some(_) => hig_red(ui),
        None => hig_gray(ui),
    }
}

fn cubic_bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    Pos2::new(
        uuu * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + ttt * p3.x,
        uuu * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + ttt * p3.y,
    )
}

fn rects_overlap_padded(a: Rect, b: Rect, pad: f32) -> bool {
    a.expand(pad).intersects(b)
}

fn clamp_rect_inside(r: Rect, bounds: Rect) -> Rect {
    let mut dx = 0.0_f32;
    let mut dy = 0.0_f32;
    if r.left() < bounds.left() {
        dx = bounds.left() - r.left();
    } else if r.right() > bounds.right() {
        dx = bounds.right() - r.right();
    }
    if r.top() < bounds.top() {
        dy = bounds.top() - r.top();
    } else if r.bottom() > bounds.bottom() {
        dy = bounds.bottom() - r.bottom();
    }
    r.translate(Vec2::new(dx, dy))
}

/// Computes collision-free bounding rects for ring ticks, the Gateway hub text,
/// radially projected host labels, and arc latency pills.
pub fn compute_radar_label_geometry(
    rect: Rect,
    hosts: &[LanHostEntry],
    nodes: &[RadarNodeLayout],
    zoom: f32,
    subnet: &str,
    selected_ip: Option<&str>,
) -> RadarLabelGeometry {
    let center = rect.center();
    let max_r = (rect.width().min(rect.height()) * 0.44 * zoom.clamp(0.6, 2.0)).max(24.0);
    let safe_bounds = rect.shrink(6.0);

    // 1. Concentric ring tick labels along the north vertical axis.
    let mut ring_ticks = Vec::with_capacity(4);
    for (ring_frac, lbl) in RADAR_RING_FRACTIONS.into_iter().zip(RADAR_RING_LABELS) {
        let rr = max_r * ring_frac;
        let anchor = Pos2::new(center.x + 6.0, center.y - rr + 8.0);
        let w = (lbl.len() as f32 * 7.4 + 4.0).max(34.0);
        let tick_rect = Rect::from_min_max(
            Pos2::new(anchor.x - 1.0, anchor.y - 7.0),
            Pos2::new(anchor.x + w, anchor.y + 7.0),
        );
        ring_ticks.push((anchor, tick_rect, lbl));
    }

    // 2. Central Gateway hub label bounding rect (`Gateway` + subnet).
    let gw_sub = subnet.split('/').next().unwrap_or("Local Host");
    let gw_w = (gw_sub.len().max(7) as f32 * 7.4 + 10.0).max(74.0);
    let gateway_rect = Rect::from_min_max(
        Pos2::new(center.x - gw_w * 0.5, center.y + 30.0),
        Pos2::new(center.x + gw_w * 0.5, center.y + 60.0),
    );

    let mut obstacles: Vec<Rect> = Vec::with_capacity(1 + ring_ticks.len() + nodes.len() * 2);
    obstacles.push(gateway_rect);
    for (_, tr, _) in &ring_ticks {
        obstacles.push(*tr);
    }

    // 3. Endpoint hostname labels projected radially outward from center.
    let mut host_labels = Vec::with_capacity(nodes.len());
    for node in nodes {
        let host = &hosts[node.host_index];
        let selected = selected_ip == Some(host.ip.as_str());
        let node_r = if selected { 22.0 } else { 18.0 };
        let label = if host.hostname.is_empty() {
            host.ip.to_string()
        } else {
            host.hostname.to_string()
        };
        let lbl_w = (label.len() as f32 * 7.2 + 8.0).max(48.0);
        let lbl_h = 15.0_f32;
        let radial = node.pos - center;
        let dist = radial.length().max(1.0);
        let dir = radial / dist;
        let upper = node.pos.y < center.y;

        // Place above upper-half nodes and below lower-half nodes, offset clear of centerline.
        let base_y = if upper {
            node.pos.y - node_r - 12.0
        } else {
            node.pos.y + node_r + 12.0
        };
        let mut base_x = node.pos.x + dir.x * 12.0;

        // Keep upper-half labels clear of north ring ticks (x in [center.x + 4, center.x + 56]).
        if upper {
            if node.pos.x <= center.x {
                let max_center_x = center.x - 6.0 - lbl_w * 0.5;
                base_x = base_x.min(max_center_x);
            } else {
                let min_center_x = center.x + 62.0 + lbl_w * 0.5;
                base_x = base_x.max(min_center_x);
            }
        } else if (node.pos.y - center.y).abs() < 78.0 {
            // Near horizontal midline: keep clear of Gateway label block left/right.
            if node.pos.x < center.x {
                base_x = base_x.min(gateway_rect.left() - 8.0 - lbl_w * 0.5);
            } else {
                base_x = base_x.max(gateway_rect.right() + 8.0 + lbl_w * 0.5);
            }
        }

        let mut lbl_rect = clamp_rect_inside(
            Rect::from_center_size(Pos2::new(base_x, base_y), Vec2::new(lbl_w, lbl_h)),
            safe_bounds,
        );

        // Deterministic radial nudge if any obstacle still intersects.
        if obstacles
            .iter()
            .any(|o| rects_overlap_padded(lbl_rect, *o, 2.0))
        {
            let step_y = if upper { -12.0 } else { 12.0 };
            for k in 1..=6 {
                let cand = clamp_rect_inside(
                    lbl_rect.translate(Vec2::new(dir.x * (k as f32 * 8.0), step_y * k as f32)),
                    safe_bounds,
                );
                if !obstacles
                    .iter()
                    .any(|o| rects_overlap_padded(cand, *o, 2.0))
                {
                    lbl_rect = cand;
                    break;
                }
            }
        }

        obstacles.push(lbl_rect);
        host_labels.push((lbl_rect.center(), Align2::CENTER_CENTER, lbl_rect, label));
    }

    // 4. Latency pills placed along each arc with collision avoidance against all labels & hub text.
    let mut latency_pills = Vec::with_capacity(nodes.len());
    let pill_size = Vec2::new(54.0, 18.0);
    for (idx, node) in nodes.iter().enumerate() {
        let Some(ms) = node.latency_ms else {
            continue;
        };
        let pill_txt = format!("{ms:.1} ms");
        let radial = node.pos - center;
        let len = radial.length().max(1.0);
        let dir = radial / len;
        let perp = Vec2::new(-dir.y, dir.x);

        let mut candidates = Vec::with_capacity(14);
        for t in [0.56_f32, 0.50, 0.62, 0.45, 0.68] {
            candidates.push(cubic_bezier(
                center,
                node.control_a,
                node.control_b,
                node.pos,
                t,
            ));
        }
        let mid = cubic_bezier(center, node.control_a, node.control_b, node.pos, 0.54);
        for offset in [14.0_f32, -14.0, 24.0, -24.0, 34.0, -34.0] {
            candidates.push(mid + perp * offset);
        }
        let outward_y = if node.pos.y < center.y { 26.0 } else { -26.0 };
        candidates.push(node.pos + Vec2::new(dir.x * 36.0, outward_y));
        candidates.push(node.pos + Vec2::new(-dir.x * 36.0, outward_y));

        let mut chosen = clamp_rect_inside(Rect::from_center_size(mid, pill_size), safe_bounds);
        for c in candidates {
            let cand = clamp_rect_inside(Rect::from_center_size(c, pill_size), safe_bounds);
            if !obstacles
                .iter()
                .any(|o| rects_overlap_padded(cand, *o, 2.0))
            {
                chosen = cand;
                break;
            }
        }
        obstacles.push(chosen);
        latency_pills.push((idx, chosen, pill_txt));
    }

    RadarLabelGeometry {
        ring_ticks,
        gateway_rect,
        host_labels,
        latency_pills,
    }
}

fn paint_gateview_radar(
    ui: &mut egui::Ui,
    hosts: &[LanHostEntry],
    subnet: &str,
    zoom: f32,
    selected_ip: Option<&str>,
    tokens: &ResolvedStyleTokens,
) -> Option<String> {
    let height = (ui.available_height() - 12.0).clamp(320.0, 520.0);
    let width = ui.available_width().max(260.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter_at(rect);

    let bg = if ui.visuals().dark_mode {
        Color32::from_rgb(8, 12, 18)
    } else {
        Color32::from_rgb(235, 240, 246)
    };
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(
                tokens.border.r(),
                tokens.border.g(),
                tokens.border.b(),
                120,
            ),
        ),
        StrokeKind::Inside,
    );

    // Subtle Gateview micro-dotted backdrop grid.
    let dot_step = 16.0_f32;
    let dot_col = Color32::from_rgba_unmultiplied(
        tokens.text_muted.r(),
        tokens.text_muted.g(),
        tokens.text_muted.b(),
        if ui.visuals().dark_mode { 36 } else { 48 },
    );
    let mut dy = rect.top() + 10.0;
    while dy < rect.bottom() - 8.0 {
        let mut dx = rect.left() + 10.0;
        while dx < rect.right() - 8.0 {
            painter.circle_filled(Pos2::new(dx, dy), 0.9, dot_col);
            dx += dot_step;
        }
        dy += dot_step;
    }

    let center = rect.center();
    let max_r = (rect.width().min(rect.height()) * 0.44 * zoom.clamp(0.6, 2.0)).max(24.0);
    let ring_col = Color32::from_rgba_unmultiplied(
        tokens.border.r(),
        tokens.border.g(),
        tokens.border.b(),
        96,
    );
    // Cardinal compass crosshair lines & outer ticks.
    painter.hline(rect.x_range(), center.y, Stroke::new(0.8, ring_col));
    painter.vline(center.x, rect.y_range(), Stroke::new(0.8, ring_col));
    let nodes = layout_radar_nodes(rect, hosts, zoom);
    let geom = compute_radar_label_geometry(rect, hosts, &nodes, zoom, subnet, selected_ip);

    for (ring_frac, (anchor, _, lbl)) in RADAR_RING_FRACTIONS
        .into_iter()
        .zip(geom.ring_ticks.iter().copied())
    {
        let rr = max_r * ring_frac;
        painter.circle_stroke(center, rr, Stroke::new(1.0, ring_col));
        painter.text(
            anchor,
            Align2::LEFT_CENTER,
            lbl,
            FontId::monospace(TEXT_CAPTION),
            tokens.text_muted,
        );
    }
    for i in 0..12 {
        let a = (i as f32 / 12.0) * std::f32::consts::TAU;
        let r0 = max_r * 0.90;
        let r1 = r0 + 6.0;
        painter.line_segment(
            [
                Pos2::new(center.x + a.cos() * r0, center.y + a.sin() * r0),
                Pos2::new(center.x + a.cos() * r1, center.y + a.sin() * r1),
            ],
            Stroke::new(1.0, ring_col),
        );
    }

    let click_pos = if resp.clicked() {
        resp.interact_pointer_pos()
    } else {
        None
    };
    let mut clicked_ip: Option<String> = None;

    // Curved latency arcs.
    for node in &nodes {
        let host = &hosts[node.host_index];
        let selected = selected_ip == Some(host.ip.as_str());
        let arc_col = latency_color(ui, node.latency_ms);
        let steps = 20usize;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|k| {
                cubic_bezier(
                    center,
                    node.control_a,
                    node.control_b,
                    node.pos,
                    k as f32 / steps as f32,
                )
            })
            .collect();
        painter.add(Shape::line(
            pts,
            Stroke::new(
                if selected { 2.6 } else { 1.6 },
                Color32::from_rgba_unmultiplied(
                    arc_col.r(),
                    arc_col.g(),
                    arc_col.b(),
                    if selected { 245 } else { 175 },
                ),
            ),
        ));
    }

    // Inline latency pills positioned without overlapping hub, ring ticks, or host labels.
    for (node_idx, pill, pill_txt) in &geom.latency_pills {
        let arc_col = latency_color(ui, nodes[*node_idx].latency_ms);
        painter.rect_filled(*pill, CornerRadius::same(9), bg);
        painter.rect_stroke(
            *pill,
            CornerRadius::same(9),
            Stroke::new(1.0, arc_col),
            StrokeKind::Inside,
        );
        painter.text(
            pill.center(),
            Align2::CENTER_CENTER,
            pill_txt,
            FontId::monospace(TEXT_CAPTION),
            arc_col,
        );
    }

    // Endpoint nodes + radially projected host labels.
    for (node, (lbl_pos, lbl_align, _, label)) in nodes.iter().zip(geom.host_labels.iter()) {
        let host = &hosts[node.host_index];
        let selected = selected_ip == Some(host.ip.as_str());
        let col = latency_color(ui, node.latency_ms);
        let node_r = if selected { 22.0 } else { 18.0 };
        if selected {
            painter.circle_stroke(node.pos, node_r + 5.0, Stroke::new(2.0, tokens.accent));
        }
        painter.circle_filled(
            node.pos,
            node_r,
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 52),
        );
        painter.circle_stroke(node.pos, node_r, Stroke::new(2.0, col));
        painter.circle_filled(node.pos, 4.5, col);
        painter.text(
            *lbl_pos,
            *lbl_align,
            label,
            font_semibold(TEXT_CAPTION),
            tokens.text_primary,
        );
        if let Some(cp) = click_pos
            && cp.distance(node.pos) <= node_r + 10.0
        {
            clicked_ip = Some(host.ip.to_string());
        }
    }

    // Central Gateway Hub node.
    let gw_col = Color32::from_rgb(20, 184, 166);
    painter.circle_filled(
        center,
        26.0,
        Color32::from_rgba_unmultiplied(gw_col.r(), gw_col.g(), gw_col.b(), 64),
    );
    painter.circle_stroke(center, 26.0, Stroke::new(2.2, gw_col));
    painter.rect_filled(
        Rect::from_center_size(center, Vec2::new(20.0, 10.0)),
        CornerRadius::same(2),
        gw_col,
    );
    let gw_sub = subnet.split('/').next().unwrap_or("Local Host");
    painter.text(
        Pos2::new(center.x, center.y + 38.0),
        Align2::CENTER_CENTER,
        "Gateway",
        font_semibold(TEXT_CAPTION),
        tokens.text_primary,
    );
    painter.text(
        Pos2::new(center.x, center.y + 52.0),
        Align2::CENTER_CENTER,
        gw_sub,
        FontId::monospace(TEXT_CAPTION),
        tokens.text_secondary,
    );

    if hosts.is_empty() {
        painter.text(
            Pos2::new(center.x, center.y - 54.0),
            Align2::CENTER_CENTER,
            "No LAN hosts discovered yet. Click Rescan to probe subnet.",
            FontId::proportional(TEXT_BODY),
            tokens.text_secondary,
        );
    }

    clicked_ip
}

#[allow(dead_code)]
pub(crate) fn sparkline_text(samples: &VecDeque<f64>) -> String {
    if samples.is_empty() {
        return "·".to_string();
    }
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max_v = samples.iter().copied().fold(0.0_f64, f64::max).max(1.0);
    samples
        .iter()
        .rev()
        .take(16)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|&v| {
            let idx = ((v / max_v).clamp(0.0, 1.0) * 7.0).round() as usize;
            BARS[idx.min(7)]
        })
        .collect()
}

fn wifi_signal_fraction(rssi: &Metric<f64>) -> Option<f32> {
    match rssi.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => {
            Some(((value + 95.0) / 55.0).clamp(0.05, 1.0) as f32)
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_wireless_radar_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    wifi_slot: &Arc<Mutex<Option<WirelessScanReport>>>,
    lan_slot: &Arc<Mutex<Option<LanRadarReport>>>,
    accent: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) {
    if cache.wifi_report.is_none() && cache.lan_report.is_none() && !cache.wifi_scanning {
        trigger_wireless_scans(Arc::clone(wifi_slot), Arc::clone(lan_slot), cache);
    }

    let conn_summary = if let Some(ref rep) = cache.wifi_report {
        if let Some(conn) = rep.networks.iter().find(|n| n.is_connected) {
            format!(
                "{} · {}",
                rep.connected_ssid.as_deref().unwrap_or("Connected"),
                conn.rssi_dbm.format_with_unit(0, "dBm")
            )
        } else {
            format!("LAN {}", cache.subnet_input)
        }
    } else {
        "Scanning...".to_string()
    };

    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            hig_view_header(
                ui,
                "Network Radar",
                "Gateview-style latency ring map, discovered devices, and Wi-Fi spectrum.",
                accent,
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let tone = if cache.wifi_scanning || cache.lan_scanning {
                StatusTone::Info
            } else {
                StatusTone::Neutral
            };
            kit_status_pill(ui, &conn_summary, tone, spec, tokens);
        });
    });

    let wifi_redacted = HostPlatform::current().is_macos()
        && cache.wifi_report.as_ref().is_some_and(|rep| {
            rep.connected_ssid
                .as_deref()
                .is_none_or(|s| s.contains("redacted") || s.contains("Redacted") || s.is_empty())
                || rep
                    .networks
                    .iter()
                    .any(|n| n.ssid.contains("redacted") || n.ssid.contains("Redacted"))
        });
    if wifi_redacted {
        if draw_slim_permission_banner(
            ui,
            SlimBannerSpec {
                id_salt: "wifi_location",
                badge: "Location Services",
                badge_color: hig_amber(ui),
                message: "macOS hides Wi-Fi SSID names until Location Services is enabled for Nexus.",
                action_label: Some("Open Location Services"),
                copy_cmd: None,
                accent,
            },
            &mut cache.banner_dismissed_wifi,
        ) {
            open_macos_privacy_pane(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices",
            );
        }
        if !cache.banner_dismissed_wifi {
            ui.add_space(SPACE_XS);
        }
    }

    // Compact top toolbar using kit_sub_tab_strip for LAN Radar / Wi-Fi Spectrum.
    let view_key = view_motion_key(GuiView::WirelessRadar);
    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let mut tab_idx = match cache.wireless_radar_tab {
                WirelessRadarTab::LanRadar => 0,
                WirelessRadarTab::WifiSpectrum => 1,
            };
            if kit_sub_tab_strip(
                ui,
                "network_radar_subtabs",
                view_key,
                &["LAN Radar", "Wi-Fi Spectrum"],
                &mut tab_idx,
                spec,
                tokens,
                reduced_motion,
            ) {
                cache.wireless_radar_tab = match tab_idx {
                    0 => WirelessRadarTab::LanRadar,
                    _ => WirelessRadarTab::WifiSpectrum,
                };
            }
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut cache.subnet_input)
                    .hint_text("192.0.2.0/24")
                    .desired_width(136.0),
            );
            if kit_button(ui, "Rescan", KitButtonKind::Secondary, 0.0, spec, tokens).clicked() {
                trigger_wireless_scans(Arc::clone(wifi_slot), Arc::clone(lan_slot), cache);
            }
            if cache.wireless_radar_tab == WirelessRadarTab::LanRadar {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit_button(ui, "Fit", KitButtonKind::Secondary, 0.0, spec, tokens).clicked()
                    {
                        cache.radar_zoom = 1.0;
                    }
                    if kit_button(ui, "+", KitButtonKind::Secondary, 28.0, spec, tokens).clicked() {
                        cache.radar_zoom = (cache.radar_zoom + 0.15).clamp(0.6, 2.0);
                    }
                    ui.label(
                        RichText::new(format!("{:.0}%", cache.radar_zoom * 100.0))
                            .font(FontId::monospace(TEXT_CAPTION)),
                    );
                    if kit_button(ui, "-", KitButtonKind::Secondary, 28.0, spec, tokens).clicked() {
                        cache.radar_zoom = (cache.radar_zoom - 0.15).clamp(0.6, 2.0);
                    }
                });
            }
        });
    });
    ui.add_space(SPACE_SM);

    match cache.wireless_radar_tab {
        WirelessRadarTab::LanRadar => {
            let hosts: Vec<LanHostEntry> = cache
                .lan_report
                .as_ref()
                .map(|r| r.hosts.clone())
                .unwrap_or_default();
            let avail_w = ui.available_width().max(260.0);
            let draw_devices = |ui: &mut egui::Ui, selected_ip: &mut Option<String>| {
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(ui, "Discovered Devices", "", accent);
                    if hosts.is_empty() {
                        ui.label(
                            RichText::new(if cache.lan_scanning {
                                "Probing local subnet..."
                            } else {
                                "No active LAN hosts found."
                            })
                            .color(tokens.text_muted),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("radar_devices_scroll")
                            .max_height((ui.available_height() - 16.0).clamp(240.0, 480.0))
                            .show(ui, |ui| {
                                for h in &hosts {
                                    let is_sel = selected_ip.as_deref() == Some(h.ip.as_str());
                                    let lat = match h.latency_ms.reading {
                                        MetricReading::Measured { value, .. }
                                            if value.is_finite() =>
                                        {
                                            Some(value)
                                        }
                                        _ => None,
                                    };
                                    let lat_txt = lat
                                        .map(|ms| format!("{ms:.1} ms"))
                                        .unwrap_or_else(|| "—".to_string());
                                    let frame_resp = egui::Frame::new()
                                        .fill(if is_sel {
                                            Color32::from_rgba_unmultiplied(
                                                tokens.accent.r(),
                                                tokens.accent.g(),
                                                tokens.accent.b(),
                                                30,
                                            )
                                        } else {
                                            tokens.elevated_fill
                                        })
                                        .stroke(Stroke::new(
                                            if is_sel { 1.5 } else { 1.0 },
                                            if is_sel { tokens.accent } else { tokens.border },
                                        ))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::same(SPACE_SM as i8))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let name = if h.hostname.is_empty() {
                                                    h.ip.as_str()
                                                } else {
                                                    h.hostname.as_str()
                                                };
                                                ui.label(
                                                    RichText::new(name)
                                                        .font(font_semibold(TEXT_BODY))
                                                        .color(tokens.text_primary),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        kit_status_pill(
                                                            ui,
                                                            &lat_txt,
                                                            latency_tone(lat),
                                                            spec,
                                                            tokens,
                                                        );
                                                    },
                                                );
                                            });
                                            let meta = match (h.mac.as_deref(), h.vendor.as_deref())
                                            {
                                                (Some(m), Some(v)) if !v.is_empty() => {
                                                    format!("{} · {m} · {v}", h.ip)
                                                }
                                                (Some(m), _) => format!("{} · {m}", h.ip),
                                                (None, Some(v)) if !v.is_empty() => {
                                                    format!("{} · {v}", h.ip)
                                                }
                                                _ => h.ip.to_string(),
                                            };
                                            ui.label(
                                                RichText::new(format_slashed_zero_telemetry(&meta))
                                                    .font(FontId::monospace(TEXT_CAPTION))
                                                    .color(tokens.text_secondary),
                                            );
                                            if !h.open_ports.is_empty() {
                                                ui.add_space(3.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    for p in h.open_ports.iter().take(6) {
                                                        kit_status_pill(
                                                            ui,
                                                            &format!("{}", p.port),
                                                            StatusTone::Neutral,
                                                            spec,
                                                            tokens,
                                                        );
                                                    }
                                                });
                                            }
                                        })
                                        .response
                                        .interact(Sense::click())
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if frame_resp.clicked() {
                                        *selected_ip = Some(h.ip.to_string());
                                    }
                                    ui.add_space(SPACE_XS);
                                }
                            });
                    }
                });
            };

            if avail_w >= 760.0 {
                let left_w = (avail_w * 0.61).max(320.0);
                let right_w = (avail_w - left_w - SPACE_SM).max(220.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        if let Some(ip) = paint_gateview_radar(
                            ui,
                            &hosts,
                            &cache.subnet_input,
                            cache.radar_zoom,
                            cache.selected_lan_host_ip.as_deref(),
                            tokens,
                        ) {
                            cache.selected_lan_host_ip = Some(ip);
                        }
                    });
                    ui.add_space(SPACE_SM);
                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        draw_devices(ui, &mut cache.selected_lan_host_ip);
                    });
                });
            } else {
                if let Some(ip) = paint_gateview_radar(
                    ui,
                    &hosts,
                    &cache.subnet_input,
                    cache.radar_zoom,
                    cache.selected_lan_host_ip.as_deref(),
                    tokens,
                ) {
                    cache.selected_lan_host_ip = Some(ip);
                }
                ui.add_space(SPACE_SM);
                draw_devices(ui, &mut cache.selected_lan_host_ip);
            }
        }
        WirelessRadarTab::WifiSpectrum => {
            let table_h = (ui.available_height() - 28.0).clamp(220.0, 520.0);
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Wi-Fi Spectrum",
                    "Nearby access points with band classification, signal quality, and security.",
                    accent,
                );
                if let Some(ref rep) = cache.wifi_report {
                    if rep.networks.is_empty() {
                        ui.label(
                            RichText::new("No Wi-Fi networks detected in the latest scan.")
                                .color(tokens.text_muted),
                        );
                    } else {
                        egui::ScrollArea::both()
                            .id_salt("wifi_scroll")
                            .auto_shrink([false, false])
                            .max_height(table_h)
                            .show(ui, |ui| {
                                egui::Grid::new("wifi_net_grid")
                                    .num_columns(7)
                                    .striped(true)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        for hdr in [
                                            "SSID", "Band", "Ch", "Quality", "RSSI", "Noise",
                                            "Security",
                                        ] {
                                            ui.label(
                                                RichText::new(hdr)
                                                    .font(font_semibold(TEXT_CAPTION))
                                                    .color(tokens.text_secondary),
                                            );
                                        }
                                        ui.end_row();
                                        for n in &rep.networks {
                                            ui.horizontal(|ui| {
                                                ui.add_sized(
                                                    [180.0, 20.0],
                                                    egui::Label::new(n.ssid.as_str()).truncate(),
                                                );
                                                if n.is_connected {
                                                    kit_status_pill(
                                                        ui,
                                                        "Connected",
                                                        StatusTone::Healthy,
                                                        spec,
                                                        tokens,
                                                    );
                                                }
                                            });
                                            let band_col = match n.band {
                                                WifiBand::Band6GHz => hig_green(ui),
                                                WifiBand::Band5GHz => hig_blue(ui),
                                                WifiBand::Band2_4GHz => hig_amber(ui),
                                                WifiBand::Unknown => hig_gray(ui),
                                            };
                                            hig_status_pill(ui, n.band.as_str(), band_col);
                                            ui.label(
                                                RichText::new(n.channel.to_string())
                                                    .font(FontId::monospace(TEXT_BODY)),
                                            );
                                            if let Some(frac) = wifi_signal_fraction(&n.rssi_dbm) {
                                                let q_col = if frac > 0.65 {
                                                    hig_green(ui)
                                                } else if frac > 0.35 {
                                                    hig_amber(ui)
                                                } else {
                                                    hig_red(ui)
                                                };
                                                kit_meter(ui, 64.0, 7.0, frac, q_col, spec, tokens);
                                            } else {
                                                ui.label("—");
                                            }
                                            ui.label(
                                                RichText::new(
                                                    n.rssi_dbm.format_with_unit(0, "dBm"),
                                                )
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    n.noise_dbm.format_with_unit(0, "dBm"),
                                                )
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                            ui.add_sized(
                                                [140.0, 20.0],
                                                egui::Label::new(n.security.as_str()).truncate(),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                } else {
                    ui.label(
                        RichText::new("Scanning Wi-Fi networks in background...")
                            .color(tokens.text_muted),
                    );
                }
            });
        }
    }
}

#[cfg(test)]
mod radar_geometry_tests {
    use super::*;
    use nexus_core::{LanPortEntry, MetricProvenance, MetricQuality, SourceId};

    fn host(ip: &str, lat_ms: Option<f64>) -> LanHostEntry {
        let prov = MetricProvenance {
            source: SourceId(1),
            unit_tag: None,
            sampled_at_ns: 0,
            window_ns: 0,
            quality: MetricQuality::Authoritative,
            contributed_by_stale: false,
        };
        let latency_ms = match lat_ms {
            Some(v) => Metric {
                reading: MetricReading::Measured {
                    value: v,
                    stale: false,
                },
                provenance: prov,
            },
            None => Metric {
                reading: MetricReading::Unavailable(nexus_core::UnavailableReason::NotYetAvailable),
                provenance: prov,
            },
        };
        LanHostEntry {
            ip: ip.into(),
            hostname: ip.into(),
            mac: Some("aa:bb:cc:dd:ee:ff".into()),
            vendor: Some("Test".into()),
            latency_ms,
            open_ports: vec![LanPortEntry {
                port: 443,
                protocol: "tcp".into(),
                state: "open".into(),
                service: "https".into(),
                version: "".into(),
            }],
            os_guess: None,
        }
    }

    #[test]
    fn radar_ring_fraction_maps_latency_monotonically_and_clamps() {
        let r0 = radar_ring_fraction(Some(0.4));
        let r1 = radar_ring_fraction(Some(3.0));
        let r2 = radar_ring_fraction(Some(12.0));
        let r3 = radar_ring_fraction(Some(35.0));
        let r4 = radar_ring_fraction(Some(150.0));
        assert!(r0 < r1 && r1 < r2 && r2 < r3 && r3 < r4);
        assert!(radar_ring_fraction(None).is_finite());
        assert!(radar_ring_fraction(Some(f64::NAN)).is_finite());
        assert!(radar_ring_fraction(Some(-5.0)).is_finite());
    }

    #[test]
    fn layout_radar_nodes_is_zero_size_safe_and_finite() {
        let hosts = [
            host("192.0.2.8", Some(1.2)),
            host("192.0.2.20", Some(0.8)),
            host("192.0.2.35", Some(86.0)),
            host("192.0.2.99", None),
        ];
        assert!(layout_radar_nodes(Rect::ZERO, &hosts, 1.0).is_empty());
        assert!(
            layout_radar_nodes(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(4.0, 4.0)),
                &hosts,
                1.0
            )
            .is_empty()
        );
        let nodes = layout_radar_nodes(
            Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 440.0)),
            &hosts,
            1.0,
        );
        assert_eq!(nodes.len(), hosts.len());
        for n in &nodes {
            assert!(n.pos.x.is_finite() && n.pos.y.is_finite());
            assert!(n.control_a.x.is_finite() && n.control_b.y.is_finite());
            assert!((0.0..=1.0).contains(&n.ring_fraction));
        }
    }

    #[test]
    fn network_radar_view_renders_gateview_canvas_and_wifi_spectrum() {
        use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
        use nexus_core::DisplayMode;

        let ctx = egui::Context::default();
        let style = UiStyle::NexusModern;
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        let mut cache = PlatformDataCache::new();
        cache.wifi_report = Some(WirelessScanReport {
            interface: "en0".into(),
            connected_ssid: Some("OfficeWiFi".into()),
            networks: Vec::new(),
            notes: "".into(),
        });
        cache.lan_report = Some(LanRadarReport {
            subnet: "192.0.2.0/24".into(),
            scanner_backend: "test".into(),
            elapsed_ms: 12,
            hosts: vec![
                host("192.0.2.8", Some(1.2)),
                host("192.0.2.20", Some(0.8)),
                host("192.0.2.35", Some(86.0)),
            ],
            notes: "".into(),
        });
        let wifi_slot = Arc::new(Mutex::new(None));
        let lan_slot = Arc::new(Mutex::new(None));
        for tab in [WirelessRadarTab::LanRadar, WirelessRadarTab::WifiSpectrum] {
            cache.wireless_radar_tab = tab;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1180.0, 740.0))),
                    ..Default::default()
                },
                |ui| {
                    draw_wireless_radar_view(
                        ui,
                        &mut cache,
                        &wifi_slot,
                        &lan_slot,
                        tokens.accent,
                        style.spec(),
                        &tokens,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty(), "{tab:?} rendered empty");
        }
    }

    #[test]
    fn demo_radar_labels_pills_ticks_and_gateway_never_overlap() {
        let report = crate::views::redact::demo_lan_report();
        // Default 1280x800 window gives the left 60% radar canvas ~620x520 (and >=540x480 compact).
        for (w, h) in [(620.0_f32, 520.0_f32), (560.0_f32, 480.0_f32)] {
            let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let nodes = layout_radar_nodes(canvas, &report.hosts, 1.0);
            let geom = compute_radar_label_geometry(
                canvas,
                &report.hosts,
                &nodes,
                1.0,
                report.subnet.as_str(),
                None,
            );
            assert_eq!(geom.host_labels.len(), report.hosts.len());
            assert_eq!(geom.latency_pills.len(), report.hosts.len());
            assert_eq!(geom.ring_ticks.len(), 4);

            let mut labeled: Vec<(String, Rect)> = Vec::new();
            labeled.push(("Gateway".to_string(), geom.gateway_rect));
            for (_, r, lbl) in &geom.ring_ticks {
                labeled.push((format!("ring:{lbl}"), *r));
            }
            for (_, _, r, lbl) in &geom.host_labels {
                assert!(
                    canvas.contains_rect(*r),
                    "host label {lbl} overflows canvas {w}x{h}: {r:?}"
                );
                labeled.push((format!("host:{lbl}"), *r));
            }
            for (_, r, txt) in &geom.latency_pills {
                assert!(
                    canvas.contains_rect(*r),
                    "latency pill {txt} overflows canvas {w}x{h}: {r:?}"
                );
                labeled.push((format!("pill:{txt}"), *r));
            }

            for i in 0..labeled.len() {
                for j in (i + 1)..labeled.len() {
                    assert!(
                        !labeled[i].1.intersects(labeled[j].1),
                        "overlap on {w}x{h} between {} ({:?}) and {} ({:?})",
                        labeled[i].0,
                        labeled[i].1,
                        labeled[j].0,
                        labeled[j].1
                    );
                }
            }
        }
    }
}
