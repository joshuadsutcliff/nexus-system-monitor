#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::style::{GeometrySpec, ResolvedStyleTokens, StyleSpec};
use crate::style_painters::format_slashed_zero_telemetry;
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, font_semibold};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_green, hig_purple, hig_red, hig_view_header,
};
use crate::widgets::format::{format_bytes, mean_opt, measured_opt};
use crate::widgets::kit::{KitButtonKind, StatusTone, kit_button, kit_status_pill};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind,
    Vec2,
};
use nexus_disk::{MAX_TRACE_BYTES, NexusTracePlayer, SnapshotDiffer, default_traces_dir};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct TrackSeries<'a> {
    label: &'a str,
    unit: &'a str,
    color: Color32,
    max_val: f64,
    values: Vec<Option<f64>>,
}

/// Renders vertically stacked timeline tracks (`CPU`, `GPU`, `Power`, `Temp`) aligned under
/// one shared vertical playback scrubber line with live right-edge tabular values.
/// Returns `Some(new_frac)` in `0.0..=1.0` when the user clicks or drags across the tracks.
fn draw_stacked_tracks(
    ui: &mut egui::Ui,
    tracks: &[TrackSeries<'_>],
    scrub_frac: f32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
) -> Option<f32> {
    let total_w = ui.available_width().max(240.0);
    let label_w = 64.0;
    let readout_w = 78.0;
    let track_h = 46.0;
    let gap = 6.0;
    let total_h = (track_h * tracks.len() as f32) + gap * (tracks.len().saturating_sub(1) as f32);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click_and_drag());
    let plot_left = rect.left() + label_w;
    let plot_right = (rect.right() - readout_w).max(plot_left + 16.0);
    let plot_w = (plot_right - plot_left).max(16.0);
    let clamped_frac = if scrub_frac.is_finite() {
        scrub_frac.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let scrubber_x = plot_left + plot_w * clamped_frac;
    let r = CornerRadius::same(
        GeometrySpec::inner_radius(spec.geometry.card_radius, 8.0)
            .round()
            .clamp(0.0, 12.0) as u8,
    );
    let painter = ui.painter_at(rect);

    for (idx, tr) in tracks.iter().enumerate() {
        let top = rect.top() + idx as f32 * (track_h + gap);
        let row_rect =
            Rect::from_min_size(Pos2::new(rect.left(), top), Vec2::new(total_w, track_h));
        let plot_rect = Rect::from_min_max(
            Pos2::new(plot_left, top + 4.0),
            Pos2::new(plot_right, top + track_h - 4.0),
        );
        painter.rect_filled(
            row_rect,
            r,
            Color32::from_rgba_unmultiplied(
                tokens.elevated_fill.r(),
                tokens.elevated_fill.g(),
                tokens.elevated_fill.b(),
                180,
            ),
        );
        painter.rect_stroke(
            row_rect,
            r,
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(
                    tokens.border.r(),
                    tokens.border.g(),
                    tokens.border.b(),
                    80,
                ),
            ),
            StrokeKind::Inside,
        );
        painter.hline(
            plot_rect.x_range(),
            plot_rect.center().y,
            Stroke::new(
                0.6,
                Color32::from_rgba_unmultiplied(
                    tokens.border.r(),
                    tokens.border.g(),
                    tokens.border.b(),
                    55,
                ),
            ),
        );
        painter.text(
            Pos2::new(row_rect.left() + 10.0, row_rect.center().y),
            Align2::LEFT_CENTER,
            tr.label,
            font_semibold(TEXT_CAPTION),
            tr.color,
        );

        let max_v = tr
            .values
            .iter()
            .filter_map(|&v| v)
            .fold(tr.max_val, f64::max)
            .max(1.0);
        let n = tr.values.len();
        if n >= 2 {
            let mut pts = Vec::with_capacity(n);
            for (i, vopt) in tr.values.iter().enumerate() {
                if let Some(v) = vopt.filter(|x| x.is_finite()) {
                    let fx = i as f32 / (n - 1) as f32;
                    let fy = (v / max_v).clamp(0.0, 1.0) as f32;
                    pts.push(Pos2::new(
                        plot_rect.left() + fx * plot_rect.width(),
                        plot_rect.bottom() - fy * plot_rect.height(),
                    ));
                }
            }
            if pts.len() >= 2 {
                let fill =
                    Color32::from_rgba_unmultiplied(tr.color.r(), tr.color.g(), tr.color.b(), 40);
                for w in pts.windows(2) {
                    painter.add(Shape::convex_polygon(
                        vec![
                            w[0],
                            w[1],
                            Pos2::new(w[1].x, plot_rect.bottom()),
                            Pos2::new(w[0].x, plot_rect.bottom()),
                        ],
                        fill,
                        Stroke::NONE,
                    ));
                }
                painter.add(Shape::line(pts, Stroke::new(1.8, tr.color)));
            }
        }

        // Sample value at scrubber position for right-edge live readout.
        let sample_idx = if n == 0 {
            0
        } else {
            ((clamped_frac * (n - 1) as f32).round() as usize).min(n - 1)
        };
        let cur_val = tr.values.get(sample_idx).copied().flatten();
        let val_text = cur_val
            .filter(|v| v.is_finite())
            .map(|v| format_slashed_zero_telemetry(&format!("{v:.1} {}", tr.unit)))
            .unwrap_or_else(|| "—".to_string());
        painter.text(
            Pos2::new(row_rect.right() - 10.0, row_rect.center().y),
            Align2::RIGHT_CENTER,
            val_text,
            FontId::monospace(TEXT_CAPTION),
            tokens.text_primary,
        );
    }

    // One shared vertical playback scrubber line across all 4 tracks.
    painter.vline(
        scrubber_x,
        rect.top()..=rect.bottom(),
        Stroke::new(2.0, tokens.text_primary),
    );
    painter.circle_filled(Pos2::new(scrubber_x, rect.top() + 3.0), 4.0, tokens.accent);
    painter.circle_filled(
        Pos2::new(scrubber_x, rect.bottom() - 3.0),
        4.0,
        tokens.accent,
    );

    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        return Some(((pos.x - plot_left) / plot_w).clamp(0.0, 1.0));
    }
    None
}

