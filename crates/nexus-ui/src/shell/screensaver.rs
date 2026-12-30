#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::ipc::SCREENSAVER_STALENESS_LIMIT;
use crate::shell::gpu_passes::{ShaderPassKind, embed_wgsl_pass};
use egui::{Color32, FontFamily, FontId, RichText, Vec2};
use nexus_core::{Metric, MetricReading};
use std::time::Instant;

impl GuiApp {
    pub(crate) fn draw_screensaver_overlay(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let pointer_moved = ui
            .ctx()
            .input(|inp| inp.pointer.delta().length_sq() > 0.0 || inp.pointer.any_pressed());
        if pointer_moved {
            self.screensaver_last_pointer_activity = Instant::now();
        }

        let is_stale = self.last_snapshot_received_at.elapsed() > SCREENSAVER_STALENESS_LIMIT;
        let metric_load = |m: &Metric<f64>| -> f64 {
            if is_stale {
                return -1.0;
            }
            match m.reading {
                MetricReading::Measured { value, .. } if value.is_finite() => value,
                _ => -1.0,
            }
        };
        let cpu_load = metric_load(&self.snapshot.system.cpu_percent);
        let mem_load = metric_load(&self.snapshot.system.mem_used_percent);
        let gpu_load = metric_load(&self.snapshot.system.gpu_utilization_percent);
        let disk_load = self
            .snapshot
            .disks
            .first()
            .map(|d| metric_load(&d.root_used_percent))
            .unwrap_or(-1.0);

        let speed_boost = if cpu_load >= 0.0 {
            1.0 + (cpu_load as f32 / 100.0) * 0.6
        } else {
            1.0
        };

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("NEXUS VECTOR TUNNEL SCREENSAVER (F12 / ESC to exit)")
                        .font(FontId::new(13.0, FontFamily::Name("michroma".into())))
                        .color(accent),
                );
                if ui.button("Exit Screensaver").clicked() {
                    self.screensaver_active = false;
                }
            });

            let hud_h = 34.0;
            let avail = ui.available_size();
            let shader_size = Vec2::new(avail.x.max(1.0), (avail.y - hud_h).max(120.0));
            embed_wgsl_pass(
                ui,
                self.target_format,
                shader_size,
                ShaderPassKind::VectorTunnel {
                    time_sec: self.start_instant.elapsed().as_secs_f32() * speed_boost,
                    viewport: [shader_size.x, shader_size.y],
                    edr_headroom: self.edr_headroom,
                },
            );

            // Auto-fade bottom HUD legend after 8.0 seconds of pointer inactivity
            let inactive_s = self.screensaver_last_pointer_activity.elapsed().as_secs_f32();
            let alpha = if inactive_s <= 8.0 {
                1.0
            } else {
                (1.0 - (inactive_s - 8.0)).clamp(0.0, 1.0)
            };
            if alpha > 0.01 {
                let fmt_hud = |v: f64| -> String {
                    if v < 0.0 {
                        "n/a".to_string()
                    } else {
                        format!("{v:.1}%")
                    }
                };
                let hud_color = Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    (alpha * 255.0) as u8,
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "CPU: {}  |  Memory: {}  |  GPU: {}  |  Disk: {}  |  Press Esc to return to Nexus{}",
                            fmt_hud(cpu_load),
                            fmt_hud(mem_load),
                            fmt_hud(gpu_load),
                            fmt_hud(disk_load),
                            if is_stale { " [STALE >5s]" } else { "" }
                        ))
                        .monospace()
                        .color(hud_color),
                    );
                });
            }
        });
    }
}
