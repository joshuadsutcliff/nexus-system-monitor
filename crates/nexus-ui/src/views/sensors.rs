#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::style_painters::format_slashed_zero_telemetry;
use crate::theme::spacing::{
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_TITLE, font_semibold,
};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_columns_2_equal, hig_gray, hig_green,
    hig_red, hig_view_header,
};
use crate::widgets::format::{format_metric_bytes, measured_opt, measured_zero};
use crate::widgets::kit::{StatusTone, kit_meter, kit_status_pill};
use crate::widgets::meters::draw_responsive_bar_row;
use egui::{Color32, FontId, RichText};
use nexus_core::{
    HostPlatform, LogicalProcessorClass, SystemHardwareSummary, SystemSnapshot, format_perf_levels,
};

impl GuiApp {
    pub(crate) fn draw_apple_silicon_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let hw = self.platform_cache.ensure_hardware();
        render_hardware_architecture_view_for_platform(
            ui,
            &self.snapshot,
            Some(hw),
            HostPlatform::current(),
            accent,
        );
    }
}

/// Renders the unified cross-OS 2x2 `Sensors` view:
/// 1. `CPU Clusters` (with per-core badges)
/// 2. `GPU & NPU`
/// 3. `Thermal Sensors` (color-graded)
/// 4. `Fans & Media Engines`
pub fn render_hardware_architecture_view_for_platform(
    ui: &mut egui::Ui,
    snap: &SystemSnapshot,
    hw: Option<&SystemHardwareSummary>,
    platform: HostPlatform,
    accent: Color32,
) {
    let styled = crate::widgets::cards::ui_style_of(ui.ctx());
    let sp = &snap.hardware_telemetry.soc_power;
    let th = &snap.hardware_telemetry.thermals;
    let chip_name = hw
        .map(|h| h.chip_model.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| snap.system.gpu_model.as_str());
    let die_c = measured_opt(&th.max_die_celsius);
    let (temp_badge, temp_col) = match die_c {
        Some(t) if t > 85.0 => ("Hot", hig_red(ui)),
        Some(t) if t >= 65.0 => ("Warm", hig_amber(ui)),
        Some(_) => ("Nominal", hig_green(ui)),
        None => ("Unavailable", hig_gray(ui)),
    };
    let core_total = snap
        .system
        .cores
        .len()
        .max((snap.system.efficiency_core_count + snap.system.performance_core_count) as usize);
    let summary_chip = format_slashed_zero_telemetry(&format!(
        "{core_total}-Core SoC · {} · {}",
        sp.package_watts.format_with_unit(1, "W"),
        th.max_die_celsius.format_with_unit(0, "C")
    ));
    let _ = chip_name;

    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            hig_view_header(
                ui,
                "Sensors",
                match platform {
                    HostPlatform::MacOs => {
                        "Live cluster clocks, GPU/NPU load, die thermals, and media engines."
                    }
                    HostPlatform::Windows => {
                        "Live core clusters, GPU/NPU load, hardware thermals, and media engines."
                    }
                    HostPlatform::Linux => {
                        "Live core clusters, GPU/NPU load, sysfs thermals, and media engines."
                    }
                },
                accent,
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some((spec, tokens)) = styled {
                let tone = match die_c {
                    Some(t) if t > 85.0 => StatusTone::Critical,
                    Some(t) if t >= 65.0 => StatusTone::Warning,
                    Some(_) => StatusTone::Healthy,
                    None => StatusTone::Neutral,
                };
                kit_status_pill(ui, temp_badge, tone, spec, &tokens);
                kit_status_pill(ui, &summary_chip, StatusTone::Neutral, spec, &tokens);
            } else {
                crate::widgets::cards::hig_status_pill(ui, temp_badge, temp_col);
                crate::widgets::cards::hig_status_pill(ui, &summary_chip, accent);
            }
        });
    });

    let perf_levels = if !snap.system.perf_levels.is_empty() {
        snap.system.perf_levels.as_slice()
    } else {
        hw.map_or(&[][..], |h| h.perf_levels.as_slice())
    };

    egui::ScrollArea::vertical()
        .id_salt("sensors_2x2_scroll")
        .max_height((ui.available_height() - 4.0).max(200.0))
        .show(ui, |ui| {
            // Row 1: CPU Clusters | GPU & NPU
            hig_columns_2_equal(
                ui,
                "sensors_row_1",
                |left_ui| {
                    hig_card(left_ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(ui, "CPU Clusters", "", accent);
                        if platform.is_macos() || snap.system.efficiency_core_count > 0 {
                            let e_pct =
                                measured_opt(&sp.e_cluster_active_residency_percent).unwrap_or(0.0);
                            let p_pct =
                                measured_opt(&sp.p_cluster_active_residency_percent).unwrap_or(0.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Efficiency Cluster")
                                        .font(font_semibold(TEXT_BODY)),
                                );
                                if let Some((spec, tokens)) = styled {
                                    kit_status_pill(
                                        ui,
                                        &format!("{} cores", snap.system.efficiency_core_count),
                                        StatusTone::Healthy,
                                        spec,
                                        &tokens,
                                    );
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format_clock_short(&sp.e_cluster_mhz))
                                        .font(font_semibold(TEXT_TITLE)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{e_pct:.0}% active"))
                                                .font(FontId::monospace(TEXT_BODY)),
                                        );
                                    },
                                );
                            });
                            draw_sensor_bar(ui, (e_pct / 100.0) as f32, hig_green(ui), styled);
                            ui.add_space(SPACE_SM);

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Performance Cluster")
                                        .font(font_semibold(TEXT_BODY)),
                                );
                                if let Some((spec, tokens)) = styled {
                                    kit_status_pill(
                                        ui,
                                        &format!("{} cores", snap.system.performance_core_count),
                                        StatusTone::Info,
                                        spec,
                                        &tokens,
                                    );
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format_clock_short(&sp.p_cluster_mhz))
                                        .font(font_semibold(TEXT_TITLE)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{p_pct:.0}% active"))
                                                .font(FontId::monospace(TEXT_BODY)),
                                        );
                                    },
                                );
                            });
                            draw_sensor_bar(ui, (p_pct / 100.0) as f32, hig_blue(ui), styled);
                        } else {
                            let cpu_pct = measured_opt(&snap.system.cpu_percent).unwrap_or(0.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format_clock_short(&sp.p_cluster_mhz))
                                        .font(font_semibold(TEXT_TITLE)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!("{cpu_pct:.0}% active"))
                                                .font(FontId::monospace(TEXT_BODY)),
                                        );
                                    },
                                );
                            });
                            draw_sensor_bar(ui, (cpu_pct / 100.0) as f32, hig_blue(ui), styled);
                        }
                        if !snap.system.cores.is_empty() {
                            ui.add_space(SPACE_SM);
                            ui.horizontal_wrapped(|ui| {
                                for c in snap.system.cores.iter().take(16) {
                                    let tag = match c.class {
                                        LogicalProcessorClass::Efficiency => {
                                            format!("E{}", c.core_index)
                                        }
                                        LogicalProcessorClass::Performance => {
                                            format!("P{}", c.core_index)
                                        }
                                        LogicalProcessorClass::Unknown => {
                                            format!("C{}", c.core_index)
                                        }
                                    };
                                    let pct = measured_opt(&c.total_percent).unwrap_or(0.0);
                                    let lbl = format!("{tag} {pct:.0}%");
                                    if let Some((spec, tokens)) = styled {
                                        let tone = match c.class {
                                            LogicalProcessorClass::Efficiency => {
                                                StatusTone::Healthy
                                            }
                                            LogicalProcessorClass::Performance => StatusTone::Info,
                                            LogicalProcessorClass::Unknown => StatusTone::Neutral,
                                        };
                                        kit_status_pill(ui, &lbl, tone, spec, &tokens);
                                    } else {
                                        crate::widgets::cards::hig_status_pill(ui, &lbl, accent);
                                    }
                                }
                            });
                        } else if !perf_levels.is_empty() {
                            ui.add_space(SPACE_XS);
                            ui.label(
                                RichText::new(format!(
                                    "Topology: {}",
                                    format_perf_levels(perf_levels)
                                ))
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                            );
                        }
                    });
                },
                |right_ui| {
                    hig_card(right_ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let gpu_sub = if snap.system.gpu_model.is_empty() {
                            ""
                        } else {
                            snap.system.gpu_model.as_str()
                        };
                        hig_card_header(ui, "GPU & NPU", gpu_sub, accent);
                        let gpu_pct =
                            measured_opt(&snap.system.gpu_utilization_percent).unwrap_or(0.0);
                        ui.label(RichText::new("GPU Load").font(font_semibold(TEXT_BODY)));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(
                                    snap.system.gpu_utilization_percent.format_with_unit(0, "%"),
                                )
                                .font(font_semibold(TEXT_TITLE)),
                            );
                            ui.label(
                                RichText::new(format_clock_short(&sp.gpu_clock_mhz))
                                    .font(FontId::monospace(TEXT_BODY)),
                            );
                            ui.label(
                                RichText::new(sp.gpu_watts.format_with_unit(1, "W"))
                                    .font(FontId::monospace(TEXT_BODY)),
                            );
                        });
                        draw_sensor_bar(ui, (gpu_pct / 100.0) as f32, hig_blue(ui), styled);
                        ui.add_space(SPACE_XS);
                        let vram_used = measured_zero(&snap.system.gpu_in_use_memory_bytes);
                        let vram_tot = measured_zero(&snap.system.gpu_alloc_memory_bytes);
                        let vram_frac = if vram_tot > 0.0 {
                            (vram_used / vram_tot).clamp(0.0, 1.0) as f32
                        } else {
                            0.0
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("VRAM").font(FontId::proportional(TEXT_CAPTION)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} / {}",
                                            format_metric_bytes(
                                                &snap.system.gpu_in_use_memory_bytes
                                            ),
                                            format_metric_bytes(
                                                &snap.system.gpu_alloc_memory_bytes
                                            ),
                                        ))
                                        .font(FontId::monospace(TEXT_CAPTION)),
                                    );
                                },
                            );
                        });
                        draw_sensor_bar(ui, vram_frac, accent, styled);
                        ui.add_space(SPACE_SM);
                        ui.label(RichText::new("NPU Residency").font(font_semibold(TEXT_BODY)));
                        let ane_pct = measured_opt(&sp.ane_active_residency_percent);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    sp.ane_active_residency_percent.format_with_unit(0, "%"),
                                )
                                .font(font_semibold(TEXT_TITLE)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(sp.ane_watts.format_with_unit(1, "W"))
                                            .font(FontId::monospace(TEXT_BODY)),
                                    );
                                },
                            );
                        });
                        draw_sensor_bar(
                            ui,
                            (ane_pct.unwrap_or(0.0) / 100.0) as f32,
                            hig_blue(ui),
                            styled,
                        );
                    });
                },
            );

            ui.add_space(SPACE_MD);

            // Row 2: Thermal Sensors | Fans & Media Engines
            hig_columns_2_equal(
                ui,
                "sensors_row_2",
                |left_ui| {
                    hig_card(left_ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(ui, "Thermal Sensors", "", accent);
                        if th.sensors.is_empty() {
                            ui.label(
                                RichText::new(
                                    "No individual thermal sensors reported on this host.",
                                )
                                .color(ui.visuals().weak_text_color()),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("sensors_thermals_scroll")
                                .max_height(220.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for s in &th.sensors {
                                        let tc = measured_opt(&s.celsius);
                                        let col = match tc {
                                            Some(t) if t > 85.0 => hig_red(ui),
                                            Some(t) if t >= 65.0 => hig_amber(ui),
                                            Some(_) => hig_green(ui),
                                            None => hig_gray(ui),
                                        };
                                        draw_responsive_bar_row(
                                            ui,
                                            s.name.as_str(),
                                            false,
                                            false,
                                            (tc.unwrap_or(0.0) / 110.0) as f32,
                                            8.0,
                                            col,
                                            &s.celsius.format_with_unit(0, "C"),
                                            Some(col),
                                        );
                                    }
                                });
                        }
                    });
                },
                |right_ui| {
                    hig_card(right_ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(ui, "Fans & Media Engines", "", accent);
                        let fans: Vec<_> = sp
                            .media_blocks
                            .iter()
                            .filter(|b| b.id.to_ascii_lowercase().contains("fan"))
                            .collect();
                        let media: Vec<_> = sp
                            .media_blocks
                            .iter()
                            .filter(|b| !b.id.to_ascii_lowercase().contains("fan"))
                            .collect();
                        if fans.is_empty() {
                            ui.label(
                                RichText::new("Fan RPM telemetry: Unavailable / passive cooling.")
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(ui.visuals().weak_text_color()),
                            );
                        } else {
                            for f in fans {
                                let v = measured_opt(&f.active_residency_percent).unwrap_or(0.0);
                                draw_responsive_bar_row(
                                    ui,
                                    f.label.as_str(),
                                    true,
                                    false,
                                    (v / 100.0) as f32,
                                    8.0,
                                    hig_blue(ui),
                                    &f.active_residency_percent.format_with_unit(0, "%"),
                                    None,
                                );
                            }
                        }
                        ui.add_space(SPACE_SM);
                        if media.is_empty() {
                            ui.label(
                                RichText::new("No media engine counters reported.")
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(ui.visuals().weak_text_color()),
                            );
                        } else {
                            egui::Grid::new("media_engine_tiles")
                                .num_columns(2)
                                .spacing([SPACE_SM, SPACE_SM])
                                .show(ui, |ui| {
                                    for (i, b) in media.iter().enumerate() {
                                        crate::widgets::cards::hig_inner_tile(ui, SPACE_SM, |ui| {
                                            ui.set_min_width(110.0);
                                            ui.label(
                                                RichText::new(b.label.as_str())
                                                    .font(font_semibold(TEXT_CAPTION)),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    b.active_residency_percent
                                                        .format_with_unit(1, "%"),
                                                )
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        });
                                        if (i + 1).is_multiple_of(2) {
                                            ui.end_row();
                                        }
                                    }
                                });
                        }
                    });
                },
            );
        });
}