impl GuiApp {
    pub(crate) fn draw_flight_recorder_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let spec = self.style_spec;
        let tokens = self.style_tokens;
        let live_buf_label = format!("Live Buffer: {} frames", self.flight_recorder.len());

        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                hig_view_header(
                    ui,
                    "Activity Recorder",
                    "Record, scrub across aligned telemetry tracks, and diff process snapshots.",
                    accent,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                kit_status_pill(ui, &live_buf_label, StatusTone::Neutral, spec, &tokens);
            });
        });

        egui::ScrollArea::vertical()
            .id_salt("flight_recorder_scroll")
            .max_height((ui.available_height() - 4.0).max(200.0))
            .show(ui, |ui| {
                // Top capture controls card.
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        if !self.trace_recorder.is_recording() {
                            if kit_button(
                                ui,
                                "Start Recording",
                                KitButtonKind::Primary,
                                0.0,
                                spec,
                                &tokens,
                            )
                            .clicked()
                            {
                                let summary =
                                    nexus_collectors_macos::system_ops::collect_system_hardware();
                                let is_apple_silicon = summary.architecture.contains("arm64")
                                    || self.snapshot.system.gpu_model.contains("Apple");
                                if let Err(err) = self.trace_recorder.start(
                                    &self.snapshot,
                                    summary.chip_model.as_str(),
                                    format!("{} {}", summary.os_name, summary.os_version),
                                    is_apple_silicon,
                                ) {
                                    self.trace_recorder.last_status = err.to_string();
                                }
                            }
                        } else {
                            if kit_button(
                                ui,
                                "Stop & Save",
                                KitButtonKind::Primary,
                                0.0,
                                spec,
                                &tokens,
                            )
                            .clicked()
                            {
                                match self.trace_recorder.stop_and_save(&default_traces_dir()) {
                                    Ok(Some(path)) => {
                                        self.trace_path_input = path.display().to_string();
                                        self.trace_saved_files =
                                            list_trace_files(&default_traces_dir());
                                    }
                                    Ok(None) => {}
                                    Err(err) => {
                                        self.trace_recorder.last_status = err.to_string();
                                    }
                                }
                            }
                            if kit_button(ui, "Discard", KitButtonKind::Secondary, 0.0, spec, &tokens)
                                .clicked()
                            {
                                self.trace_recorder.discard();
                            }
                            kit_status_pill(ui, "Recording Live", StatusTone::Critical, spec, &tokens);
                        }
                        if kit_button(
                            ui,
                            "Capture & Diff Now",
                            KitButtonKind::Secondary,
                            0.0,
                            spec,
                            &tokens,
                        )
                        .clicked()
                        {
                            if let Some(base) = &self.baseline_snapshot {
                                let diff = SnapshotDiffer::diff(base, &self.snapshot);
                                self.last_diff_summary = format!(
                                    "Diff Gen #{} to #{}: dCPU={:+.1}%, Spawned={}, Terminated={}, Modified={}",
                                    diff.baseline_generation,
                                    diff.target_generation,
                                    diff.cpu_percent_delta.unwrap_or(0.0),
                                    diff.spawned_processes.len(),
                                    diff.terminated_processes.len(),
                                    diff.modified_processes.len()
                                );
                                self.last_snapshot_diff = Some(diff);
                            }
                            let _ = self
                                .snapshot_db
                                .save_snapshot("User Capture", &self.snapshot);
                            self.baseline_snapshot = Some(Arc::clone(&self.snapshot));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let used_mib =
                                (self.trace_recorder.encoded_bytes() as f64) / (1024.0 * 1024.0);
                            let max_mib = (MAX_TRACE_BYTES as f64) / (1024.0 * 1024.0);
                            ui.label(
                                RichText::new(format_slashed_zero_telemetry(&format!(
                                    "{} Samples · {:.2} / {:.0} MiB",
                                    self.trace_recorder.sample_count(),
                                    used_mib,
                                    max_mib
                                )))
                                .font(FontId::monospace(TEXT_CAPTION))
                                .color(tokens.text_secondary),
                            );
                        });
                    });
                    if !self.trace_recorder.last_status.is_empty() {
                        ui.add_space(SPACE_XS);
                        ui.label(
                            RichText::new(&self.trace_recorder.last_status)
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(tokens.text_muted),
                        );
                    }
                    ui.add_space(SPACE_XS);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Saved sessions:")
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(tokens.text_secondary),
                        );
                        let path_w = (ui.available_width() - 320.0).clamp(160.0, 300.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.trace_path_input)
                                .hint_text("Load .nexustrace path...")
                                .desired_width(path_w),
                        );
                        if kit_button(ui, "Load", KitButtonKind::Secondary, 0.0, spec, &tokens).clicked()
                            && !self.trace_path_input.trim().is_empty()
                        {
                            let path = PathBuf::from(self.trace_path_input.trim());
                            match NexusTracePlayer::load(&path) {
                                Ok(player) => self.trace_player = Some(player),
                                Err(err) => {
                                    self.trace_recorder.last_status = format!("Load failed: {err}");
                                }
                            }
                        }
                        if kit_button(ui, "Refresh", KitButtonKind::Secondary, 0.0, spec, &tokens).clicked() {
                            self.trace_saved_files = if self.platform_cache.screenshot_redact {
                                Vec::new()
                            } else {
                                list_trace_files(&default_traces_dir())
                            };
                        }
                        for path in self.trace_saved_files.clone().into_iter().take(4) {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("trace.nexustrace");
                            if ui.small_button(name).clicked() {
                                self.trace_path_input = path.display().to_string();
                                match NexusTracePlayer::load(&path) {
                                    Ok(player) => self.trace_player = Some(player),
                                    Err(err) => {
                                        self.trace_recorder.last_status =
                                            format!("Load failed: {err}");
                                    }
                                }
                            }
                        }
                    });
                });

                ui.add_space(SPACE_SM);

                // Stacked multi-track timeline (`CPU`, `GPU`, `Power`, `Temp`).
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            hig_card_header(
                                ui,
                                "Timeline Scrubber & Replay",
                                "Aligned CPU, GPU, Power, and Temp tracks under one playback scrubber.",
                                accent,
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if self.trace_player.is_some() {
                                kit_status_pill(ui, "Replay Active", StatusTone::Info, spec, &tokens);
                            } else if self.scrub_index.is_some() {
                                kit_status_pill(ui, "Scrubbing", StatusTone::Warning, spec, &tokens);
                            } else {
                                kit_status_pill(ui, "Live Stream", StatusTone::Healthy, spec, &tokens);
                            }
                        });
                    });
                    ui.add_space(SPACE_XS);

                    if let Some(player) = &mut self.trace_player {
                        player.tick();
                        let cpu_vals: Vec<Option<f64>> = player
                            .trace
                            .samples
                            .iter()
                            .map(|s| mean_opt(&s.p_core_loads).or_else(|| mean_opt(&s.e_core_loads)))
                            .collect();
                        let gpu_vals: Vec<Option<f64>> = player
                            .trace
                            .samples
                            .iter()
                            .map(|s| s.gpu_load_percent)
                            .collect();
                        let pwr_vals: Vec<Option<f64>> = player
                            .trace
                            .samples
                            .iter()
                            .map(|s| s.package_watts)
                            .collect();
                        let tmp_vals: Vec<Option<f64>> = player
                            .trace
                            .samples
                            .iter()
                            .map(|s| s.max_thermal_celsius)
                            .collect();
                        let tracks = [
                            TrackSeries {
                                label: "CPU",
                                unit: "%",
                                color: hig_blue(ui),
                                max_val: 100.0,
                                values: cpu_vals,
                            },
                            TrackSeries {
                                label: "GPU",
                                unit: "%",
                                color: hig_green(ui),
                                max_val: 100.0,
                                values: gpu_vals,
                            },
                            TrackSeries {
                                label: "Power",
                                unit: "W",
                                color: hig_amber(ui),
                                max_val: 40.0,
                                values: pwr_vals,
                            },
                            TrackSeries {
                                label: "Temp",
                                unit: "C",
                                color: hig_purple(ui),
                                max_val: 100.0,
                                values: tmp_vals,
                            },
                        ];
                        let dur = player.duration_seconds().max(0.001);
                        let frac = (player.playback_elapsed() / dur).clamp(0.0, 1.0) as f32;
                        if let Some(new_frac) = draw_stacked_tracks(ui, &tracks, frac, spec, &tokens) {
                            player.seek(f64::from(new_frac) * dur);
                        }
                        ui.add_space(SPACE_XS);
                        let mut t = player.playback_elapsed();
                        let mut close_replay = false;
                        ui.horizontal_wrapped(|ui| {
                            if player.playing {
                                if kit_button(ui, "Pause", KitButtonKind::Primary, 0.0, spec, &tokens).clicked() {
                                    player.pause();
                                }
                            } else if kit_button(ui, "Play", KitButtonKind::Primary, 0.0, spec, &tokens).clicked() {
                                player.play();
                            }
                            if kit_button(ui, "Restart", KitButtonKind::Secondary, 0.0, spec, &tokens).clicked() {
                                player.restart();
                            }
                            if kit_button(ui, "Close Replay", KitButtonKind::Secondary, 0.0, spec, &tokens).clicked() {
                                close_replay = true;
                            }
                            if ui.add(egui::Slider::new(&mut t, 0.0..=dur).show_value(false)).changed() {
                                player.seek(t);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_slashed_zero_telemetry(&format!(
                                        "{:.1}s / {:.1}s",
                                        player.playback_elapsed(),
                                        dur
                                    )))
                                    .font(FontId::monospace(TEXT_BODY))
                                    .color(tokens.text_primary),
                                );
                            });
                        });
                        if close_replay {
                            self.trace_player = None;
                        }
                    } else if self.flight_recorder.is_empty() {
                        ui.label(
                            RichText::new("Waiting for telemetry frames...")
                                .color(tokens.text_muted),
                        );
                    } else {
                        let cpu_vals: Vec<Option<f64>> = self
                            .flight_recorder
                            .iter()
                            .map(|f| measured_opt(&f.system.cpu_percent))
                            .collect();
                        let gpu_vals: Vec<Option<f64>> = self
                            .flight_recorder
                            .iter()
                            .map(|f| measured_opt(&f.system.gpu_utilization_percent))
                            .collect();
                        let pwr_vals: Vec<Option<f64>> = self
                            .flight_recorder
                            .iter()
                            .map(|f| measured_opt(&f.hardware_telemetry.soc_power.package_watts))
                            .collect();
                        let tmp_vals: Vec<Option<f64>> = self
                            .flight_recorder
                            .iter()
                            .map(|f| measured_opt(&f.hardware_telemetry.thermals.max_die_celsius))
                            .collect();
                        let tracks = [
                            TrackSeries {
                                label: "CPU",
                                unit: "%",
                                color: hig_blue(ui),
                                max_val: 100.0,
                                values: cpu_vals,
                            },
                            TrackSeries {
                                label: "GPU",
                                unit: "%",
                                color: hig_green(ui),
                                max_val: 100.0,
                                values: gpu_vals,
                            },
                            TrackSeries {
                                label: "Power",
                                unit: "W",
                                color: hig_amber(ui),
                                max_val: 40.0,
                                values: pwr_vals,
                            },
                            TrackSeries {
                                label: "Temp",
                                unit: "C",
                                color: hig_purple(ui),
                                max_val: 100.0,
                                values: tmp_vals,
                            },
                        ];
                        let max_idx = self.flight_recorder.len().saturating_sub(1);
                        let mut cur_idx = self.scrub_index.unwrap_or(max_idx);
                        let frac = if max_idx == 0 {
                            1.0
                        } else {
                            cur_idx as f32 / max_idx as f32
                        };
                        if let Some(new_frac) = draw_stacked_tracks(ui, &tracks, frac, spec, &tokens) {
                            let idx = ((new_frac * max_idx as f32).round() as usize).min(max_idx);
                            self.scrub_index = Some(idx);
                            if let Some(f) = self.flight_recorder.get(idx) {
                                self.snapshot = Arc::clone(f);
                                self.refresh_page_view(false);
                            }
                            cur_idx = idx;
                        }
                        ui.add_space(SPACE_XS);
                        ui.horizontal_wrapped(|ui| {
                            if kit_button(ui, "Resume Live", KitButtonKind::Primary, 0.0, spec, &tokens).clicked() {
                                self.scrub_index = None;
                                if let Some(last) = self.flight_recorder.back() {
                                    self.snapshot = Arc::clone(last);
                                    self.refresh_page_view(false);
                                }
                            }
                            if max_idx > 0
                                && ui
                                    .add(egui::Slider::new(&mut cur_idx, 0..=max_idx).show_value(false))
                                    .changed()
                            {
                                self.scrub_index = Some(cur_idx);
                                if let Some(f) = self.flight_recorder.get(cur_idx) {
                                    self.snapshot = Arc::clone(f);
                                    self.refresh_page_view(false);
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_slashed_zero_telemetry(&format!(
                                        "Frame {} / {}",
                                        cur_idx + 1,
                                        max_idx + 1
                                    )))
                                    .font(FontId::monospace(TEXT_BODY))
                                    .color(tokens.text_primary),
                                );
                            });
                        });
                    }
                });

                ui.add_space(SPACE_SM);

                // Vivid green/coral Snapshot Process Diff table.
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        hig_card_header(ui, "Snapshot Process Diff", "", accent);
                        if let Some(ref diff) = self.last_snapshot_diff {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let dcpu = diff.cpu_percent_delta.unwrap_or(0.0);
                                kit_status_pill(
                                    ui,
                                    &format!("CPU Delta {dcpu:+.1}%"),
                                    StatusTone::Info,
                                    spec,
                                    &tokens,
                                );
                                kit_status_pill(
                                    ui,
                                    &format!("-{} Exited", diff.terminated_processes.len()),
                                    StatusTone::Critical,
                                    spec,
                                    &tokens,
                                );
                                kit_status_pill(
                                    ui,
                                    &format!("+{} Spawned", diff.spawned_processes.len()),
                                    StatusTone::Healthy,
                                    spec,
                                    &tokens,
                                );
                            });
                        }
                    });
                    if let Some(ref diff) = self.last_snapshot_diff {
                        egui::Grid::new("snapshot_diff_table")
                            .num_columns(4)
                            .striped(true)
                            .spacing([16.0, 6.0])
                            .show(ui, |ui| {
                                for h in ["Process Name", "Change", "CPU Delta", "Memory Delta"] {
                                    ui.label(
                                        RichText::new(h)
                                            .font(font_semibold(TEXT_CAPTION))
                                            .color(tokens.text_secondary),
                                    );
                                }
                                ui.end_row();
                                for key in diff.spawned_processes.iter().take(12) {
                                    let name = self
                                        .snapshot
                                        .processes
                                        .iter()
                                        .find(|p| p.key == *key)
                                        .map(|p| p.name.to_string())
                                        .unwrap_or_else(|| format!("PID {}", key.pid));
                                    ui.label(RichText::new(name).font(font_semibold(TEXT_BODY)));
                                    kit_status_pill(ui, "Spawned", StatusTone::Healthy, spec, &tokens);
                                    ui.label(RichText::new("+").font(FontId::monospace(TEXT_BODY)).color(hig_green(ui)));
                                    ui.label(RichText::new("New").font(FontId::monospace(TEXT_BODY)).color(hig_green(ui)));
                                    ui.end_row();
                                }
                                for key in diff.terminated_processes.iter().take(12) {
                                    ui.label(RichText::new(format!("PID {}", key.pid)).font(font_semibold(TEXT_BODY)));
                                    kit_status_pill(ui, "Exited", StatusTone::Critical, spec, &tokens);
                                    ui.label(RichText::new("—").font(FontId::monospace(TEXT_BODY)).color(hig_red(ui)));
                                    ui.label(RichText::new("Released").font(FontId::monospace(TEXT_BODY)).color(hig_red(ui)));
                                    ui.end_row();
                                }
                                for m in diff.modified_processes.iter().take(16) {
                                    let dcpu = m.cpu_delta_percent.unwrap_or(0.0);
                                    let dmem = m.footprint_delta_bytes.unwrap_or(0.0);
                                    let tone = if dcpu >= 0.0 {
                                        StatusTone::Healthy
                                    } else {
                                        StatusTone::Critical
                                    };
                                    let col = if dcpu >= 0.0 { hig_green(ui) } else { hig_red(ui) };
                                    ui.label(RichText::new(m.name.as_str()).font(font_semibold(TEXT_BODY)));
                                    kit_status_pill(ui, "Modified", tone, spec, &tokens);
                                    ui.label(
                                        RichText::new(format!("{dcpu:+.1}%"))
                                            .font(FontId::monospace(TEXT_BODY))
                                            .color(col),
                                    );
                                    let mem_str = if dmem >= 0.0 {
                                        format!("+{}", format_bytes(dmem as u64))
                                    } else {
                                        format!("-{}", format_bytes((-dmem) as u64))
                                    };
                                    ui.label(
                                        RichText::new(mem_str)
                                            .font(FontId::monospace(TEXT_BODY))
                                            .color(if dmem >= 0.0 { hig_green(ui) } else { hig_red(ui) }),
                                    );
                                    ui.end_row();
                                }
                            });
                    } else {
                        ui.label(
                            RichText::new(if self.last_diff_summary.is_empty() {
                                "Click Capture & Diff Now to compare running processes against your baseline."
                            } else {
                                self.last_diff_summary.as_str()
                            })
                            .font(FontId::proportional(TEXT_BODY))
                            .color(tokens.text_secondary),
                        );
                    }
                });
            });
    }
}

