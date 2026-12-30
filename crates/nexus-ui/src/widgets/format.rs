#![forbid(unsafe_code)]

use crate::faces::{CompressedHistoryGraph, SensorPath, SensorValue};
use egui::Color32;
use nexus_core::{HostPlatform, Metric, MetricReading, SystemSnapshot};

/// Formats a Unix epoch timestamp (seconds) as `YYYY-MM-DD HH:MM:SS UTC`.
pub fn format_unix_timestamp_utc(ts_secs: i64) -> String {
    let days = ts_secs.div_euclid(86_400);
    let secs_of_day = ts_secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02} UTC")
}

pub fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// A chart value with its unit. `B/s` reads as KiB/s, MiB/s, GiB/s through `format_bytes`.
pub fn format_chart_value(v: f64, unit: &str, decimals: usize) -> String {
    if unit == "B/s" {
        format!("{}/s", format_bytes(v.max(0.0) as u64))
    } else {
        format!("{v:.decimals$}{unit}")
    }
}

pub fn format_metric_bytes(m: &Metric<f64>) -> String {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => format_bytes(value as u64),
        _ => m.format_with_unit(1, "B"),
    }
}

pub fn srgb_to_color32(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0) as u8,
    )
}

pub fn srgb_rgba_to_color32(rgba: [f32; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (rgba[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[3].clamp(0.0, 1.0) * 255.0) as u8,
    )
}

pub fn metric_mib(m: &Metric<f64>) -> f64 {
    match m.reading {
        MetricReading::Measured { value, .. } => value / (1024.0 * 1024.0),
        _ => 0.0,
    }
}

pub(crate) fn mean_opt(vals: &[Option<f64>]) -> Option<f64> {
    let mut sum = 0.0;
    let mut cnt = 0usize;
    for v in vals.iter().flatten() {
        if v.is_finite() {
            sum += *v;
            cnt += 1;
        }
    }
    if cnt > 0 {
        Some(sum / cnt as f64)
    } else {
        None
    }
}

#[allow(dead_code)]
pub(crate) fn fmt_opt(val: Option<f64>, unit: &str) -> String {
    match val {
        Some(v) if unit.is_empty() => format!("{v:.1}"),
        Some(v) => format!("{v:.1} {unit}"),
        None => "null".to_string(),
    }
}

pub(crate) fn measured_opt(m: &Metric<f64>) -> Option<f64> {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => Some(value),
        _ => None,
    }
}

pub(crate) fn measured_zero(m: &Metric<f64>) -> f64 {
    measured_opt(m).unwrap_or(0.0)
}

pub(crate) fn sum_measured_metrics<'a>(
    iter: impl IntoIterator<Item = &'a Metric<f64>>,
) -> Option<f64> {
    let mut sum = 0.0;
    let mut any = false;
    for m in iter {
        if let Some(v) = measured_opt(m) {
            sum += v;
            any = true;
        }
    }
    any.then_some(sum)
}

pub(crate) fn push_graph_sample(
    graph: &mut CompressedHistoryGraph,
    pre_sec: f64,
    sec: f64,
    seed_two_points: bool,
    val: Option<f64>,
) {
    let clean = val.filter(|v| v.is_finite());
    if seed_two_points {
        graph.push_raw(pre_sec, clean);
    }
    graph.push_raw(sec, clean);
}

pub(crate) fn push_graph_metric(
    graph: &mut CompressedHistoryGraph,
    pre_sec: f64,
    sec: f64,
    seed_two_points: bool,
    m: &Metric<f64>,
) {
    if seed_two_points {
        graph.push_metric(pre_sec, m);
    }
    graph.push_metric(sec, m);
}

pub(crate) fn format_metric_with_unit(m: &Metric<f64>, unit: &str) -> String {
    if unit == "B/s" {
        format!("{}/s", format_metric_bytes(m))
    } else {
        m.format_with_unit(1, unit)
    }
}

/// A sensor value with its unit. Bytes per second read as KiB/s, MiB/s, GiB/s.
pub(crate) fn format_sensor_value(v: &SensorValue, unit: &str) -> String {
    match v {
        SensorValue::Numeric(m) => format_metric_with_unit(m, unit),
        other => other.format_display(unit),
    }
}

/// A 76 px ring gauge: track, arc for `frac` (None draws only the track), the value text and
/// a caption. The `gauge` face draws with it.
pub(crate) fn human_sensor_subtitle(sp: &SensorPath, snap: &SystemSnapshot) -> String {
    let plat = HostPlatform::current();
    match (
        sp.category.as_str(),
        sp.instance.as_str(),
        sp.metric.as_str(),
    ) {
        ("cpu", "total", "utilization") => "Host CPU utilization".to_string(),
        ("cpu", "[Group:AllCores]", "utilization") => "Per-core CPU utilization".to_string(),
        ("cpu", "[P-Cluster]", _) => "Performance core cluster".to_string(),
        ("cpu", "[E-Cluster]", _) => "Efficiency core cluster".to_string(),
        ("memory", "system", "used_percent") => "Physical memory utilization".to_string(),
        ("memory", "system", "pressure") => match plat {
            HostPlatform::MacOs => "macOS memory pressure index".to_string(),
            HostPlatform::Windows => "Windows memory pressure index".to_string(),
            HostPlatform::Linux => "Linux memory pressure index".to_string(),
        },
        ("gpu", "0", "utilization") => {
            if plat.is_macos() {
                "Apple Silicon GPU activity".to_string()
            } else if !snap.system.gpu_model.is_empty() {
                format!("{} GPU activity", snap.system.gpu_model)
            } else {
                "Dedicated / integrated GPU activity".to_string()
            }
        }
        ("soc", "package", "watts") => "Processor & GPU package power".to_string(),
        ("soc", "p_cluster", "residency") => "Processor core & cluster residency".to_string(),
        ("soc", "e_cluster", "residency") => "Efficiency core cluster residency".to_string(),
        ("thermal", _, "celsius") => "Hardware thermal sensor".to_string(),
        ("disk", _, "categories") => "Storage category breakdown".to_string(),
        ("os", "system", "uptime") => "System host uptime".to_string(),
        (cat, inst, met) => {
            let pretty_inst = inst
                .trim_start_matches('[')
                .trim_end_matches(']')
                .replace('_', " ");
            let pretty_met = met.replace('_', " ");
            format!(
                "{} · {} ({})",
                cat.to_ascii_uppercase(),
                pretty_inst,
                pretty_met
            )
        }
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;

    #[test]
    fn format_unix_timestamp_utc_formats_known_epoch() {
        assert_eq!(format_unix_timestamp_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(
            format_unix_timestamp_utc(1_700_000_000),
            "2023-11-14 22:13:20 UTC"
        );
    }
}
