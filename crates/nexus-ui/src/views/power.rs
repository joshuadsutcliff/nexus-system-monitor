#![forbid(unsafe_code)]

use crate::style::{GeometrySpec, ResolvedStyleTokens, StyleSpec};
use crate::style_painters::format_slashed_zero_telemetry;
use crate::theme::spacing::{
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, font_semibold,
};
use crate::views::system_info::measured_val_f64;
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_gray, hig_green, hig_view_header,
};
use crate::widgets::kit::{
    KitButtonKind, StatusTone, kit_button, kit_meter, kit_status_pill, kit_toggle,
};
use crate::widgets::meters::draw_hig_progress_bar;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use nexus_automation::PerformanceProfileService;
use nexus_core::{HostPlatform, Metric, MetricReading, SystemSnapshot};

fn paint_recessed_tile(
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    fallback_radius: f32,
) -> egui::Shape {
    let r = CornerRadius::same(
        GeometrySpec::inner_radius(spec.geometry.card_radius, fallback_radius)
            .round()
            .clamp(0.0, 255.0) as u8,
    );
    egui::Shape::rect_filled(rect, r, tokens.elevated_fill)
}

fn paint_recessed_tile_shapes(
    rect: Rect,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    fallback_radius: f32,
) -> Vec<egui::Shape> {
    let r = CornerRadius::same(
        GeometrySpec::inner_radius(spec.geometry.card_radius, fallback_radius)
            .round()
            .clamp(0.0, 255.0) as u8,
    );
    vec![
        paint_recessed_tile(rect, spec, tokens, fallback_radius),
        egui::Shape::rect_stroke(rect, r, Stroke::new(1.0, tokens.border), StrokeKind::Inside),
    ]
}

pub fn draw_power_rail_row(
    ui: &mut egui::Ui,
    label: &str,
    metric: &Metric<f64>,
    scale_max_watts: f64,
    fill: Color32,
) {
    let val = measured_val_f64(metric);
    let frac = (val / scale_max_watts.max(1.0)).clamp(0.0, 1.0) as f32;
    ui.horizontal(|ui| {
        ui.add_sized(
            [125.0, 18.0],
            egui::Label::new(RichText::new(label).strong()),
        );
        draw_hig_progress_bar(ui, 120.0, 8.0, frac, fill);
        ui.label(metric.format_with_unit(2, "W"));
    });
}

fn is_raw_dvfs_channel(name: &str) -> bool {
    let up = name.trim().to_ascii_uppercase();
    up.ends_with("_TRIG") || up.ends_with("_SRAM") || up.contains("DTL") || up.ends_with("CPM")
}

fn draw_bold_power_rail(
    ui: &mut egui::Ui,
    label: &str,
    metric: &Metric<f64>,
    scale_max_watts: f64,
    fill: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) {
    let val = measured_val_f64(metric);
    let frac = (val / scale_max_watts.max(1.0)).clamp(0.0, 1.0) as f32;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(font_semibold(TEXT_BODY))
                .color(tokens.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format_slashed_zero_telemetry(
                    &metric.format_with_unit(1, "W"),
                ))
                .font(FontId::monospace(TEXT_SECTION))
                .strong()
                .color(tokens.text_primary),
            );
        });
    });
    ui.add_space(3.0);
    kit_meter(
        ui,
        ui.available_width().max(60.0),
        12.0,
        frac,
        fill,
        spec,
        tokens,
    );
    ui.add_space(SPACE_SM);
}