pub(crate) fn list_trace_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("nexustrace"))
        .collect();
    files.sort();
    files.reverse();
    files
}

#[cfg(test)]
mod activity_recorder_wave4_tests {
    use super::*;
    use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
    use nexus_core::DisplayMode;

    #[test]
    fn stacked_tracks_render_four_aligned_lanes_and_handle_empty_and_populated_data() {
        let ctx = egui::Context::default();
        let style = UiStyle::NexusModern;
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        let tracks = [
            TrackSeries {
                label: "CPU",
                unit: "%",
                color: Color32::from_rgb(59, 130, 246),
                max_val: 100.0,
                values: vec![Some(20.0), Some(42.0), Some(38.0), Some(61.0)],
            },
            TrackSeries {
                label: "GPU",
                unit: "%",
                color: Color32::from_rgb(16, 185, 129),
                max_val: 100.0,
                values: vec![Some(10.0), Some(24.0), Some(18.0), Some(30.0)],
            },
            TrackSeries {
                label: "Power",
                unit: "W",
                color: Color32::from_rgb(245, 158, 11),
                max_val: 40.0,
                values: vec![Some(11.0), Some(16.5), Some(14.0), Some(21.0)],
            },
            TrackSeries {
                label: "Temp",
                unit: "C",
                color: Color32::from_rgb(168, 85, 247),
                max_val: 100.0,
                values: vec![Some(45.0), Some(52.0), Some(49.0), Some(58.0)],
            },
        ];
        for frac in [0.0_f32, 0.5, 1.0, f32::NAN] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(980.0, 320.0))),
                    ..Default::default()
                },
                |ui| {
                    let res = draw_stacked_tracks(ui, &tracks, frac, style.spec(), &tokens);
                    assert!(res.is_none());
                },
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
    }
}