fn draw_sensor_bar(
    ui: &mut egui::Ui,
    frac: f32,
    col: Color32,
    styled: Option<(
        &'static crate::style::StyleSpec,
        crate::style::ResolvedStyleTokens,
    )>,
) {
    let w = ui.available_width().max(60.0);
    if let Some((spec, tokens)) = styled {
        kit_meter(ui, w, 9.0, frac, col, spec, &tokens);
    } else {
        crate::widgets::meters::draw_hig_progress_bar(ui, w, 9.0, frac, col);
    }
}

fn format_clock_short(metric: &nexus_core::Metric<f64>) -> String {
    match metric.reading {
        nexus_core::MetricReading::Measured { value, .. } if value.is_finite() && value > 0.0 => {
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
mod sensors_wave4_tests {
    use super::*;
    use egui::{Pos2, Rect, Vec2};

    #[test]
    fn sensors_2x2_renders_all_three_platforms_cleanly() {
        let ctx = egui::Context::default();
        let snap = SystemSnapshot::new_empty(1, 1_000_000_000);
        for platform in [
            HostPlatform::MacOs,
            HostPlatform::Windows,
            HostPlatform::Linux,
        ] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 760.0))),
                    ..Default::default()
                },
                |ui| {
                    render_hardware_architecture_view_for_platform(
                        ui,
                        &snap,
                        None,
                        platform,
                        Color32::from_rgb(59, 130, 246),
                    );
                },
            );
            out.textures_delta.clear();
            assert!(
                !out.shapes.is_empty(),
                "{platform:?} sensors rendered empty"
            );
        }
    }
}