fn paint_profile_icon(
    painter: &egui::Painter,
    rect: Rect,
    profile_id: &str,
    name: &str,
    col: Color32,
) {
    let c = rect.center();
    let s = Stroke::new(1.6, col);
    let key = format!("{} {}", profile_id, name).to_ascii_lowercase();
    if key.contains("perf")
        || key.contains("high")
        || key.contains("turbo")
        || key.contains("boost")
    {
        // Rocket
        let tip = Pos2::new(c.x, c.y - 8.0);
        let left = Pos2::new(c.x - 5.0, c.y + 3.0);
        let right = Pos2::new(c.x + 5.0, c.y + 3.0);
        painter.add(egui::Shape::closed_line(vec![tip, right, left], s));
        painter.circle_filled(Pos2::new(c.x, c.y - 1.5), 1.6, col);
        painter.line_segment(
            [
                Pos2::new(c.x - 2.5, c.y + 3.0),
                Pos2::new(c.x - 4.0, c.y + 7.5),
            ],
            s,
        );
        painter.line_segment(
            [
                Pos2::new(c.x + 2.5, c.y + 3.0),
                Pos2::new(c.x + 4.0, c.y + 7.5),
            ],
            s,
        );
    } else if key.contains("low")
        || key.contains("eco")
        || key.contains("quiet")
        || key.contains("save")
    {
        // Leaf
        let pts = vec![
            Pos2::new(c.x - 6.0, c.y + 6.0),
            Pos2::new(c.x - 4.0, c.y - 3.0),
            Pos2::new(c.x + 6.0, c.y - 7.0),
            Pos2::new(c.x + 4.0, c.y + 3.0),
        ];
        painter.add(egui::Shape::closed_line(pts, s));
        painter.line_segment(
            [
                Pos2::new(c.x - 6.0, c.y + 6.0),
                Pos2::new(c.x + 2.0, c.y - 2.0),
            ],
            s,
        );
    } else {
        // Balance scale
        painter.line_segment([Pos2::new(c.x, c.y - 7.0), Pos2::new(c.x, c.y + 7.0)], s);
        painter.line_segment(
            [
                Pos2::new(c.x - 7.0, c.y - 4.0),
                Pos2::new(c.x + 7.0, c.y - 4.0),
            ],
            s,
        );
        painter.line_segment(
            [
                Pos2::new(c.x - 4.0, c.y + 7.0),
                Pos2::new(c.x + 4.0, c.y + 7.0),
            ],
            s,
        );
        painter.circle_stroke(Pos2::new(c.x - 6.0, c.y + 1.0), 2.8, s);
        painter.circle_stroke(Pos2::new(c.x + 6.0, c.y + 1.0), 2.8, s);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_power_and_freq_view(
    ui: &mut egui::Ui,
    snap: &SystemSnapshot,
    sleep_preventing: &mut bool,
    perf_profiles: &mut PerformanceProfileService,
    status_out: &mut String,
    accent: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) {
    let sp = &snap.hardware_telemetry.soc_power;
    let plat = HostPlatform::current();

    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            hig_view_header(
                ui,
                "Power",
                "Live wattage rails, clock frequencies, performance profiles, and sleep prevention.",
                accent,
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            kit_status_pill(
                ui,
                &format_slashed_zero_telemetry(&format!(
                    "{} System In",
                    sp.system_power_in_watts.format_with_unit(1, "W")
                )),
                StatusTone::Neutral,
                spec,
                tokens,
            );
            kit_status_pill(
                ui,
                &format_slashed_zero_telemetry(&format!(
                    "{} Package",
                    sp.package_watts.format_with_unit(1, "W")
                )),
                StatusTone::Accent,
                spec,
                tokens,
            );
        });
    });

    let max_rail_w = measured_val_f64(&sp.package_watts)
        .max(
            measured_val_f64(&sp.cpu_watts)
                + measured_val_f64(&sp.gpu_watts)
                + measured_val_f64(&sp.ane_watts)
                + measured_val_f64(&sp.dram_watts),
        )
        .max(measured_val_f64(&sp.system_power_in_watts))
        .max(20.0);

    let draw_left_rails = |ui: &mut egui::Ui| {
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            hig_card_header(
                ui,
                "Power Rails & Clocks",
                match plat {
                    HostPlatform::MacOs => {
                        "Live IOReport rail wattage scaled against package draw."
                    }
                    HostPlatform::Windows => {
                        "Live power and clock telemetry scaled against board draw."
                    }
                    HostPlatform::Linux => {
                        "Live hwmon and sysfs cpufreq telemetry scaled against system draw."
                    }
                },
                accent,
            );
            ui.add_space(SPACE_XS);
            draw_bold_power_rail(
                ui,
                "CPU Rail",
                &sp.cpu_watts,
                max_rail_w,
                hig_amber(ui),
                spec,
                tokens,
            );
            draw_bold_power_rail(
                ui,
                "GPU Rail",
                &sp.gpu_watts,
                max_rail_w,
                hig_green(ui),
                spec,
                tokens,
            );
            if plat.is_macos() {
                draw_bold_power_rail(
                    ui,
                    "NPU Rail",
                    &sp.ane_watts,
                    max_rail_w,
                    hig_green(ui),
                    spec,
                    tokens,
                );
            }
            draw_bold_power_rail(
                ui,
                "DRAM",
                &sp.dram_watts,
                max_rail_w,
                hig_amber(ui),
                spec,
                tokens,
            );
            if plat.is_macos() {
                draw_bold_power_rail(
                    ui,
                    "Aux / SoC",
                    &sp.pmp_power_watts,
                    max_rail_w,
                    hig_gray(ui),
                    spec,
                    tokens,
                );
            }

            // Framed Package Total strip
            let pkg_slot = ui.painter().add(egui::Shape::Noop);
            let pkg_resp = egui::Frame::new()
                .inner_margin(egui::Margin::same(SPACE_SM as i8 + 2))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Package Total")
                                .font(font_semibold(TEXT_SECTION))
                                .color(tokens.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format_slashed_zero_telemetry(
                                    &sp.package_watts.format_with_unit(1, "W"),
                                ))
                                .font(FontId::monospace(18.0))
                                .strong()
                                .color(tokens.text_primary),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    let pkg_frac = (measured_val_f64(&sp.package_watts) / max_rail_w.max(1.0))
                        .clamp(0.0, 1.0) as f32;
                    kit_meter(
                        ui,
                        ui.available_width().max(60.0),
                        14.0,
                        pkg_frac,
                        hig_blue(ui),
                        spec,
                        tokens,
                    );
                });
            ui.painter().set(
                pkg_slot,
                egui::Shape::Vec(paint_recessed_tile_shapes(
                    pkg_resp.response.rect,
                    spec,
                    tokens,
                    10.0,
                )),
            );

            ui.add_space(SPACE_MD);

            // Three side-by-side clock tiles.
            let tile_data: [(&str, String); 3] = if plat.is_macos() {
                [
                    ("E-Cluster", format_clock_ghz(&sp.e_cluster_mhz)),
                    ("P-Cluster", format_clock_ghz(&sp.p_cluster_mhz)),
                    ("GPU", format_clock_ghz(&sp.gpu_clock_mhz)),
                ]
            } else {
                [
                    ("CPU Clock", format_clock_ghz(&sp.p_cluster_mhz)),
                    ("GPU Clock", format_clock_ghz(&sp.gpu_clock_mhz)),
                    ("Telemetry", plat.power_telemetry_badge().to_string()),
                ]
            };
            let gap = SPACE_SM;
            let row_w = ui.available_width().max(180.0);
            let tile_w = ((row_w - gap * 2.0) / 3.0).max(52.0);
            let (t_rect, _) = ui.allocate_exact_size(Vec2::new(row_w, 64.0), Sense::hover());
            for (idx, (lbl, val)) in tile_data.iter().enumerate() {
                let r = Rect::from_min_size(
                    Pos2::new(t_rect.min.x + idx as f32 * (tile_w + gap), t_rect.min.y),
                    Vec2::new(tile_w, t_rect.height()),
                );
                ui.painter()
                    .extend(paint_recessed_tile_shapes(r, spec, tokens, 8.0));
                ui.painter().text(
                    Pos2::new(r.center().x, r.top() + 20.0),
                    egui::Align2::CENTER_CENTER,
                    *lbl,
                    FontId::proportional(TEXT_CAPTION),
                    tokens.text_secondary,
                );
                ui.painter().text(
                    Pos2::new(r.center().x, r.top() + 44.0),
                    egui::Align2::CENTER_CENTER,
                    format_slashed_zero_telemetry(val),
                    FontId::monospace(TEXT_SECTION),
                    tokens.text_primary,
                );
            }

            if !sp.cluster_clocks.is_empty() {
                let mut seen: Vec<&str> = Vec::new();
                let mut raw = Vec::new();
                for c in &sp.cluster_clocks {
                    let name = c.cluster_name.as_str();
                    if seen.contains(&name) || is_raw_dvfs_channel(name) {
                        raw.push(c);
                    } else {
                        seen.push(name);
                    }
                }
                if !raw.is_empty() {
                    ui.add_space(SPACE_SM);
                    egui::CollapsingHeader::new(
                        RichText::new("Raw DVFS Channels")
                            .font(font_semibold(TEXT_BODY))
                            .color(tokens.text_primary),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        for c in raw {
                            ui.label(
                                RichText::new(format!(
                                    "• {}: {} · {} active",
                                    c.cluster_name,
                                    c.effective_mhz.format_with_unit(0, "MHz"),
                                    c.active_residency_percent.format_with_unit(1, "%"),
                                ))
                                .font(FontId::monospace(TEXT_CAPTION))
                                .color(tokens.text_muted),
                            );
                        }
                    });
                }
            }
        });
    };

    let mut draw_right_stack = |ui: &mut egui::Ui| {
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            hig_card_header(ui, "Performance Profiles", "", accent);
            let mut active_id_to_toggle: Option<(String, String, bool)> = None;
            for idx in 0..perf_profiles.profiles.len() {
                let p_id = perf_profiles.profiles[idx].id.clone();
                let p_name = perf_profiles.profiles[idx].name.clone();
                let p_desc = perf_profiles.profiles[idx].description.clone();
                let is_active = perf_profiles
                    .active_profile_id
                    .as_ref()
                    .is_some_and(|cur| cur.as_str() == p_id.as_str());

                let border_col = if is_active {
                    tokens.accent
                } else {
                    tokens.border
                };
                let resp = egui::Frame::new()
                    .fill(if is_active {
                        Color32::from_rgba_unmultiplied(
                            tokens.accent.r(),
                            tokens.accent.g(),
                            tokens.accent.b(),
                            26,
                        )
                    } else {
                        tokens.elevated_fill
                    })
                    .stroke(Stroke::new(if is_active { 1.5 } else { 1.0 }, border_col))
                    .corner_radius(CornerRadius::same(
                        GeometrySpec::inner_radius(spec.geometry.card_radius, 8.0)
                            .round()
                            .clamp(0.0, 255.0) as u8,
                    ))
                    .inner_margin(egui::Margin::same(SPACE_SM as i8 + 2))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                            paint_profile_icon(
                                ui.painter(),
                                ir,
                                p_id.as_str(),
                                p_name.as_str(),
                                if is_active {
                                    tokens.accent
                                } else {
                                    tokens.text_secondary
                                },
                            );
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(p_name.as_str())
                                        .font(font_semibold(TEXT_BODY))
                                        .color(tokens.text_primary),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(p_desc.as_str())
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(tokens.text_secondary),
                                    )
                                    .wrap(),
                                );
                            });
                            if is_active {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        kit_status_pill(
                                            ui,
                                            "Active",
                                            StatusTone::Healthy,
                                            spec,
                                            tokens,
                                        );
                                    },
                                );
                            }
                        });
                        ui.add_space(SPACE_XS);
                        let btn_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(btn_w, 28.0),
                            egui::Layout::top_down_justified(egui::Align::Center),
                            |ui| {
                                let label = if is_active {
                                    "Deactivate & Restore"
                                } else {
                                    "Activate"
                                };
                                let role = if is_active {
                                    KitButtonKind::Secondary
                                } else {
                                    KitButtonKind::Primary
                                };
                                if kit_button(ui, label, role, btn_w, spec, tokens).clicked() {
                                    active_id_to_toggle =
                                        Some((p_id.to_string(), p_name.to_string(), is_active));
                                }
                            },
                        );
                    });
                let _ = resp;
                ui.add_space(SPACE_SM);
            }
            if let Some((p_id, p_name, was_active)) = active_id_to_toggle {
                if was_active {
                    let res = perf_profiles.deactivate(snap);
                    *status_out = format!(
                        "Deactivated profile '{}': restored {} receipts",
                        p_name,
                        res.len()
                    );
                } else {
                    match perf_profiles.activate(&p_id, snap, 1_700_000_000_000) {
                        Ok(evs) => {
                            *status_out = format!(
                                "Activated profile '{}': {} process overrides queued",
                                p_name,
                                evs.len()
                            );
                        }
                        Err(e) => {
                            *status_out = format!("Profile activation refused: {e}");
                        }
                    }
                }
            }
        });

        ui.add_space(SPACE_SM);

        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            hig_card_header(ui, "Keep Awake", "", accent);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Prevent Idle Sleep")
                        .font(font_semibold(TEXT_BODY))
                        .color(tokens.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    kit_toggle(
                        ui,
                        sleep_preventing,
                        "Prevent Idle Sleep",
                        spec,
                        tokens,
                        reduced_motion,
                    );
                });
            });
            ui.add_space(SPACE_XS);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Status")
                        .font(FontId::proportional(TEXT_BODY))
                        .color(tokens.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if *sleep_preventing {
                        kit_status_pill(ui, "Active", StatusTone::Healthy, spec, tokens);
                    } else {
                        kit_status_pill(ui, "Inactive", StatusTone::Neutral, spec, tokens);
                    }
                });
            });
            ui.add_space(2.0);
            let helper = match plat {
                HostPlatform::MacOs => "Uses caffeinate -di while active.",
                HostPlatform::Windows => "Uses SetThreadExecutionState while active.",
                HostPlatform::Linux => "Inhibits desktop idle sleep while active.",
            };
            ui.label(
                RichText::new(helper)
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(tokens.text_muted),
            );
            let _ = StrokeKind::Inside;
        });
    };

    egui::ScrollArea::vertical()
        .id_salt("power_freq_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let avail_w = ui.available_width().max(260.0);
            if avail_w >= 720.0 {
                let gap = SPACE_MD;
                let left_w = ((avail_w - gap) * 0.60).max(260.0);
                let right_w = (avail_w - gap - left_w).max(200.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        draw_left_rails(ui);
                    });
                    ui.add_space(gap);
                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        draw_right_stack(ui);
                    });
                });
            } else {
                draw_left_rails(ui);
                ui.add_space(SPACE_SM);
                draw_right_stack(ui);
            }
            ui.add_space(SPACE_MD);
        });
}

fn format_clock_ghz(metric: &Metric<f64>) -> String {
    match metric.reading {
        MetricReading::Measured { value, .. } if value.is_finite() && value > 0.0 => {
            if value >= 1000.0 {
                format!("{:.2} GHz", value / 1000.0)
            } else {
                format!("{value:.0} MHz")
            }
        }
        _ => "Unavailable".to_string(),
    }
}

#[cfg(test)]
mod power_wave4_tests {
    use super::*;
    use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
    use nexus_core::DisplayMode;

    #[test]
    fn power_view_renders_60_40_and_stacked_without_panics() {
        let ctx = egui::Context::default();
        let style = UiStyle::NexusModern;
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        let snap = SystemSnapshot::new_empty(1, 1_000_000_000);
        let mut sleep = false;
        let mut profiles = PerformanceProfileService::with_defaults();
        let mut status = String::new();
        for size in [Vec2::new(1280.0, 820.0), Vec2::new(640.0, 720.0)] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| {
                    draw_power_and_freq_view(
                        ui,
                        &snap,
                        &mut sleep,
                        &mut profiles,
                        &mut status,
                        tokens.accent,
                        style.spec(),
                        &tokens,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
    }
}
