#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::style_painters::format_slashed_zero_telemetry;
use crate::theme::spacing::{
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, font_semibold,
};
use crate::widgets::banners::draw_hig_command_box;
use crate::widgets::cards::{hig_card, hig_card_header, hig_view_header};
use crate::widgets::kit::{KitButtonKind, StatusTone, kit_button, kit_status_pill};
use egui::{Color32, CornerRadius, FontId, RichText, Stroke, Vec2};
use nexus_core::{HostPlatform, Metric, MetricQuality, ValueState};

impl GuiApp {
    pub(crate) fn draw_honesty_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let plat = HostPlatform::current();
        let spec = self.style_spec;
        let tokens = self.style_tokens;
        let coherence_fault = self.snapshot.first_coherence_fault();

        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                hig_view_header(
                    ui,
                    "Data Accuracy",
                    "Check which readings come straight from your hardware, which are estimated, and which need approval.",
                    accent,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match coherence_fault {
                    None => kit_status_pill(ui, "Verified", StatusTone::Healthy, spec, &tokens),
                    Some(_) => {
                        kit_status_pill(ui, "Check Needed", StatusTone::Critical, spec, &tokens)
                    }
                }
            });
        });

        let sp = &self.snapshot.hardware_telemetry.soc_power;
        let th = &self.snapshot.hardware_telemetry.thermals;
        let items: [(&str, &Metric<f64>, &str); 10] = [
            ("CPU Load", &self.snapshot.system.cpu_percent, "%"),
            ("Memory Used", &self.snapshot.system.mem_used_percent, "%"),
            (
                "GPU Activity",
                &self.snapshot.system.gpu_utilization_percent,
                "%",
            ),
            ("Package Power", &sp.package_watts, "W"),
            ("System Input Power", &sp.system_power_in_watts, "W"),
            (
                "Performance Cores",
                &sp.p_cluster_active_residency_percent,
                "%",
            ),
            (
                "Efficiency Cores",
                &sp.e_cluster_active_residency_percent,
                "%",
            ),
            ("Die Thermals", &th.max_die_celsius, "°C"),
            ("Thermal Pressure", &th.warning_level, ""),
            ("Load Average (1m)", &self.snapshot.system.load_avg_1m, ""),
        ];

        let mut live_cnt = 0usize;
        let mut estimated_cnt = 0usize;
        let mut perm_cnt = 0usize;
        for (_, m, _) in items {
            match m.state() {
                ValueState::Valid | ValueState::Zero => {
                    if m.provenance.quality == MetricQuality::Authoritative {
                        live_cnt += 1;
                    } else {
                        estimated_cnt += 1;
                    }
                }
                _ => perm_cnt += 1,
            }
        }

        egui::ScrollArea::vertical()
            .id_salt("honesty_view_scroll")
            .max_height((ui.available_height() - 4.0).max(200.0))
            .show(ui, |ui| {
                // Plain-English top 3 summary cards.
                let cards: [(StatusTone, String, &str); 3] = [
                    (
                        StatusTone::Healthy,
                        format!("{live_cnt} Live Hardware"),
                        "Read directly from your system.",
                    ),
                    (
                        StatusTone::Warning,
                        format!("{estimated_cnt} Estimated"),
                        "Calculated from other readings.",
                    ),
                    (
                        if perm_cnt > 0 {
                            StatusTone::Critical
                        } else {
                            StatusTone::Healthy
                        },
                        format!("{perm_cnt} Permission Needed"),
                        "Needs approval or sensor not exposed.",
                    ),
                ];
                let gap = SPACE_SM;
                let avail_w = ui.available_width().max(260.0);
                if avail_w >= 660.0 {
                    let cw = ((avail_w - gap * 2.0) / 3.0).max(160.0);
                    ui.horizontal(|ui| {
                        for (i, (tone, title, sub)) in cards.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.set_width(cw);
                                hig_card(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    kit_status_pill(ui, title, *tone, spec, &tokens);
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(*sub)
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(tokens.text_secondary),
                                    );
                                });
                            });
                            if i < 2 {
                                ui.add_space(gap);
                            }
                        }
                    });
                } else {
                    for (tone, title, sub) in &cards {
                        hig_card(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            kit_status_pill(ui, title, *tone, spec, &tokens);
                            ui.label(
                                RichText::new(*sub)
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(tokens.text_secondary),
                            );
                        });
                        ui.add_space(SPACE_XS);
                    }
                }

                ui.add_space(SPACE_SM);

                let draw_audit_card = |ui: &mut egui::Ui| {
                    hig_card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                hig_card_header(
                                    ui,
                                    "Sensor Source Audit",
                                    "Current value, plain-English accuracy status, and hardware source.",
                                    accent,
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{} sensors", items.len()))
                                        .font(FontId::monospace(TEXT_CAPTION))
                                        .color(tokens.text_muted),
                                );
                            });
                        });
                        egui::ScrollArea::horizontal()
                            .id_salt("honesty_matrix_scroll")
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                egui::Grid::new("honesty_provenance_grid")
                                    .num_columns(4)
                                    .striped(true)
                                    .spacing([16.0, 7.0])
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("Sensor")
                                                .font(font_semibold(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        );
                                        ui.label(
                                            RichText::new("Current Reading")
                                                .font(font_semibold(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        );
                                        ui.label(
                                            RichText::new("Accuracy Status")
                                                .font(font_semibold(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        );
                                        ui.label(
                                            RichText::new("Source")
                                                .font(font_semibold(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        );
                                        ui.end_row();

                                        for (label, m, unit) in items {
                                            ui.label(
                                                RichText::new(label)
                                                    .font(font_semibold(TEXT_BODY))
                                                    .color(tokens.text_primary),
                                            );
                                            ui.label(
                                                RichText::new(format_slashed_zero_telemetry(
                                                    &m.format_with_unit(1, unit),
                                                ))
                                                .font(FontId::monospace(TEXT_BODY))
                                                .color(tokens.text_primary),
                                            );
                                            let (status_lbl, status_tone) = match m.state() {
                                                ValueState::Valid | ValueState::Zero => {
                                                    match m.provenance.quality {
                                                        MetricQuality::Authoritative => {
                                                            ("Live Hardware", StatusTone::Healthy)
                                                        }
                                                        MetricQuality::Estimated
                                                        | MetricQuality::Fallback => {
                                                            ("Estimated", StatusTone::Warning)
                                                        }
                                                        MetricQuality::Unknown => {
                                                            ("Live Hardware", StatusTone::Info)
                                                        }
                                                    }
                                                }
                                                ValueState::AccessDenied => {
                                                    ("Needs Permission", StatusTone::Critical)
                                                }
                                                _ => ("Unavailable", StatusTone::Neutral),
                                            };
                                            kit_status_pill(
                                                ui,
                                                status_lbl,
                                                status_tone,
                                                spec,
                                                &tokens,
                                            );
                                            ui.label(
                                                RichText::new(
                                                    self.snapshot.source_name(m.provenance.source),
                                                )
                                                .font(FontId::proportional(TEXT_BODY))
                                                .color(tokens.text_secondary),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                    });
                };

                let draw_unlock_card = |ui: &mut egui::Ui| {
                    hig_card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(
                            ui,
                            "Unlock Missing Data",
                            "Grant OS approvals for sensors blocked by privacy controls.",
                            accent,
                        );
                        let unlock_box = |ui: &mut egui::Ui,
                                          title: &str,
                                          desc: &str,
                                          cmd: Option<(&str, &str)>,
                                          btn: Option<&str>|
                         -> bool {
                            let mut clicked = false;
                            egui::Frame::new()
                                .fill(tokens.elevated_fill)
                                .stroke(Stroke::new(1.0, tokens.border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(SPACE_SM as i8 + 2))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new(title)
                                            .font(font_semibold(TEXT_SECTION))
                                            .color(tokens.text_primary),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(desc)
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                    if let Some((c, salt)) = cmd {
                                        ui.add_space(SPACE_XS);
                                        draw_hig_command_box(ui, c, salt);
                                    }
                                    if let Some(btn_lbl) = btn {
                                        ui.add_space(SPACE_SM);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(ui.available_width(), 28.0),
                                            egui::Layout::top_down_justified(egui::Align::Center),
                                            |ui| {
                                                if kit_button(
                                                    ui,
                                                    btn_lbl,
                                                    KitButtonKind::Secondary,
                                                    0.0,
                                                    spec,
                                                    &tokens,
                                                )
                                                .clicked()
                                                {
                                                    clicked = true;
                                                }
                                            },
                                        );
                                    }
                                });
                            ui.add_space(SPACE_SM);
                            clicked
                        };

                        match plat {
                            HostPlatform::MacOs => {
                                if unlock_box(
                                    ui,
                                    "Full Disk Access",
                                    "Allow Nexus to scan all folders for storage usage.",
                                    None,
                                    Some("Open System Settings"),
                                ) {
                                    crate::desktop_views::open_macos_privacy_pane(
                                        "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                                    );
                                }
                                if unlock_box(
                                    ui,
                                    "Location Access",
                                    "Allow Nexus to display nearby Wi-Fi network names.",
                                    None,
                                    Some("Open System Settings"),
                                ) {
                                    crate::desktop_views::open_macos_privacy_pane(
                                        "x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices",
                                    );
                                }
                            }
                            HostPlatform::Linux => {
                                if unlock_box(
                                    ui,
                                    "Elevated Sensor Access",
                                    "Run with elevated rights to inspect root-owned sockets and /proc details.",
                                    Some(("sudo nexus-monitor", "honesty_sudo_linux")),
                                    Some("Reveal Binary"),
                                ) {
                                    crate::desktop_views::reveal_app_in_finder();
                                }
                            }
                            HostPlatform::Windows => {
                                if unlock_box(
                                    ui,
                                    "Administrator Mode",
                                    "Run Nexus as Administrator to inspect protected SYSTEM handles.",
                                    None,
                                    Some("Reveal Executable"),
                                ) {
                                    crate::desktop_views::reveal_app_in_finder();
                                }
                            }
                        }
                    });
                };

                if avail_w >= 820.0 {
                    let left_w = ((avail_w - SPACE_MD) * 0.65).max(320.0);
                    let right_w = (avail_w - SPACE_MD - left_w).max(220.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            draw_audit_card(ui);
                        });
                        ui.add_space(SPACE_MD);
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            draw_unlock_card(ui);
                        });
                    });
                } else {
                    draw_audit_card(ui);
                    ui.add_space(SPACE_SM);
                    draw_unlock_card(ui);
                }
            });
    }
}
