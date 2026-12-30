#![forbid(unsafe_code)]

use crate::confirm::ProcAction;
use crate::desktop::GuiApp;
use crate::faces::{CompressedHistoryGraph, DashboardTile, FaceKind, SensorPath};
use crate::shell::gpu_passes::{ShaderPassKind, embed_wgsl_pass};
use crate::style::{
    DashboardArchetype, GaugeMetaphor, InstrumentStyleOverride, MeterVariant, ResolvedStyleTokens,
    StyleSpec,
};
use crate::style_painters::{
    SurfacePainter, draw_focus_ring, draw_gloss_bar_overlay, format_slashed_zero_telemetry,
};
use crate::theme::spacing::{
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, TEXT_TITLE, font_semibold,
};
use crate::views::pages_editor::{PageEditOp, PageMenuAction};
use crate::views::processes::resolve_menu_target;
use crate::views::system_info::health_level_hig_color;
use crate::views::{Destination, GuiView, PerfSubTab};
use crate::widgets::cards::{
    draw_legend_item, hig_amber, hig_blue, hig_card, hig_card_header, hig_gray, hig_green,
    hig_purple, hig_red, hig_status_pill, hig_view_header,
};
use crate::widgets::format::{
    format_bytes, format_metric_bytes, format_metric_with_unit, format_sensor_value, measured_opt,
    measured_zero, metric_mib, sum_measured_metrics,
};
use crate::widgets::kit::{StatusTone, kit_meter, kit_primary_gauge, kit_status_pill};
use crate::widgets::meters::{
    draw_gauge_ring, draw_hig_progress_bar, draw_inline_hbar, draw_single_vfd_bar, draw_stacked_bar,
};
use crate::widgets::motion::{salted_motion_id, step_odometer, view_motion_key};
use crate::widgets::sparklines::{
    draw_inline_sparkline, draw_multi_series_history_canvas,
    draw_multi_series_history_canvas_with_units,
};
use compact_str::CompactString;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke,
    Vec2,
};
use nexus_collectors_macos::system_ops::statvfs_volume_bytes;
use nexus_core::{
    DisplayMode, HealthLevel, HealthScoring, HostPlatform, InstrumentStyle, Metric, MetricReading,
    ProcessKey, ProcessSnapshot, SystemSnapshot, format_perf_levels,
};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum SummaryTileTarget {
    CpuMeter,
    PowerMeter,
    TempMeter,
    GpuMeter,
    CpuOverview,
    MemoryUtilization,
    Network,
    Disks,
    AneNpu,
    SystemPressureHealth,
}

pub(crate) fn summary_tile_route(target: SummaryTileTarget) -> (Destination, PerfSubTab) {
    let subtab = match target {
        SummaryTileTarget::CpuMeter | SummaryTileTarget::CpuOverview => PerfSubTab::Cpu,
        SummaryTileTarget::PowerMeter => PerfSubTab::Energy,
        SummaryTileTarget::TempMeter => PerfSubTab::Thermals,
        SummaryTileTarget::GpuMeter => PerfSubTab::Gpu,
        SummaryTileTarget::MemoryUtilization | SummaryTileTarget::SystemPressureHealth => {
            PerfSubTab::Memory
        }
        SummaryTileTarget::Network => PerfSubTab::Network,
        SummaryTileTarget::Disks => PerfSubTab::Disks,
        SummaryTileTarget::AneNpu => PerfSubTab::Npu,
    };
    (Destination::Performance, subtab)
}

pub(crate) fn top_cpu_indices(processes: &[ProcessSnapshot], limit: usize) -> Vec<usize> {
    if limit == 0 || processes.is_empty() {
        return Vec::new();
    }
    let mut indices: Vec<usize> = (0..processes.len()).collect();
    let cmp = |&ia: &usize, &ib: &usize| {
        let a = &processes[ia];
        let b = &processes[ib];
        let ca = measured_opt(&a.cpu_percent).unwrap_or(0.0);
        let cb = measured_opt(&b.cpu_percent).unwrap_or(0.0);
        cb.partial_cmp(&ca)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let ma = metric_mib(&a.phys_footprint_bytes);
                let mb = metric_mib(&b.phys_footprint_bytes);
                mb.partial_cmp(&ma).unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.key.pid.cmp(&b.key.pid))
    };
    if indices.len() > limit {
        indices.select_nth_unstable_by(limit, cmp);
        indices.truncate(limit);
    }
    indices.sort_by(cmp);
    indices
}

#[cfg(test)]
pub(crate) fn rank_top_cpu_processes(
    processes: &[ProcessSnapshot],
    limit: usize,
) -> Vec<&ProcessSnapshot> {
    top_cpu_indices(processes, limit)
        .into_iter()
        .map(|idx| &processes[idx])
        .collect()
}

impl GuiApp {
    pub(crate) fn draw_summary_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        if self.screenshot_out.is_some() {
            let r = ui.max_rect();
            self.layout_probe = format!(
                "density={:?} page_margin_px={} content_rect=[{:.0},{:.0} {:.0}x{:.0}] (points)",
                self.app.theme.density,
                self.app.theme.density.page_margin(self.page_view.margin),
                r.min.x,
                r.min.y,
                r.width(),
                r.height()
            );
        }
        let popout = self.app.theme.resolve_popout(true, self.gaming_mode.active);
        let positional =
            popout.positional_palette || self.app.theme.display_mode == DisplayMode::Color;

        self.platform_cache.ensure_volumes();

        // View Header + Right-Aligned Mode Switcher Pill Bar
        let is_dashboard = self.active_page_is_dashboard();
        let page_title = self
            .page_library
            .entries()
            .into_iter()
            .find(|e| e.id == self.active_page)
            .map_or_else(|| "Dashboard".to_string(), |e| e.title);
        let mut menu_action: Option<PageMenuAction> = None;
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                let dash_sub = if !is_dashboard {
                    "Your page. Use Edit to add rows and tiles."
                } else if cfg!(target_os = "macos") {
                    "Real-time overview of your Mac's health, processor load, memory pressure, and active applications."
                } else if cfg!(target_os = "linux") {
                    "Real-time overview of your Linux host's health, processor load, memory pressure, and active processes."
                } else {
                    "Real-time overview of your Windows system's health, processor load, memory pressure, and active processes."
                };
                hig_view_header(ui, &page_title, dash_sub, accent);
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                ui.menu_button("Page actions", |ui| {
                    let id = self.active_page.clone();
                    menu_action = self.page_actions_menu(ui, &id, true);
                })
                .response
                .on_hover_text("Add, rename, reorder, and manage pages");
                let editing = self.page_editor.is_editing();
                if ui
                    .selectable_label(editing, "Edit")
                    .on_hover_text("Add, reorder, remove, or configure the Pro telemetry tiles")
                    .clicked()
                {
                    self.toggle_page_edit();
                }
            });
        });
        if let Some(action) = menu_action {
            self.apply_page_menu_action(action);
        }
        if let Some(err) = self.page_action_error.clone() {
            ui.horizontal(|ui| {
                ui.colored_label(ui.visuals().error_fg_color, err);
                if ui.small_button("Dismiss").clicked() {
                    self.page_action_error = None;
                }
            });
        }
        if self.page_editor.is_editing() {
            self.draw_page_edit_toolbar(ui, accent);
        }

        // Default Dashboard renders the single style-driven `DashboardBlueprint`.
        // Edit mode, non-dashboard pages, and `dashboard_uses_custom_tiles` users render
        // through the preserved Custom Pages path below (using active `SurfacePainter`).
        if is_dashboard && !self.page_editor.is_editing() && !self.dashboard_uses_custom_tiles {
            self.draw_dashboard_blueprint(ui, accent);
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("dashboard_main_scroll")
            .max_height((ui.available_height() - 4.0).max(200.0))
            .show(ui, |ui| {
                // The whole Dashboard is the page (PR 6): the builtin.dashboard template rows
                // (meters, health, overview cards, top processes), then the Pro rows.
                self.draw_dashboard_page(ui, positional, accent);
            });
    }

    pub(crate) fn navigate_to_perf_subtab(&mut self, subtab: PerfSubTab) {
        self.perf_subtab = subtab;
        self.scroll_to_perf_subtab = true;
        self.active_view = GuiView::Dest(Destination::Performance);
    }

    pub(crate) fn jump_to_process_pid(&mut self, key: ProcessKey) {
        self.selected_pid = Some(key.pid);
        self.scroll_to_selected_pid = true;
        self.app.process_table.search_query.clear();
        self.app.process_table.show_filter = crate::table_header::ShowFilter::All;
        self.app
            .process_table
            .ensure_pid_visible_in_tree(&self.snapshot, key.pid);
        self.app.process_table.selected_key = Some(key);
        self.app.process_table.selection.click(
            &key,
            crate::selection::ClickMods::default(),
            &[key],
        );
        self.page_drawer = None;
        self.active_view = GuiView::Dest(Destination::Processes);
    }

    /// Unified declarative Dashboard body driven purely by `spec.manifest.dashboard_archetype`,
    /// `SurfacePainter`, and `WidgetKit` (zero `match spec.style` branches).
    pub(crate) fn draw_dashboard_blueprint(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let snap = Arc::clone(&self.snapshot);
        let at = snap.sampled_at_ns;
        if self.top_cpu_cache.as_ref().is_none_or(|(t, _, _)| *t != at) {
            let top = top_cpu_indices(&snap.processes, 5);
            let mut buf = [0usize; 5];
            let cnt = top.len().min(5);
            buf[..cnt].copy_from_slice(&top[..cnt]);
            self.top_cpu_cache = Some((at, buf, cnt));
        }
        let (_, cpu_buf, cpu_cnt) = self.top_cpu_cache.unwrap_or((at, [0; 5], 0));
        let volume = self
            .platform_cache
            .volumes
            .iter()
            .find(|v| v.mount_point == "/")
            .or_else(|| self.platform_cache.volumes.first())
            .and_then(|v| measured_opt(&v.total_bytes).zip(measured_opt(&v.available_bytes)))
            .or_else(|| {
                snap.disks.iter().find_map(|d| {
                    measured_opt(&d.root_total_bytes).zip(measured_opt(&d.root_available_bytes))
                })
            });
        let health = self.health_report();
        let hw = self.platform_cache.hardware.as_deref();
        let host_label = hw
            .map(|h| format!("{} · {} {}", h.chip_model, h.os_name, h.os_version))
            .unwrap_or_else(|| HostPlatform::current().power_telemetry_badge().to_string());
        let tokens = self.style_tokens;
        let theme = &self.app.theme;
        let inputs = DashInputs {
            snap: &snap,
            cpu_history: &self.app.cpu_history,
            mem_history: &self.perf_mem_history,
            spec: theme.ui_style.spec(),
            tokens: &tokens,
            instrument: theme.effective_instrument_style(),
            instrument_override: theme.instrument_style_override,
            reduced_motion: crate::theme::os_prefers_reduced_motion(),
            accent,
            top_cpu: &cpu_buf[..cpu_cnt],
            volume,
            on_battery: crate::theme::os_on_battery_power(),
            npu_label: PerfSubTab::Npu.label(),
            health_score: Some(health.overall_score),
            health_level: Some(health.overall_level),
            host_summary: &host_label,
        };
        let action = draw_dashboard_blueprint_body(ui, &inputs);
        match action {
            Some(DashAction::Open(target)) => {
                let (_, subtab) = summary_tile_route(target);
                self.navigate_to_perf_subtab(subtab);
            }
            Some(DashAction::JumpToProcess(key)) => self.jump_to_process_pid(key),
            Some(DashAction::OpenProcesses) => {
                self.active_view = GuiView::Dest(Destination::Processes);
            }
            Some(DashAction::SetInstrument(o)) => {
                self.app.theme.instrument_style_override = o;
                self.app.theme.sync_instrument_style();
                self.mark_prefs_dirty();
            }
            None => {}
        }
    }

    /// The plain-language host summary beside the health gauge (`gauge` caption
    /// `hostSummary`). Moved from the hand-drawn Dashboard hero card.
    pub(crate) fn draw_host_summary(&mut self, ui: &mut egui::Ui) {
        let snap = Arc::clone(&self.snapshot);
        let health = self.health_report();
        let sp = &snap.hardware_telemetry.soc_power;
        let th = &snap.hardware_telemetry.thermals;
        let cpu_pct = measured_opt(&snap.system.cpu_percent);
        let mem_pct = measured_opt(&snap.system.mem_used_percent);
        let die_c = measured_opt(&th.max_die_celsius);
        let pkg_w = measured_opt(&sp.package_watts);
        let warn_lvl = measured_opt(&th.warning_level).unwrap_or(0.0);
        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width());
                            let host_noun = if cfg!(target_os = "macos") {
                                "Mac"
                            } else if cfg!(target_os = "linux") {
                                "Linux host"
                            } else {
                                "Windows system"
                            };
                            let headline_col = health_level_hig_color(ui, health.overall_level);
                            let headline = match health.overall_level {
                                HealthLevel::Excellent | HealthLevel::Good => {
                                    format!("Your {host_noun} is running smoothly.")
                                }
                                HealthLevel::Fair => {
                                    format!("Your {host_noun} is under moderate load.")
                                }
                                HealthLevel::Poor | HealthLevel::Critical => {
                                    "High resource pressure detected.".to_string()
                                }
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(headline)
                                        .font(FontId::proportional(TEXT_TITLE))
                                        .strong()
                                        .color(ui.visuals().strong_text_color()),
                                );
                                hig_status_pill(
                                    ui,
                                    health.overall_level.as_str(),
                                    headline_col,
                                );
                            });

                            if let Some(hw) = self.platform_cache.hardware.as_deref() {
                                let up_text = SensorPath::new("os", "system", "uptime")
                                    .resolve_value_with_hw(&self.snapshot, Some(hw))
                                    .map(|v| v.format_display(""))
                                    .unwrap_or_else(|| "n/a".to_string());
                                ui.label(
                                    RichText::new(format!(
                                        "{} ({}) · {} {} · Host: {} · Uptime: {}",
                                        hw.chip_model,
                                        hw.architecture,
                                        hw.os_name,
                                        hw.os_version,
                                        hw.hostname,
                                        up_text
                                    ))
                                    .font(FontId::proportional(TEXT_BODY))
                                    .color(ui.visuals().weak_text_color()),
                                );
                            }
                            ui.add_space(SPACE_XS);

                            let cpu_desc = match cpu_pct {
                                Some(c) if c < 35.0 => format!("light ({c:.1}%)"),
                                Some(c) if c < 75.0 => format!("moderate ({c:.1}%)"),
                                Some(c) => format!("heavy ({c:.1}%)"),
                                None => "unavailable".to_string(),
                            };
                            let swap_used_str = format_metric_bytes(&self.snapshot.system.swap_used_bytes);
                            let mem_desc = match mem_pct {
                                Some(m) if m < 75.0 => {
                                    format!("normal ({m:.1}% used, {swap_used_str} swap)")
                                }
                                Some(m) if m < 88.0 => {
                                    format!("elevated ({m:.1}% used, {swap_used_str} swap)")
                                }
                                Some(m) => format!("high ({m:.1}% used, {swap_used_str} swap)"),
                                None => "unavailable".to_string(),
                            };
                            let temp_desc = match die_c {
                                Some(t) if t < 65.0 => format!("cool ({t:.1} C)"),
                                Some(t) if t <= 85.0 => format!("warm ({t:.1} C)"),
                                Some(t) => format!("hot ({t:.1} C)"),
                                None => "unavailable".to_string(),
                            };
                            let core_summary = if self.snapshot.system.perf_levels.len() > 2 {
                                format!(
                                    "{} cores",
                                    format_perf_levels(&self.snapshot.system.perf_levels)
                                )
                            } else {
                                let p_cnt = self.snapshot.system.performance_core_count;
                                let e_cnt = self.snapshot.system.efficiency_core_count;
                                format!("{p_cnt} Performance and {e_cnt} Efficiency cores")
                            };
                            let proc_cnt = self.snapshot.processes.len();
                            let pwr_str = pkg_w.map_or_else(
                                || "unavailable".to_string(),
                                |w| format!("{w:.1} W"),
                            );
                            let throttle_str = if warn_lvl > 0.0 || die_c.is_some_and(|t| t > 95.0) {
                                "with thermal throttling pressure active."
                            } else {
                                "with no thermal throttling."
                            };

                            let summary_prose = format!(
                                "Processor load is {cpu_desc}, memory pressure is {mem_desc}, and silicon temperatures are {temp_desc}. {proc_cnt} processes are active across {core_summary}. Power draw is {pwr_str} {throttle_str}"
                            );
                            ui.label(
                                RichText::new(summary_prose)
                                    .font(FontId::proportional(TEXT_BODY))
                                    .color(ui.visuals().text_color()),
                            );
        });
    }

    /// One Dashboard overview card (`overview` face). Moved from the hand-drawn pillars; the
    /// card draws its own frame and header.
    pub(crate) fn draw_overview_card(
        &mut self,
        ui: &mut egui::Ui,
        topic: crate::pages::view::OverviewTopic,
        accent: Color32,
    ) {
        use crate::pages::view::OverviewTopic;
        let snap = Arc::clone(&self.snapshot);
        let sp = &snap.hardware_telemetry.soc_power;
        let th = &snap.hardware_telemetry.thermals;
        let mem_pct = measured_opt(&snap.system.mem_used_percent);
        let gpu_pct = measured_opt(&snap.system.gpu_utilization_percent);
        let die_c = measured_opt(&th.max_die_celsius);
        let pkg_w = measured_opt(&sp.package_watts);
        match topic {
            OverviewTopic::Cpu => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Processor (CPU & Clusters)")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::Performance);
                            }
                        });
                    });
                    ui.label(
                            RichText::new("Total, user-space, and kernel utilization across Performance and Efficiency cores.")
                                .font(FontId::proportional(TEXT_BODY))
                                .color(ui.visuals().weak_text_color()),
                        );
                    ui.add_space(SPACE_SM);
                    let p_user = self
                        .perf_cpu_user_history
                        .samples
                        .back()
                        .and_then(|s| s.value);
                    let p_sys = self
                        .perf_cpu_sys_history
                        .samples
                        .back()
                        .and_then(|s| s.value);
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Total: {}",
                                self.snapshot.system.cpu_percent.format_with_unit(1, "%")
                            ),
                            accent,
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "User: {}",
                                p_user.map_or_else(|| "n/a".to_string(), |v| format!("{v:.1}%"))
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "System: {}",
                                p_sys.map_or_else(|| "n/a".to_string(), |v| format!("{v:.1}%"))
                            ),
                            hig_red(ui),
                        );
                    });
                    ui.add_space(SPACE_XS);
                    let series = [
                        ("Total CPU", accent, &self.app.cpu_history),
                        ("User", hig_blue(ui), &self.perf_cpu_user_history),
                        ("System", hig_red(ui), &self.perf_cpu_sys_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &series,
                        accent,
                        76.0,
                        false,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        false,
                        0.0,
                        100.0,
                        "%",
                    );
                    ui.add_space(SPACE_XS);
                    let p_mhz_part = measured_opt(&sp.p_cluster_mhz)
                        .map_or_else(String::new, |m| format!(" ({m:.0} MHz)"));
                    let e_mhz_part = measured_opt(&sp.e_cluster_mhz)
                        .map_or_else(String::new, |m| format!(" ({m:.0} MHz)"));
                    ui.label(
                        RichText::new(format!(
                            "P-Cluster Active Residency {}{} · E-Cluster Active Residency {}{} · 1m load {}",
                            sp.p_cluster_active_residency_percent
                                .format_with_unit(1, "%"),
                            p_mhz_part,
                            sp.e_cluster_active_residency_percent
                                .format_with_unit(1, "%"),
                            e_mhz_part,
                            self.snapshot.system.load_avg_1m.format_with_unit(2, "")
                        ))
                        .font(FontId::proportional(TEXT_BODY))
                        .color(ui.visuals().weak_text_color()),
                    );
                });
            }
            OverviewTopic::Memory => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Memory (RAM Composition)")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::Performance);
                            }
                        });
                    });
                    ui.label(
                            RichText::new("Physical memory allocation across apps, kernel wired pages, compression, and free headroom.")
                                .font(FontId::proportional(TEXT_BODY))
                                .color(ui.visuals().weak_text_color()),
                        );
                    ui.add_space(SPACE_SM);

                    let total_b = measured_zero(&self.snapshot.system.mem_total_bytes).max(1.0);
                    let active_b = measured_zero(&self.snapshot.system.mem_active_bytes);
                    let wired_b = measured_zero(&self.snapshot.system.mem_wired_bytes);
                    let comp_b = measured_zero(&self.snapshot.system.mem_compressed_bytes);
                    let cached_free_b = measured_zero(&self.snapshot.system.mem_cached_files_bytes)
                        + measured_zero(&self.snapshot.system.mem_free_bytes);
                    let (pres_lbl, pres_col) = match mem_pct {
                        Some(m) if m > 88.0 => ("High Pressure", hig_red(ui)),
                        Some(m) if m >= 75.0 => ("Moderate Pressure", hig_amber(ui)),
                        _ => ("Normal Pressure", hig_green(ui)),
                    };
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, pres_lbl, pres_col);
                        ui.label(format!(
                            "{} / {} used · Swap: {}",
                            format_metric_bytes(&self.snapshot.system.mem_used_bytes),
                            format_bytes(total_b as u64),
                            format_metric_bytes(&self.snapshot.system.swap_used_bytes),
                        ));
                    });
                    ui.add_space(SPACE_XS);
                    let mem_segs = [
                        ("App Memory", active_b, hig_blue(ui)),
                        ("Wired System", wired_b, hig_amber(ui)),
                        ("Compressed", comp_b, hig_purple(ui)),
                        ("Cached / Free", cached_free_b, hig_green(ui)),
                    ];
                    draw_stacked_bar(ui, ui.available_width(), 14.0, 4, &mem_segs, total_b);
                    ui.add_space(SPACE_XS);
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, bytes, col) in mem_segs {
                            draw_legend_item(
                                ui,
                                col,
                                &format!("{lbl}: {}", format_bytes(bytes as u64)),
                                FontId::proportional(TEXT_BODY),
                            );
                        }
                    });
                    ui.add_space(SPACE_XS);
                    let mem_series = [("Memory %", hig_blue(ui), &self.perf_mem_history)];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &mem_series,
                        accent,
                        76.0,
                        false,
                        40,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        false,
                        0.0,
                        100.0,
                        "%",
                    );
                });
            }
            OverviewTopic::Gpu => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Graphics & Silicon Power")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::AppleSilicon);
                            }
                        });
                    });
                    let gpu_sub = if HostPlatform::current().is_macos() {
                        "Apple GPU activity, package power draw, and max die thermal state."
                            .to_string()
                    } else if !self.snapshot.system.gpu_model.is_empty()
                        && !self
                            .snapshot
                            .system
                            .gpu_model
                            .eq_ignore_ascii_case("unknown")
                    {
                        format!(
                            "{} activity, board power draw, and GPU/CPU thermal state.",
                            self.snapshot.system.gpu_model
                        )
                    } else {
                        "Dedicated & integrated GPU activity, board power draw, and thermal state."
                            .to_string()
                    };
                    ui.label(
                        RichText::new(gpu_sub)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        let (temp_lbl, temp_col) = match die_c {
                            Some(t) if t > 85.0 => (format!("Hot · {t:.1} C"), hig_red(ui)),
                            Some(t) if t >= 65.0 => (format!("Warm · {t:.1} C"), hig_amber(ui)),
                            Some(t) => (format!("Cool · {t:.1} C"), hig_green(ui)),
                            None => ("Temp Unavailable".to_string(), hig_gray(ui)),
                        };
                        hig_status_pill(ui, &temp_lbl, temp_col);
                        hig_status_pill(
                            ui,
                            &format!("Package: {}", sp.package_watts.format_with_unit(1, "W")),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "GPU: {}",
                                self.snapshot
                                    .system
                                    .gpu_utilization_percent
                                    .format_with_unit(1, "%")
                            ),
                            hig_green(ui),
                        );
                    });
                    ui.add_space(SPACE_XS);
                    let gfx_series = [
                        ("GPU %", hig_green(ui), "%", &self.perf_gpu_history),
                        (
                            "Package W",
                            hig_amber(ui),
                            " W",
                            &self.perf_pkg_watts_history,
                        ),
                    ];
                    draw_multi_series_history_canvas_with_units(
                        ui,
                        "",
                        &gfx_series,
                        accent,
                        76.0,
                        false,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                    ui.add_space(SPACE_XS);
                    let gpu_explain = match (gpu_pct, pkg_w) {
                        (Some(g), Some(w)) => format!(
                            "{} is at {g:.1}% utilization while drawing {w:.1} W.",
                            self.snapshot.system.gpu_model
                        ),
                        _ => format!(
                            "Live telemetry for {} and {} power rails.",
                            self.snapshot.system.gpu_model,
                            if HostPlatform::current().is_macos() {
                                "Apple Silicon"
                            } else {
                                "processor & GPU"
                            }
                        ),
                    };
                    ui.label(
                        RichText::new(gpu_explain)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            }
            OverviewTopic::StorageNetwork => {
                let col_w = ui.available_width();
                hig_card(ui, |ui| {
                    ui.set_max_width((col_w - 32.0).max(180.0));
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Storage & Network")
                                .font(FontId::proportional(TEXT_SECTION))
                                .strong()
                                .color(ui.visuals().strong_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("View Details ›").clicked() {
                                self.active_view = GuiView::Dest(Destination::DiskSpace);
                            }
                        });
                    });
                    ui.label(
                        RichText::new("Root volume capacity and live disk and network throughput.")
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(SPACE_SM);

                    let (vol_total_b, vol_used_b, vol_avail_b) = if let Some(root_v) = self
                        .platform_cache
                        .volumes
                        .iter()
                        .find(|v| v.mount_point == "/")
                        .or_else(|| self.platform_cache.volumes.first())
                    {
                        let tot = measured_zero(&root_v.total_bytes) as u64;
                        let avail = measured_zero(&root_v.available_bytes) as u64;
                        let used = tot.saturating_sub(avail);
                        (tot.max(1), used, avail)
                    } else {
                        let (t, a, u) = statvfs_volume_bytes(Path::new(&self.disk_scan_path_input))
                            .unwrap_or((1, 0, 0));
                        (t.max(1), u, a)
                    };
                    let used_frac = (vol_used_b as f64 / vol_total_b as f64).clamp(0.0, 1.0) as f32;
                    let vol_col = if used_frac > 0.90 {
                        hig_red(ui)
                    } else if used_frac > 0.78 {
                        hig_amber(ui)
                    } else {
                        hig_blue(ui)
                    };
                    ui.label(
                        RichText::new(format!(
                            "{}: {} used of {} ({} free)",
                            HostPlatform::current().system_drive_title(),
                            format_bytes(vol_used_b),
                            format_bytes(vol_total_b),
                            format_bytes(vol_avail_b)
                        ))
                        .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    draw_hig_progress_bar(ui, ui.available_width(), 14.0, used_frac, vol_col);
                    ui.add_space(SPACE_SM);

                    let d_read = sum_measured_metrics(
                        self.snapshot.disks.iter().map(|d| &d.read_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        / (1024.0 * 1024.0);
                    let d_write = sum_measured_metrics(
                        self.snapshot.disks.iter().map(|d| &d.write_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        / (1024.0 * 1024.0);
                    let n_down = sum_measured_metrics(
                        self.snapshot.networks.iter().map(|n| &n.rx_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        * 8.0
                        / 1_000_000.0;
                    let n_up = sum_measured_metrics(
                        self.snapshot.networks.iter().map(|n| &n.tx_bytes_per_sec),
                    )
                    .unwrap_or(0.0)
                        * 8.0
                        / 1_000_000.0;

                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, &format!("Disk Read: {d_read:.1} MB/s"), hig_blue(ui));
                        hig_status_pill(
                            ui,
                            &format!("Disk Write: {d_write:.1} MB/s"),
                            hig_amber(ui),
                        );
                        hig_status_pill(ui, &format!("Net Down: {n_down:.1} Mbps"), hig_green(ui));
                        hig_status_pill(ui, &format!("Net Up: {n_up:.1} Mbps"), hig_purple(ui));
                    });
                    ui.add_space(SPACE_SM);
                    ui.label(
                            RichText::new(format!(
                                "Volume is {:.1}% full with {:.1} MB/s total disk activity and {:.1} Mbps combined network traffic.",
                                used_frac * 100.0,
                                d_read + d_write,
                                n_down + n_up
                            ))
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                        );
                });
            }
        }
    }

    /// The top processes card (`table` face, view `top5`). Moved from the hand-drawn
    /// Dashboard section.
    pub(crate) fn draw_top_processes_card(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let mut throttle_action_target: Option<(ProcessKey, String)> = None;
        let mut inspect_action_target: Option<ProcessKey> = None;
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(HostPlatform::current().what_is_using_my_host_title())
                        .font(FontId::proportional(TEXT_SECTION))
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("View All Processes ›").clicked() {
                        self.active_view = GuiView::Dest(Destination::Processes);
                    }
                });
            });
            ui.label(
                        RichText::new("Top 5 active applications and processes ranked by combined processor and memory impact.")
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().weak_text_color()),
                    );
            ui.add_space(SPACE_SM);

            let total_mem_mib = measured_opt(&self.snapshot.system.mem_total_bytes)
                .map_or(16_384.0, |b| (b / (1024.0 * 1024.0)).max(1.0));
            let mut ranked: Vec<(&nexus_core::ProcessSnapshot, f64, f64, f64)> = self
                .snapshot
                .processes
                .iter()
                .map(|p| {
                    let c = measured_opt(&p.cpu_percent).unwrap_or(0.0);
                    let m_mib = metric_mib(&p.phys_footprint_bytes);
                    let impact = c * 1.5 + (m_mib / 1024.0) * 10.0;
                    (p, c, m_mib, impact)
                })
                .collect();
            ranked.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));

            if ranked.is_empty() {
                ui.label("No active process metrics available in snapshot.");
            } else {
                // Phase B: no row buttons. A click on the name opens the inspector; the
                // row's context menu holds Inspect and Throttle.
                egui::Grid::new("dashboard_top_processes_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([14.0, 0.0])
                            .min_row_height(self.app.theme.density.row_height())
                            .show(ui, |ui| {
                                ui.label(RichText::new("Application / Process").strong());
                                ui.label(RichText::new("Impact").strong());
                                ui.label(RichText::new("CPU %").strong());
                                ui.label(RichText::new("Memory").strong());
                                ui.end_row();

                                for &(proc_snap, cpu_pct_val, mem_mib, _) in ranked.iter().take(5) {
                                    // Ids follow the process, not the row slot: the list re-sorts
                                    // every snapshot, and the menu must not slide to another process.
                                    ui.push_id(proc_snap.key, |ui| {
                                        ui.horizontal(|ui| {
                                            let name = ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(proc_snap.name.as_str())
                                                            .strong(),
                                                    )
                                                    .sense(egui::Sense::click()),
                                                )
                                                .on_hover_text(
                                                    "Click to open the Process Inspector. Right-click for more actions.",
                                                );
                                            if name.clicked() {
                                                inspect_action_target = Some(proc_snap.key);
                                            }
                                            // Capture the target when the menu opens.
                                            let target_id = name.id.with("menu_target");
                                            if name.secondary_clicked() {
                                                ui.ctx().data_mut(|d| {
                                                    d.insert_temp(target_id, proc_snap.key)
                                                });
                                            }
                                            name.context_menu(|ui| {
                                                let captured: Option<ProcessKey> =
                                                    ui.ctx().data(|d| d.get_temp(target_id));
                                                let target = resolve_menu_target(
                                                    captured,
                                                    self.snapshot.processes.iter().map(|p| p.key),
                                                );
                                                let Some(target) = target else {
                                                    ui.label("Process has exited.");
                                                    return;
                                                };
                                                if ui.button("Inspect").clicked() {
                                                    inspect_action_target = Some(target);
                                                    ui.close();
                                                }
                                                if ui
                                                    .button("Throttle (Nice +10)")
                                                    .on_hover_text(
                                                        "Lower process scheduling priority (Nice +10, PID+token verified dry-run)",
                                                    )
                                                    .clicked()
                                                {
                                                    if let Some(p) = self
                                                        .snapshot
                                                        .processes
                                                        .iter()
                                                        .find(|p| p.key == target)
                                                    {
                                                        throttle_action_target =
                                                            Some((target, p.name.to_string()));
                                                    }
                                                    ui.close();
                                                }
                                            });
                                            ui.label(
                                                RichText::new(format!(
                                                    "PID {}",
                                                    proc_snap.key.pid
                                                ))
                                                .font(FontId::proportional(TEXT_BODY))
                                                .color(ui.visuals().weak_text_color()),
                                            );
                                        });
                                    });

                                    let (imp_lbl, imp_col) = if cpu_pct_val >= 35.0 {
                                        ("High CPU", hig_red(ui))
                                    } else if mem_mib >= 1536.0 {
                                        ("High Memory", hig_purple(ui))
                                    } else if cpu_pct_val >= 10.0 || mem_mib >= 512.0 {
                                        ("Moderate", hig_blue(ui))
                                    } else {
                                        ("Light", hig_green(ui))
                                    };
                                    hig_status_pill(ui, imp_lbl, imp_col);

                                    let cpu_lbl = proc_snap.cpu_percent.format_with_unit(1, "%");
                                    if let Some(spark) =
                                        self.platform_cache.process_sparklines.get(&proc_snap.key)
                                    {
                                        draw_inline_sparkline(
                                            ui,
                                            &spark.cpu,
                                            false,
                                            &cpu_lbl,
                                            accent,
                                        );
                                    } else {
                                        ui.label(cpu_lbl);
                                    }

                                    let mem_lbl = format!("{mem_mib:.1} MiB");
                                    let mem_frac = (mem_mib / total_mem_mib).clamp(0.0, 1.0) as f32;
                                    draw_inline_hbar(ui, mem_frac, &mem_lbl, accent);
                                    ui.end_row();
                                }
                            });
            }
        });
        if let Some(key) = inspect_action_target {
            self.selected_pid = Some(key.pid);
            self.app.process_table.selected_key = Some(key);
            self.app.process_table.selection.click(
                &key,
                crate::selection::ClickMods::default(),
                &[key],
            );
            self.app.process_table.inspector_open = true;
            self.page_drawer = None;
        }
        if let Some((key, name)) = throttle_action_target {
            self.request_process_action(vec![(key, name)], ProcAction::SetPriority, Some(10));
        }
    }

    /// Draws the Dashboard page rows from the cached view-model. Reads only; no expansion and
    /// no page clone per frame. In Editing it adds the edit chrome (row, column and section
    /// controls, drag handles) and applies the collected actions after the loop.
    pub(crate) fn draw_dashboard_page(
        &mut self,
        ui: &mut egui::Ui,
        positional: bool,
        accent: Color32,
    ) {
        use crate::pages::view::ResolvedRow;
        let view = Arc::clone(&self.page_view);
        let editing = self.page_editor.is_editing();
        if let Some(w) = &self.page_save_warning {
            ui.colored_label(ui.visuals().warn_fg_color, w.as_str());
        }
        let mut ops: Vec<PageEditOp> = Vec::new();
        let gap = self.app.theme.density.card_gap();
        for (ri, row) in view.rows.iter().enumerate() {
            let Some(row_id) = view.row_ids.get(ri) else {
                continue;
            };
            if editing {
                self.draw_edit_row(ui, row_id, row, positional, accent, &mut ops);
                ui.add_space(gap);
                continue;
            }
            match row {
                ResolvedRow::Title(text) => {
                    ui.label(RichText::new(text.as_str()).strong().color(accent));
                    ui.add_space(gap);
                }
                ResolvedRow::Tiles(cols) => {
                    if cols.is_empty() {
                        continue;
                    }
                    self.draw_tiles_row(ui, cols, positional, accent, &mut ops);
                    ui.add_space(gap);
                }
            }
        }
        if editing && view.rows.is_empty() {
            ui.label(RichText::new("This page has no rows. Use Add Row or Add Title.").weak());
        }
        self.apply_page_edit_ops(ops);
    }

    pub(crate) fn draw_page_tile(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        positional: bool,
        accent: Color32,
    ) {
        use crate::pages::view::PageFaceView;
        // Buttons inside a tile (View Details, Inspect, Throttle) navigate or act. While the
        // page is in Editing they are disabled, so nothing bypasses ConfirmLeave.
        let enabled = !self.page_editor.is_editing();
        match &tile.view {
            Some(PageFaceView::VfdStrip(meters)) => {
                self.draw_vfd_strip_tile(ui, tile, meters, positional, accent);
                return;
            }
            Some(PageFaceView::Overview(topic)) => {
                let topic = *topic;
                ui.add_enabled_ui(enabled, |ui| {
                    self.draw_overview_card(ui, topic, accent);
                });
                return;
            }
            Some(PageFaceView::TopProcesses) => {
                ui.add_enabled_ui(enabled, |ui| self.draw_top_processes_card(ui, accent));
                return;
            }
            Some(PageFaceView::Gauge(_) | PageFaceView::GaugeGrid { .. }) | None => {}
        }
        let mut inner_min: Option<egui::Pos2> = None;
        let card = hig_card(ui, |ui| {
            inner_min = Some(ui.max_rect().min);
            ui.set_min_width(ui.available_width());
            if tile.show_title {
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        hig_card_header(ui, tile.title.as_str(), &tile.subtitle, accent);
                    });
                });
            }
            if let Some(PageFaceView::Gauge(g)) = &tile.view {
                if tile.all_sensors_missing() {
                    ui.label(RichText::new("Missing sensor").weak());
                    return;
                }
                self.draw_gauge_face(ui, tile, g, accent);
                return;
            }
            if let Some(PageFaceView::GaugeGrid {
                columns,
                from,
                maxima,
            }) = &tile.view
            {
                if tile.all_sensors_missing() {
                    ui.label(RichText::new("Missing sensor").weak());
                    return;
                }
                self.draw_gauge_grid(ui, tile, usize::from(*columns), *from, maxima, accent);
                return;
            }
            match &tile.legacy {
                // Every binding matched nothing: say so instead of letting the face drawer fall
                // back to CPU data.
                Some(_) if tile.all_sensors_missing() => {
                    ui.label(RichText::new("Missing sensor").weak());
                }
                Some(lt) => {
                    self.draw_tile_face_body(
                        ui,
                        lt,
                        lt.face,
                        &tile.members,
                        positional,
                        accent,
                        false,
                    );
                }
                None => {
                    ui.label(RichText::new("Display style not available").weak());
                }
            }
        });
        if self.screenshot_out.is_some()
            && !self.layout_probe.contains("card_padding")
            && let Some(m) = inner_min
        {
            let outer = card.response.rect;
            self.layout_probe.push_str(&format!(
                " first_card=`{}` card_padding_px=[left {:.0}, top {:.0}]",
                tile.title,
                m.x - outer.min.x,
                m.y - outer.min.y
            ));
        }
    }

    /// `gauge` face: one value as a ring. The maximum is the Total binding's value when it
    /// has one, else the range maximum. The color is the sensor color, or the level color
    /// (high is good) when `levelColors` is set. With caption `hostSummary` the plain-language
    /// host summary draws beside the ring (the Dashboard health card).
    pub(crate) fn draw_gauge_face(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        g: &crate::pages::view::GaugeView,
        accent: Color32,
    ) {
        let Some((sp, label)) = tile.members.first() else {
            ui.label(RichText::new("No sensor").weak());
            return;
        };
        let value = if g.health {
            Some(self.health_report().overall_score)
        } else {
            sp.resolve_metric(&self.snapshot)
                .and_then(|m| measured_opt(&m))
        };
        let max = g
            .total
            .as_ref()
            .and_then(|t| t.resolve_metric(&self.snapshot))
            .and_then(|m| measured_opt(&m))
            .filter(|m| *m > g.from)
            .unwrap_or(g.to);
        let frac = value.map(|v| ((v - g.from) / (max - g.from)).clamp(0.0, 1.0));
        let color = if g.level_colors {
            frac.map_or_else(
                || ui.visuals().weak_text_color(),
                |f| health_level_hig_color(ui, HealthScoring::level_for_score(f * 100.0)),
            )
        } else {
            g.color
                .map_or(accent, |[r, gr, b]| Color32::from_rgb(r, gr, b))
        };
        let text = value.map_or_else(|| "n/a".to_string(), |v| format!("{v:.0}"));
        ui.horizontal(|ui| {
            draw_gauge_ring(ui, frac, &text, label.as_str(), color);
            if g.host_summary {
                ui.add_space(SPACE_MD);
                self.draw_host_summary(ui);
            }
        });
    }

    /// `grid` with nested `gauge`: one ring per member, `columns` wide, each against its own
    /// maximum (resolved once in `maxima`).
    pub(crate) fn draw_gauge_grid(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        columns: usize,
        from: f64,
        maxima: &[f64],
        accent: Color32,
    ) {
        let cols = columns.clamp(1, 6);
        egui::Grid::new(("page_gauge_grid", tile.id.as_str()))
            .num_columns(cols)
            .spacing([self.app.theme.density.card_gap(); 2])
            .show(ui, |ui| {
                for (idx, ((sp, label), max)) in tile.members.iter().zip(maxima).enumerate() {
                    let value = sp
                        .resolve_metric(&self.snapshot)
                        .and_then(|m| measured_opt(&m));
                    let span = (*max - from).max(1e-9);
                    let frac = value.map(|v| ((v - from) / span).clamp(0.0, 1.0));
                    let text = value.map_or_else(|| "n/a".to_string(), |v| format!("{v:.0}"));
                    draw_gauge_ring(ui, frac, &text, label.as_str(), accent);
                    if (idx + 1).is_multiple_of(cols) {
                        ui.end_row();
                    }
                }
            });
    }

    /// `vfdRow` face with layout `strip`: the members side by side with no card (the meter
    /// strip that used to sit above every Dashboard). Uses the app's smoothed meter level
    /// for the sensors it keeps one for.
    pub(crate) fn draw_vfd_strip_tile(
        &mut self,
        ui: &mut egui::Ui,
        tile: &crate::pages::view::ResolvedTile,
        meters: &[crate::pages::view::StripMeter],
        positional: bool,
        accent: Color32,
    ) {
        use crate::pages::view::MeterKind;
        if tile.members.is_empty() {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Missing sensor").weak());
            });
            return;
        }
        let n = tile
            .members
            .len()
            .min(crate::pages::store::MAX_COLUMNS_PER_ROW);
        // Wrap to more lines when the meters cannot each keep a readable width.
        let per_row = crate::desktop_views::vfd_strip_per_row(
            ui.available_width(),
            n,
            ui.spacing().item_spacing.x,
            170.0,
        );
        let items: Vec<_> = tile.members.iter().zip(meters).take(n).collect();
        for chunk in items.chunks(per_row) {
            ui.columns(per_row, |cols| {
                for (((sp, label), meter), col_ui) in chunk.iter().copied().zip(cols.iter_mut()) {
                    let metric = sp.resolve_metric(&self.snapshot);
                    let text = metric.map_or_else(
                        || "Unavailable".to_string(),
                        |m| format_metric_with_unit(&m, meter.unit),
                    );
                    let level = match meter.kind {
                        MeterKind::Cpu => self.app.cpu_meter.displayed_level,
                        MeterKind::Memory => self.app.mem_meter.displayed_level,
                        MeterKind::Gpu => self.app.gpu_meter.displayed_level,
                        MeterKind::Other => metric
                            .and_then(|m| measured_opt(&m))
                            .map_or(0.0, |v| (v / 100.0).clamp(0.0, 1.0)),
                    };
                    let color = meter
                        .color
                        .map_or(accent, |[r, g, b]| Color32::from_rgb(r, g, b));
                    draw_single_vfd_bar(
                        col_ui,
                        label.as_str(),
                        &text,
                        level,
                        positional,
                        color,
                        &self.app.theme,
                    );
                }
            });
        }
    }

    pub(crate) fn sensor_accent(
        &self,
        tile: &DashboardTile,
        sp: &SensorPath,
        idx: usize,
        default_accent: Color32,
    ) -> Color32 {
        let key = sp.as_path_string();
        if let Some(&[r, g, b]) = tile.config.sensor_colors.get(key.as_str()) {
            return Color32::from_rgb(r, g, b);
        }
        const PALETTE: [[u8; 3]; 6] = [
            [10, 132, 255],
            [48, 209, 88],
            [255, 214, 10],
            [191, 90, 242],
            [255, 159, 10],
            [255, 69, 58],
        ];
        if idx == 0 {
            default_accent
        } else {
            let [r, g, b] = PALETTE[idx % PALETTE.len()];
            Color32::from_rgb(r, g, b)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_tile_face_body(
        &mut self,
        ui: &mut egui::Ui,
        tile: &DashboardTile,
        face: FaceKind,
        expanded: &[(SensorPath, CompactString)],
        positional: bool,
        accent: Color32,
        compact: bool,
    ) {
        let hw = self.platform_cache.hardware.as_deref();
        match face {
            FaceKind::VfdSegmentedMeter => {
                let items = if expanded.is_empty() {
                    vec![(
                        SensorPath::new("cpu", "total", "utilization"),
                        tile.title.clone(),
                    )]
                } else {
                    expanded.iter().take(4).cloned().collect()
                };
                for (i, (sp, lbl)) in items.iter().enumerate() {
                    let col = self.sensor_accent(tile, sp, i, accent);
                    let val = sp.resolve_value_with_hw(&self.snapshot, hw);
                    let lvl = val
                        .as_ref()
                        .and_then(|v| v.normalized_fraction(100.0))
                        .unwrap_or(0.0);
                    let unit = crate::pages::view::sensor_unit(sp);
                    let text = val
                        .map(|v| format_sensor_value(&v, unit))
                        .unwrap_or_else(|| "Unavailable".to_string());
                    let title = if items.len() == 1 {
                        tile.title.as_str()
                    } else {
                        lbl.as_str()
                    };
                    draw_single_vfd_bar(ui, title, &text, lvl, positional, col, &self.app.theme);
                }
            }
            FaceKind::CompressedHistoryGraph => {
                let mut series_owned: Vec<(String, Color32, &CompressedHistoryGraph)> = Vec::new();
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    let key = sp.as_path_string();
                    if let Some(entry) = self.sensor_histories.get(key.as_str()) {
                        let col = self.sensor_accent(tile, sp, i, accent);
                        let name = if expanded.len() == 1 {
                            tile.title.to_string()
                        } else {
                            lbl.to_string()
                        };
                        series_owned.push((name, col, &entry.graph));
                    }
                }
                if series_owned.is_empty() {
                    let fallback = self
                        .tile_histories
                        .get(&tile.id)
                        .map_or(&self.app.cpu_history, |e| &e.graph);
                    series_owned.push((tile.title.to_string(), accent, fallback));
                }
                let series_refs: Vec<(&str, Color32, &CompressedHistoryGraph)> = series_owned
                    .iter()
                    .map(|(n, c, g)| (n.as_str(), *c, *g))
                    .collect();
                let unit = expanded
                    .first()
                    .map_or("%", |(sp, _)| crate::pages::view::chart_unit(sp));
                let fill_alpha = (tile.config.fill_opacity.clamp(0.0, 1.0) * 255.0) as u8;
                draw_multi_series_history_canvas(
                    ui,
                    if compact { "" } else { tile.title.as_str() },
                    &series_refs,
                    accent,
                    if compact { 64.0 } else { 115.0 },
                    tile.config.show_legend && !compact,
                    fill_alpha,
                    tile.config.grid_lines,
                    self.app.theme.smooth_graph_curves && tile.config.smooth,
                    self.app.theme.visual_bloom,
                    self.app.theme.visual_bloom_level,
                    tile.config.range_auto_y,
                    tile.config.range_from,
                    tile.config.range_to,
                    unit,
                );
            }
            FaceKind::BarChart => {
                let h = if compact { 68.0 } else { 115.0 };
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(120.0), h),
                    egui::Sense::hover(),
                );
                let painter = ui.painter_at(rect);
                painter.rect_filled(
                    rect,
                    CornerRadius::same(4),
                    crate::desktop_views::chart_bar_canvas_bg(ui),
                );
                if tile.config.grid_lines {
                    for g in 1..4 {
                        let y = rect.min.y + rect.height() * (g as f32 * 0.25);
                        painter.line_segment(
                            [
                                egui::Pos2::new(rect.min.x, y),
                                egui::Pos2::new(rect.max.x, y),
                            ],
                            Stroke::new(1.0, crate::desktop_views::chart_bar_grid(ui)),
                        );
                    }
                }
                let n = expanded.len().max(1);
                let slot_w = rect.width() / (n as f32);
                let bar_w = (slot_w * 0.68).max(4.0);
                let mut legend = Vec::new();
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    let col = self.sensor_accent(tile, sp, i, accent);
                    let val_opt = sp.resolve_value_with_hw(&self.snapshot, hw);
                    let frac = val_opt
                        .as_ref()
                        .and_then(|v| {
                            v.normalized_fraction(if tile.config.range_auto_y {
                                100.0
                            } else {
                                tile.config.range_to.max(1.0)
                            })
                        })
                        .unwrap_or(0.0) as f32;
                    let bh = (rect.height() - 16.0) * frac.clamp(0.0, 1.0);
                    let x0 = rect.min.x + (i as f32) * slot_w + (slot_w - bar_w) * 0.5;
                    let bar_r = Rect::from_min_size(
                        egui::Pos2::new(x0, rect.max.y - 4.0 - bh),
                        Vec2::new(bar_w, bh.max(2.0)),
                    );
                    painter.rect_filled(bar_r, CornerRadius::same(2), col);
                    legend.push((
                        lbl.clone(),
                        col,
                        val_opt
                            .map(|v| format_sensor_value(&v, crate::pages::view::sensor_unit(sp)))
                            .unwrap_or_else(|| "n/a".into()),
                    ));
                }
                if tile.config.show_legend && !compact {
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, col, val) in legend.iter().take(8) {
                            draw_legend_item(
                                ui,
                                *col,
                                &format!("{lbl}: {val}"),
                                FontId::proportional(TEXT_BODY),
                            );
                        }
                    });
                }
            }
            FaceKind::PieChart => {
                let sz = Vec2::new(
                    ui.available_width().max(120.0),
                    if compact { 82.0 } else { 128.0 },
                );
                let (rect, _) = ui.allocate_exact_size(sz, egui::Sense::hover());
                let painter = ui.painter_at(rect);
                let center = rect.center();
                let radius = (rect.width().min(rect.height()) * 0.42).max(20.0);
                let start_rad = tile.config.pie_start_angle.to_radians();
                let end_rad = tile.config.pie_end_angle.to_radians();
                let total_sweep = (end_rad - start_rad).abs().max(0.2);

                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(10.0, Color32::from_rgba_unmultiplied(120, 140, 160, 38)),
                );

                let denom = tile
                    .config
                    .total_sensors
                    .first()
                    .and_then(|ts| ts.resolve_metric(&self.snapshot))
                    .and_then(|m| match m.reading {
                        MetricReading::Measured { value, .. } if value > 0.0 => Some(value),
                        _ => None,
                    })
                    .unwrap_or(100.0);

                let mut cur_angle = start_rad;
                let mut total_val = 0.0_f64;
                let mut legend = Vec::new();
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    let col = self.sensor_accent(tile, sp, i, accent);
                    let v = match sp.resolve_metric(&self.snapshot).map(|m| m.reading) {
                        Some(MetricReading::Measured { value, .. }) if value.is_finite() => {
                            value.max(0.0)
                        }
                        _ => 0.0,
                    };
                    total_val += v;
                    let slice_frac = (v / denom).clamp(0.0, 1.0) as f32;
                    let sweep =
                        (slice_frac * total_sweep).min((start_rad + total_sweep) - cur_angle);
                    if sweep > 0.02 {
                        let steps = ((sweep * 24.0).ceil() as usize).max(2);
                        let mut pts = Vec::with_capacity(steps + 1);
                        for k in 0..=steps {
                            let a = cur_angle + sweep * (k as f32 / steps as f32);
                            pts.push(egui::Pos2::new(
                                center.x + a.cos() * radius,
                                center.y + a.sin() * radius,
                            ));
                        }
                        painter.add(egui::Shape::line(pts, Stroke::new(10.0, col)));
                        cur_angle += sweep;
                    }
                    legend.push((lbl.clone(), col, v));
                }
                let center_font = if self.app.theme.effective_instrument_style()
                    == nexus_core::InstrumentStyle::RetroVfd
                {
                    FontId::new(TEXT_SECTION, FontFamily::Name("led".into()))
                } else {
                    FontId::monospace(TEXT_SECTION)
                };
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    format!("{total_val:.0}%"),
                    center_font,
                    accent,
                );
                if tile.config.show_legend && !compact {
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, col, v) in legend.iter().take(6) {
                            ui.colored_label(*col, format!("* {lbl}: {v:.1}"));
                        }
                    });
                }
            }
            FaceKind::ColorGrid => {
                let cols = usize::from(tile.config.grid_columns.clamp(2, 8));
                egui::Grid::new(format!("color_grid_{}", tile.id))
                    .num_columns(cols)
                    .spacing([6.0, 6.0])
                    .show(ui, |ui| {
                        for (idx, (sp, lbl)) in expanded.iter().enumerate() {
                            let val = sp.resolve_value_with_hw(&self.snapshot, hw);
                            let frac = val
                                .as_ref()
                                .and_then(|v| v.normalized_fraction(100.0))
                                .unwrap_or(0.0) as f32;
                            let base_col = self.sensor_accent(tile, sp, idx, accent);
                            let fill = Color32::from_rgba_unmultiplied(
                                base_col.r(),
                                base_col.g(),
                                base_col.b(),
                                (35.0 + frac * 185.0).clamp(35.0, 220.0) as u8,
                            );
                            egui::Frame::new()
                                .fill(fill)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(4.0)
                                .show(ui, |ui| {
                                    ui.label(RichText::new(lbl.as_str()).small().strong());
                                    ui.label(
                                        RichText::new(
                                            val.map(|v| v.format_display("%"))
                                                .unwrap_or_else(|| "n/a".into()),
                                        )
                                        .small(),
                                    );
                                });
                            if (idx + 1).is_multiple_of(cols) {
                                ui.end_row();
                            }
                        }
                    });
            }
            FaceKind::FaceGrid => {
                let nested = if tile.config.nested_face.properties().allows_in_face_grid {
                    tile.config.nested_face
                } else {
                    FaceKind::VfdSegmentedMeter
                };
                let cols = usize::from(tile.config.grid_columns.clamp(1, 6));
                egui::Grid::new(format!("face_grid_{}", tile.id))
                    .num_columns(cols)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for (idx, item) in expanded.iter().enumerate() {
                            ui.group(|ui| {
                                ui.label(
                                    RichText::new(item.1.as_str())
                                        .small()
                                        .strong()
                                        .color(accent),
                                );
                                let sub = std::slice::from_ref(item);
                                self.draw_tile_face_body(
                                    ui, tile, nested, sub, positional, accent, true,
                                );
                            });
                            if (idx + 1).is_multiple_of(cols) {
                                ui.end_row();
                            }
                        }
                    });
            }
            FaceKind::ProcessorClusterGrid => {
                let sp = &self.snapshot.hardware_telemetry.soc_power;
                ui.label(format!(
                    "P-Cores ({}): {} ({}) | E-Cores ({}): {} ({}) | Package: {}",
                    self.snapshot.system.performance_core_count,
                    sp.p_cluster_active_residency_percent
                        .format_with_unit(1, "%"),
                    sp.p_cluster_mhz.format_with_unit(0, "MHz"),
                    self.snapshot.system.efficiency_core_count,
                    sp.e_cluster_active_residency_percent
                        .format_with_unit(1, "%"),
                    sp.e_cluster_mhz.format_with_unit(0, "MHz"),
                    sp.package_watts.format_with_unit(1, "W"),
                ));
            }
            FaceKind::DiskOceanMetaballs => {
                let _ =
                    self.embed_disk_shader_with_mode(ui, Vec2::new(ui.available_width(), 145.0), 1);
            }
            FaceKind::DiskDefragBlocks => {
                let _ =
                    self.embed_disk_shader_with_mode(ui, Vec2::new(ui.available_width(), 145.0), 2);
            }
            FaceKind::VectorTunnelTempest => {
                let sz = Vec2::new(ui.available_width(), 145.0);
                embed_wgsl_pass(
                    ui,
                    self.target_format,
                    sz,
                    ShaderPassKind::VectorTunnel {
                        time_sec: self.start_instant.elapsed().as_secs_f32(),
                        viewport: [sz.x.max(1.0), sz.y.max(1.0)],
                        edr_headroom: self.edr_headroom,
                    },
                );
            }
            FaceKind::KpiTextReadout => {
                let sp = expanded
                    .first()
                    .map(|(s, _)| s.clone())
                    .unwrap_or_else(|| SensorPath::new("soc", "package", "watts"));
                let unit = crate::pages::view::sensor_unit(&sp);
                let display = sp
                    .resolve_value_with_hw(&self.snapshot, hw)
                    .map(|v| format_sensor_value(&v, unit))
                    .unwrap_or_else(|| "Unavailable".to_string());
                let kpi_size = if compact { TEXT_SECTION } else { TEXT_TITLE };
                let kpi_font = if self.app.theme.effective_instrument_style()
                    == nexus_core::InstrumentStyle::RetroVfd
                {
                    FontId::new(kpi_size, FontFamily::Name("led".into()))
                } else {
                    crate::theme::spacing::font_semibold(kpi_size)
                };
                ui.label(RichText::new(display).font(kpi_font).color(accent));
            }
            FaceKind::HorizontalCompositionBar => {
                for (i, (sp, lbl)) in expanded.iter().enumerate() {
                    if let Some(val) = sp.resolve_value_with_hw(&self.snapshot, hw) {
                        let col = self.sensor_accent(tile, sp, i, accent);
                        let frac = val.normalized_fraction(100.0).unwrap_or(0.0) as f32;
                        let txt = val.format_display("%");
                        ui.horizontal(|ui| {
                            ui.label(format!("{lbl}: {txt}"));
                        });
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width().max(80.0), 8.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(2),
                            Color32::from_rgb(12, 16, 22),
                        );
                        ui.painter().rect_filled(
                            Rect::from_min_size(r.min, Vec2::new(r.width() * frac, 8.0)),
                            CornerRadius::same(2),
                            col,
                        );
                    }
                }
            }
            FaceKind::ProcessTable => {
                let rows = self.app.process_table.build_rows(&self.snapshot);
                egui::Grid::new(format!("tile_proc_{}", tile.id))
                    .num_columns(4)
                    .striped(true)
                    .spacing([10.0, 0.0])
                    .min_row_height(self.app.theme.density.row_height())
                    .show(ui, |ui| {
                        ui.label(RichText::new("PID").small().strong().color(accent));
                        ui.label(RichText::new("Name").small().strong().color(accent));
                        ui.label(RichText::new("CPU %").small().strong().color(accent));
                        ui.label(RichText::new("Mem").small().strong().color(accent));
                        ui.end_row();
                        for r in rows.iter().take(6) {
                            ui.label(r.snapshot.key.pid.to_string());
                            ui.label(r.snapshot.name.as_str());
                            ui.label(r.snapshot.cpu_percent.format_with_unit(1, "%"));
                            ui.label(format!(
                                "{:.1} MiB",
                                metric_mib(&r.snapshot.phys_footprint_bytes)
                            ));
                            ui.end_row();
                        }
                    });
            }
            FaceKind::ApplicationsTable => {
                self.platform_cache.poll_async_workers();
                if self.platform_cache.installed_apps.is_empty()
                    && !self.platform_cache.apps_loading
                {
                    self.platform_cache.trigger_apps_refresh();
                }
                if self.platform_cache.installed_apps.is_empty() {
                    ui.label("Scanning installed applications...");
                } else {
                    egui::Grid::new(format!("tile_apps_{}", tile.id))
                        .num_columns(5)
                        .striped(true)
                        .spacing([10.0, 0.0])
                        .min_row_height(self.app.theme.density.row_height())
                        .show(ui, |ui| {
                            ui.label(RichText::new("App").small().strong().color(accent));
                            ui.label(RichText::new("Version").small().strong().color(accent));
                            ui.label(RichText::new("CPU %").small().strong().color(accent));
                            ui.label(RichText::new("Mem").small().strong().color(accent));
                            ui.label(RichText::new("Size").small().strong().color(accent));
                            ui.end_row();
                            for app in self.platform_cache.installed_apps.iter().take(6) {
                                let usage = self.platform_cache.app_live_usage.get(&app.path);
                                let cpu_pct = usage.map_or(0.0, |u| u.cpu_percent);
                                let mem_b = usage.map_or(0, |u| u.memory_bytes);
                                ui.label(app.name.as_str());
                                ui.label(app.version.as_str());
                                ui.label(format!("{cpu_pct:.1}%"));
                                ui.label(format_bytes(mem_b));
                                ui.label(
                                    app.size_bytes
                                        .map(format_bytes)
                                        .unwrap_or_else(|| "...".into()),
                                );
                                ui.end_row();
                            }
                        });
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Unified Declarative DashboardBlueprint (replaces InstrumentConsole/BentoStudio)
// ---------------------------------------------------------------------------

const BP_GAP: f32 = 10.0;
const BP_PAD: f32 = 12.0;
const BP_UNAVAILABLE: &str = "Unavailable";
const BP_GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Hero slot layout selected purely by `spec.manifest.dashboard_archetype`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeroLayout {
    /// Wide horizontal Health hero banner with compact gauge bar on the right.
    WideBanner,
    /// Split Health gauge hero alongside quick vital summary.
    SplitGauge,
    /// Prominent circular gauge bank (`AnalogDial` / `ArcRing`).
    GaugeCenterpiece,
}

/// Visual body style inside each of the 4 Dashboard KPI cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KpiVisual {
    /// Existing Tier-1 / default sparkline on CPU/Memory, meter on Power/Disk.
    SparkOrMeter,
    /// Glossy rounded linear meter on all 4 KPI cards (`Windows7` Aero).
    GlossMeter,
    /// Glass-domed circular analog dial paired with readout and glossy meter (`WindowsVista`).
    AnalogDialAndMeter,
    /// Pure typographic Swiss KPIs with bold tabular numerals (`Minimalist`).
    PureTypography,
    /// Silk-screened uppercase VFD counter with segmented emerald/amber bar meter (`Retro`).
    VfdReadout,
    /// Bold console tile numeral with thick rounded Steam Blue progress bar (`SteamOs`).
    ConsoleTileBar,
    /// Concentric segmented arc-reactor radial ring KPI (`Jarvis`).
    ArcRingHero,
    /// Cel-shaded cyber-anime KPI card with slanted segmented bar (`Anime`).
    CyberDeckBar,
}

/// Pure declarative slot blueprint for the unified Dashboard view.
/// Derived strictly from [`DashboardArchetype`] with zero `match spec.style` branches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DashboardBlueprint {
    pub archetype: DashboardArchetype,
    pub hero_layout: HeroLayout,
    pub chart_split: [f32; 2],
    pub kpi_card_height: f32,
    pub chart_card_height: f32,
    pub gauge_size: f32,
    pub memory_bar_height: f32,
    pub card_gap: f32,
}

impl DashboardBlueprint {
    pub const fn for_archetype(archetype: DashboardArchetype) -> Self {
        match archetype {
            DashboardArchetype::StudioGrid | DashboardArchetype::BreezeWorkbench => Self {
                archetype,
                hero_layout: HeroLayout::WideBanner,
                chart_split: [0.65, 0.35],
                kpi_card_height: 112.0,
                chart_card_height: 262.0,
                gauge_size: 108.0,
                memory_bar_height: 18.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::WashiCalm => Self {
                archetype,
                hero_layout: HeroLayout::SplitGauge,
                chart_split: [0.62, 0.38],
                kpi_card_height: 108.0,
                chart_card_height: 222.0,
                gauge_size: 112.0,
                memory_bar_height: 16.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::FluentTiles => Self {
                archetype,
                hero_layout: HeroLayout::SplitGauge,
                chart_split: [0.62, 0.38],
                kpi_card_height: 114.0,
                chart_card_height: 260.0,
                gauge_size: 112.0,
                memory_bar_height: 16.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::AeroGadgets => Self {
                archetype,
                hero_layout: HeroLayout::GaugeCenterpiece,
                chart_split: [0.58, 0.42],
                kpi_card_height: 122.0,
                chart_card_height: 262.0,
                gauge_size: 120.0,
                memory_bar_height: 16.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::BrassGaugePanel => Self {
                archetype,
                hero_layout: HeroLayout::GaugeCenterpiece,
                chart_split: [0.58, 0.42],
                kpi_card_height: 120.0,
                chart_card_height: 224.0,
                gauge_size: 112.0,
                memory_bar_height: 18.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::VfdDeck => Self {
                archetype,
                hero_layout: HeroLayout::SplitGauge,
                chart_split: [0.62, 0.38],
                kpi_card_height: 126.0,
                chart_card_height: 248.0,
                gauge_size: 108.0,
                memory_bar_height: 18.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::CyberDeck => Self {
                archetype,
                hero_layout: HeroLayout::SplitGauge,
                chart_split: [0.63, 0.37],
                kpi_card_height: 108.0,
                chart_card_height: 222.0,
                gauge_size: 108.0,
                memory_bar_height: 18.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::ConsoleHub => Self {
                archetype,
                hero_layout: HeroLayout::WideBanner,
                chart_split: [0.60, 0.40],
                kpi_card_height: 130.0,
                chart_card_height: 250.0,
                gauge_size: 112.0,
                memory_bar_height: 20.0,
                card_gap: 12.0,
            },
            DashboardArchetype::ArcCommand => Self {
                archetype,
                hero_layout: HeroLayout::GaugeCenterpiece,
                chart_split: [0.60, 0.40],
                kpi_card_height: 128.0,
                chart_card_height: 258.0,
                gauge_size: 124.0,
                memory_bar_height: 18.0,
                card_gap: BP_GAP,
            },
            DashboardArchetype::SwissEditorial => Self {
                archetype,
                hero_layout: HeroLayout::WideBanner,
                chart_split: [0.60, 0.40],
                kpi_card_height: 104.0,
                chart_card_height: 256.0,
                gauge_size: 100.0,
                memory_bar_height: 14.0,
                card_gap: 0.0,
            },
        }
    }

    pub const fn kpi_visual(&self, primary_gauge: GaugeMetaphor) -> KpiVisual {
        match (self.archetype, primary_gauge) {
            (
                DashboardArchetype::AeroGadgets | DashboardArchetype::BrassGaugePanel,
                GaugeMetaphor::AnalogDial,
            ) => KpiVisual::AnalogDialAndMeter,
            (DashboardArchetype::AeroGadgets, GaugeMetaphor::GlossBar) => KpiVisual::GlossMeter,
            (DashboardArchetype::SwissEditorial, _) => KpiVisual::PureTypography,
            (DashboardArchetype::VfdDeck, GaugeMetaphor::SegmentedVfd) => KpiVisual::VfdReadout,
            (DashboardArchetype::ConsoleHub, _) => KpiVisual::ConsoleTileBar,
            (DashboardArchetype::ArcCommand, GaugeMetaphor::ArcRing) => KpiVisual::ArcRingHero,
            (DashboardArchetype::CyberDeck, _) => KpiVisual::CyberDeckBar,
            _ => KpiVisual::SparkOrMeter,
        }
    }
}

/// Borrowed view model rendered identically by every style's [`DashboardBlueprint`].
pub(crate) struct DashInputs<'a> {
    pub snap: &'a SystemSnapshot,
    pub cpu_history: &'a CompressedHistoryGraph,
    pub mem_history: &'a CompressedHistoryGraph,
    pub spec: &'static StyleSpec,
    pub tokens: &'a ResolvedStyleTokens,
    pub instrument: InstrumentStyle,
    #[allow(dead_code)]
    pub instrument_override: InstrumentStyleOverride,
    pub reduced_motion: bool,
    pub accent: Color32,
    pub top_cpu: &'a [usize],
    pub volume: Option<(f64, f64)>,
    pub on_battery: bool,
    pub npu_label: &'static str,
    pub health_score: Option<f64>,
    pub health_level: Option<HealthLevel>,
    pub host_summary: &'a str,
}

/// Single user intent returned by [`draw_dashboard_blueprint_body`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DashAction {
    Open(SummaryTileTarget),
    JumpToProcess(ProcessKey),
    OpenProcesses,
    #[allow(dead_code)]
    SetInstrument(InstrumentStyleOverride),
}

fn bp_measured(m: &Metric<f64>) -> Option<f64> {
    match m.reading {
        MetricReading::Measured { value, .. } if value.is_finite() => Some(value),
        _ => None,
    }
}

fn bp_gb(bytes: f64) -> String {
    format_slashed_zero_telemetry(&format!("{:.1} GB", (bytes / BP_GIB).max(0.0)))
}

fn bp_rate(bytes_per_sec: Option<f64>) -> String {
    bytes_per_sec.map_or_else(
        || BP_UNAVAILABLE.to_owned(),
        |b| format_slashed_zero_telemetry(&format!("{}/s", format_bytes(b.max(0.0) as u64))),
    )
}

fn bp_tone(v: Option<f64>, warn: f64, crit: f64) -> StatusTone {
    match v {
        None => StatusTone::Neutral,
        Some(x) if x >= crit => StatusTone::Critical,
        Some(x) if x >= warn => StatusTone::Warning,
        Some(_) => StatusTone::Healthy,
    }
}

fn bp_dot_color(ui: &egui::Ui, tokens: &ResolvedStyleTokens, tone: StatusTone) -> Color32 {
    match tone {
        StatusTone::Healthy => hig_green(ui),
        StatusTone::Warning => hig_amber(ui),
        StatusTone::Critical => hig_red(ui),
        StatusTone::Info | StatusTone::Accent => tokens.accent,
        StatusTone::Neutral => tokens.text_muted,
    }
}

fn bp_alloc_row(ui: &mut egui::Ui, h: f32) -> Rect {
    let w = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h.max(24.0)), Sense::hover());
    rect
}

fn bp_split_h_gap(rect: Rect, weights: &[f32], gap: f32) -> Vec<Rect> {
    if weights.is_empty() || rect.width() <= 0.0 {
        return Vec::new();
    }
    let total_gap = gap * (weights.len().saturating_sub(1) as f32);
    let usable = (rect.width() - total_gap).max(weights.len() as f32);
    let wsum: f32 = weights.iter().copied().sum::<f32>().max(0.001);
    let mut out = Vec::with_capacity(weights.len());
    let mut x = rect.min.x;
    for (i, w) in weights.iter().enumerate() {
        let cw = if i + 1 == weights.len() {
            (rect.max.x - x).max(1.0)
        } else {
            (usable * (w / wsum)).max(1.0)
        };
        out.push(Rect::from_min_size(
            Pos2::new(x, rect.min.y),
            Vec2::new(cw, rect.height()),
        ));
        x += cw + gap;
    }
    out
}

fn bp_card_at(
    ui: &mut egui::Ui,
    rect: Rect,
    inp: &DashInputs<'_>,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let hovered = ui.rect_contains_pointer(rect);
    let sp = SurfacePainter::new(inp.spec, inp.tokens);
    ui.painter().extend(sp.card_shapes(rect, hovered, false));
    let inner = rect.shrink(BP_PAD);
    if inner.width() > 2.0 && inner.height() > 2.0 {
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

fn bp_draw_mini_spark(
    painter: &egui::Painter,
    rect: Rect,
    graph: &CompressedHistoryGraph,
    color: Color32,
) {
    if rect.width() < 8.0 || rect.height() < 6.0 {
        return;
    }
    let samples: Vec<f64> = graph
        .samples
        .iter()
        .rev()
        .take(48)
        .filter_map(|s| s.value)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if samples.len() < 2 {
        let y = rect.center().y;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 60),
            ),
        );
        return;
    }
    let max_v = samples.iter().copied().fold(1.0_f64, f64::max).max(1.0);
    let n = (samples.len() - 1) as f32;
    let pts: Vec<Pos2> = samples
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let frac = (v / max_v).clamp(0.0, 1.0) as f32;
            Pos2::new(
                rect.left() + (i as f32 / n) * rect.width(),
                rect.bottom() - 2.0 - frac * (rect.height() - 4.0).max(2.0),
            )
        })
        .collect();
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36);
    for w in pts.windows(2) {
        let quad = vec![
            w[0],
            w[1],
            Pos2::new(w[1].x, rect.bottom()),
            Pos2::new(w[0].x, rect.bottom()),
        ];
        painter.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
    }
    painter.add(Shape::line(pts, Stroke::new(1.75, color)));
}

fn bp_step_kpi(ui: &egui::Ui, inp: &DashInputs<'_>, slot: &str, value: Option<f64>) -> Option<f32> {
    let target = value? as f32;
    let base = egui::Id::unique(("dash_bp_kpi_odo", slot));
    let id = salted_motion_id(
        base,
        inp.spec.style,
        view_motion_key(GuiView::Dest(Destination::Summary)),
        slot,
    );
    let dt = ui.input(|i| i.stable_dt);
    let (v, _) = step_odometer(
        ui.ctx(),
        id,
        target,
        inp.spec.manifest.motion_profile.tab_glide_omega,
        dt,
        inp.reduced_motion,
    );
    Some(v)
}

fn endpoint_pill_colors(lead_col: Color32, tokens: &ResolvedStyleTokens) -> (Color32, Color32) {
    if lead_col == tokens.pill_bg {
        (tokens.pill_bg, tokens.pill_fg)
    } else {
        let fg = crate::style::solve_text_contrast([1.0, 1.0, 1.0], &[lead_col], 4.5);
        (lead_col, fg)
    }
}

fn bp_draw_chart_canvas(ui: &mut egui::Ui, rect: Rect, inp: &DashInputs<'_>) {
    if rect.width() < 40.0 || rect.height() < 40.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    let left_pad = 40.0;
    let bottom_pad = 20.0;
    let top_pad = 8.0;
    let right_pad = 8.0;
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + left_pad, rect.top() + top_pad),
        Pos2::new(
            (rect.right() - right_pad).max(rect.left() + left_pad + 8.0),
            (rect.bottom() - bottom_pad).max(rect.top() + top_pad + 8.0),
        ),
    );
    let is_swiss = inp.spec.widgets.meter_variant == MeterVariant::HairlineProgress;
    let is_vfd = inp.spec.manifest.dashboard_archetype == DashboardArchetype::VfdDeck;
    let is_hud = inp.spec.manifest.dashboard_archetype == DashboardArchetype::ArcCommand;
    let is_cyber = inp.spec.manifest.dashboard_archetype == DashboardArchetype::CyberDeck;
    let is_washi = inp.spec.manifest.dashboard_archetype == DashboardArchetype::WashiCalm;
    let is_brass = inp.spec.manifest.dashboard_archetype == DashboardArchetype::BrassGaugePanel;
    let parchment = Color32::from_rgb(243, 232, 210);
    let espresso = Color32::from_rgb(30, 21, 16);
    if is_brass {
        // Mechanical strip-chart parchment paper backing framed by antique brass.
        painter.rect_filled(plot, CornerRadius::same(2), parchment);
        painter.rect_stroke(
            plot,
            CornerRadius::same(2),
            Stroke::new(1.5, inp.tokens.accent),
            egui::StrokeKind::Inside,
        );
    }
    let grid_col = if is_vfd {
        Color32::from_rgba_unmultiplied(
            inp.tokens.accent.r(),
            inp.tokens.accent.g(),
            inp.tokens.accent.b(),
            44,
        )
    } else if is_hud || is_cyber {
        Color32::from_rgba_unmultiplied(
            inp.tokens.accent.r(),
            inp.tokens.accent.g(),
            inp.tokens.accent.b(),
            52,
        )
    } else if is_brass {
        Color32::from_rgba_unmultiplied(110, 82, 48, 62)
    } else if is_washi {
        Color32::from_rgba_unmultiplied(216, 184, 194, 110)
    } else {
        Color32::from_rgba_unmultiplied(
            inp.tokens.border.r(),
            inp.tokens.border.g(),
            inp.tokens.border.b(),
            72,
        )
    };
    let axis_ink = if is_brass {
        // Outer axis labels sit on the dark wrought-iron card face next to the parchment plot.
        inp.tokens.text_secondary
    } else {
        inp.tokens.text_muted
    };
    for step in 0..=4 {
        let frac = step as f32 / 4.0;
        let y = plot.bottom() - frac * plot.height();
        painter.hline(plot.x_range(), y, Stroke::new(1.0, grid_col));
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{}%", step * 25),
            FontId::monospace(TEXT_CAPTION),
            axis_ink,
        );
    }
    for (idx, lbl) in ["60s", "45s", "30s", "15s", "Now"].iter().enumerate() {
        let frac = idx as f32 / 4.0;
        let x = plot.left() + frac * plot.width();
        painter.vline(x, plot.y_range(), Stroke::new(0.7, grid_col));
        let align = if idx == 0 {
            Align2::LEFT_TOP
        } else if idx == 4 {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        painter.text(
            Pos2::new(x, plot.bottom() + 4.0),
            align,
            *lbl,
            FontId::monospace(TEXT_CAPTION),
            axis_ink,
        );
    }
    if is_vfd {
        // Oscilloscope center crosshair ticks along the phosphor grid.
        let cx = plot.center().x;
        let cy = plot.center().y;
        let tick_col = Color32::from_rgba_unmultiplied(
            inp.tokens.accent.r(),
            inp.tokens.accent.g(),
            inp.tokens.accent.b(),
            96,
        );
        for k in 1..10 {
            let tx = plot.left() + (k as f32 / 10.0) * plot.width();
            painter.vline(tx, (cy - 3.0)..=(cy + 3.0), Stroke::new(0.9, tick_col));
            let ty = plot.top() + (k as f32 / 10.0) * plot.height();
            painter.hline((cx - 3.0)..=(cx + 3.0), ty, Stroke::new(0.9, tick_col));
        }
    } else if is_hud || is_cyber {
        painter.rect_stroke(
            plot,
            CornerRadius::ZERO,
            Stroke::new(if is_cyber { 1.5 } else { 0.8 }, grid_col),
            egui::StrokeKind::Inside,
        );
    }

    let lead_col = match inp.instrument {
        InstrumentStyle::RetroVfd => inp.tokens.accent,
        InstrumentStyle::Modern => {
            if is_swiss {
                inp.tokens.text_primary
            } else if is_brass {
                Color32::from_rgb(176, 36, 36)
            } else if is_hud || is_cyber || is_washi {
                inp.tokens.accent
            } else if inp.spec.surface.aero_jewel_sheen {
                inp.tokens.chrome_accent
            } else {
                inp.accent
            }
        }
    };
    let draw_series = |graph: &CompressedHistoryGraph, col: Color32, fill_alpha: u8, width: f32| {
        let vals: Vec<f64> = graph
            .samples
            .iter()
            .rev()
            .take(64)
            .filter_map(|s| s.value)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if vals.len() < 2 {
            return None;
        }
        let n = (vals.len() - 1) as f32;
        let pts: Vec<Pos2> = vals
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let frac = (v / 100.0).clamp(0.0, 1.0) as f32;
                Pos2::new(
                    plot.left() + (i as f32 / n) * plot.width(),
                    plot.bottom() - frac * plot.height(),
                )
            })
            .collect();
        if fill_alpha > 0 {
            let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), fill_alpha);
            for w in pts.windows(2) {
                painter.add(Shape::convex_polygon(
                    vec![
                        w[0],
                        w[1],
                        Pos2::new(w[1].x, plot.bottom()),
                        Pos2::new(w[0].x, plot.bottom()),
                    ],
                    fill,
                    Stroke::NONE,
                ));
            }
        }
        painter.add(Shape::line(pts.clone(), Stroke::new(width, col)));
        pts.last().copied().zip(vals.last().copied())
    };

    let live_pt = if is_swiss {
        // Pure Swiss hairline stroke: zero gradients, zero filled area polygons.
        let _ = draw_series(
            inp.mem_history,
            Color32::from_rgba_unmultiplied(
                inp.tokens.text_muted.r(),
                inp.tokens.text_muted.g(),
                inp.tokens.text_muted.b(),
                128,
            ),
            0,
            1.0,
        );
        draw_series(inp.cpu_history, lead_col, 0, 1.75)
    } else if is_vfd {
        let _ = draw_series(inp.mem_history, inp.tokens.signal_accent, 14, 1.2);
        let _ = draw_series(inp.cpu_history, lead_col, 24, 4.2);
        draw_series(inp.cpu_history, lead_col, 0, 1.9)
    } else if is_hud {
        let _ = draw_series(inp.mem_history, inp.tokens.signal_accent, 16, 1.5);
        let _ = draw_series(inp.cpu_history, lead_col, 32, 4.0);
        draw_series(inp.cpu_history, lead_col, 0, 2.0)
    } else if is_cyber {
        let acid_gold = Color32::from_rgb(255, 214, 0);
        let _ = draw_series(inp.mem_history, acid_gold, 14, 1.7);
        let _ = draw_series(inp.cpu_history, lead_col, 48, 3.8);
        draw_series(inp.cpu_history, lead_col, 0, 2.1)
    } else if is_washi {
        let _ = draw_series(inp.mem_history, inp.tokens.signal_accent, 18, 1.5);
        draw_series(inp.cpu_history, lead_col, 46, 2.2)
    } else if is_brass {
        let verdigris = Color32::from_rgb(59, 122, 105);
        let _ = draw_series(inp.mem_history, verdigris, 18, 1.6);
        draw_series(inp.cpu_history, lead_col, 24, 2.2)
    } else {
        let mem_col = hig_purple(ui);
        let _ = draw_series(inp.mem_history, mem_col, 16, 1.4);
        draw_series(inp.cpu_history, lead_col, 44, 2.2)
    };

    if let Some((pt, val)) = live_pt {
        let txt = format_slashed_zero_telemetry(&format!("{val:.0}%"));
        if is_swiss {
            painter.circle_filled(pt, 4.0, inp.tokens.signal_accent);
            painter.text(
                Pos2::new(
                    (pt.x - 10.0).clamp(plot.left() + 24.0, plot.right() - 10.0),
                    (pt.y - 12.0).max(plot.top() + 8.0),
                ),
                Align2::RIGHT_CENTER,
                txt,
                FontId::monospace(TEXT_CAPTION),
                inp.tokens.text_primary,
            );
        } else if is_brass {
            let badge_rect = Rect::from_center_size(
                Pos2::new(
                    (pt.x - 20.0).clamp(plot.left() + 26.0, plot.right() - 24.0),
                    (pt.y - 16.0).max(plot.top() + 10.0),
                ),
                Vec2::new(46.0, 18.0),
            );
            painter.circle_filled(pt, 3.8, lead_col);
            painter.rect_filled(badge_rect, CornerRadius::same(2), parchment);
            painter.rect_stroke(
                badge_rect,
                CornerRadius::same(2),
                Stroke::new(1.2, inp.tokens.accent),
                egui::StrokeKind::Inside,
            );
            painter.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                txt,
                FontId::monospace(TEXT_CAPTION),
                espresso,
            );
        } else if is_vfd || is_hud || is_cyber {
            let badge_rect = Rect::from_center_size(
                Pos2::new(
                    (pt.x - 20.0).clamp(plot.left() + 26.0, plot.right() - 24.0),
                    (pt.y - 16.0).max(plot.top() + 10.0),
                ),
                Vec2::new(46.0, 18.0),
            );
            painter.circle_filled(pt, 3.5, lead_col);
            if is_cyber {
                let pts = crate::style_painters::chamfered_rect_points(badge_rect, 4.0);
                painter.add(Shape::convex_polygon(
                    pts.clone(),
                    inp.tokens.card_fill,
                    Stroke::NONE,
                ));
                painter.add(Shape::closed_line(pts, Stroke::new(1.5, lead_col)));
            } else {
                painter.rect_filled(badge_rect, CornerRadius::ZERO, inp.tokens.card_fill);
                painter.rect_stroke(
                    badge_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, lead_col),
                    egui::StrokeKind::Inside,
                );
            }
            painter.text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                txt,
                FontId::monospace(TEXT_CAPTION),
                inp.tokens.text_primary,
            );
        } else {
            let (pill_bg, pill_fg) = endpoint_pill_colors(lead_col, inp.tokens);
            painter.circle_filled(pt, 4.0, pill_fg);
            painter.circle_stroke(pt, 4.0, Stroke::new(1.5, pill_bg));
            let pill_rect = Rect::from_center_size(
                Pos2::new(
                    (pt.x - 18.0).clamp(plot.left() + 24.0, plot.right() - 24.0),
                    (pt.y - 16.0).max(plot.top() + 10.0),
                ),
                Vec2::new(44.0, 18.0),
            );
            painter.rect_filled(pill_rect, CornerRadius::same(6), pill_bg);
            painter.text(
                pill_rect.center(),
                Align2::CENTER_CENTER,
                txt,
                FontId::monospace(TEXT_CAPTION),
                pill_fg,
            );
        }
    } else {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Collecting live samples...",
            FontId::proportional(TEXT_BODY),
            if is_brass {
                espresso
            } else {
                inp.tokens.text_muted
            },
        );
    }
}

/// Pure headless-testable renderer for the unified `DashboardBlueprint`.
pub(crate) fn draw_dashboard_blueprint_body(
    ui: &mut egui::Ui,
    inp: &DashInputs<'_>,
) -> Option<DashAction> {
    let bp = DashboardBlueprint::for_archetype(inp.spec.manifest.dashboard_archetype);
    let mut act: Option<DashAction> = None;

    egui::ScrollArea::vertical()
        .id_salt("dashboard_blueprint_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let gap = bp.card_gap;
            let kpi_vis = bp.kpi_visual(inp.spec.manifest.primary_gauge);
            let is_swiss = kpi_vis == KpiVisual::PureTypography;
            let is_vfd = kpi_vis == KpiVisual::VfdReadout;
            let is_console = kpi_vis == KpiVisual::ConsoleTileBar;
            let is_hud = kpi_vis == KpiVisual::ArcRingHero;
            let is_cyber = kpi_vis == KpiVisual::CyberDeckBar;
            let is_washi = bp.archetype == DashboardArchetype::WashiCalm;
            let is_brass = bp.archetype == DashboardArchetype::BrassGaugePanel;
            let is_gloss = inp.spec.widgets.meter_variant == MeterVariant::GlossBar && !is_brass;
            let sys = &inp.snap.system;
            let th = &inp.snap.hardware_telemetry.thermals;
            let sp = &inp.snap.hardware_telemetry.soc_power;
            let avail_w = ui.available_width().max(260.0);
            if gap <= 0.0 {
                ui.spacing_mut().item_spacing.y = 0.0;
            }

            let cpu = bp_measured(&sys.cpu_percent);
            let mem_pct = bp_measured(&sys.mem_used_percent);
            let mem_used = bp_measured(&sys.mem_used_bytes);
            let mem_tot = bp_measured(&sys.mem_total_bytes);
            let watts = bp_measured(&sp.package_watts);
            let temp = bp_measured(&th.max_die_celsius);
            let disk_pct = inp
                .volume
                .filter(|(t, _)| *t > 0.0)
                .map(|(t, a)| (((t - a) / t) * 100.0).clamp(0.0, 100.0));
            let net_down =
                sum_measured_metrics(inp.snap.networks.iter().map(|n| &n.rx_bytes_per_sec));
            let net_up =
                sum_measured_metrics(inp.snap.networks.iter().map(|n| &n.tx_bytes_per_sec));

            // 1. Health Score Hero (uses kit_primary_gauge + tabular odometer).
            let health_val = inp.health_score.filter(|v| v.is_finite());
            let health_odo = bp_step_kpi(ui, inp, "health", health_val);
            let health_tone = match inp.health_level {
                Some(HealthLevel::Excellent | HealthLevel::Good) => StatusTone::Healthy,
                Some(HealthLevel::Fair) => StatusTone::Warning,
                Some(HealthLevel::Poor | HealthLevel::Critical) => StatusTone::Critical,
                None => bp_tone(health_val, 0.0, 0.0),
            };
            let health_label = inp
                .health_level
                .map(HealthLevel::as_str)
                .unwrap_or(BP_UNAVAILABLE);
            let health_text = health_odo
                .map(|v| format_slashed_zero_telemetry(&format!("{v:.0}")))
                .unwrap_or_else(|| "—".to_string());
            let has_radial_gauge = matches!(
                inp.spec.manifest.primary_gauge,
                GaugeMetaphor::AnalogDial | GaugeMetaphor::ArcRing
            );
            let show_gauge = matches!(
                bp.hero_layout,
                HeroLayout::SplitGauge | HeroLayout::GaugeCenterpiece
            ) && has_radial_gauge;
            let hero_h = if show_gauge {
                match bp.hero_layout {
                    HeroLayout::WideBanner => 86.0,
                    HeroLayout::SplitGauge => 112.0,
                    HeroLayout::GaugeCenterpiece => bp.gauge_size.max(116.0) + 18.0,
                }
            } else {
                86.0
            };
            let hero_rect = bp_alloc_row(ui, hero_h);
            bp_card_at(ui, hero_rect, inp, |ui| {
                ui.horizontal(|ui| {
                    if show_gauge {
                        let frac = (health_val.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
                        let gsz = (hero_rect.height() - BP_PAD * 2.0).clamp(64.0, bp.gauge_size);
                        kit_primary_gauge(
                            ui,
                            gsz,
                            frac,
                            "Health",
                            &health_text,
                            inp.spec,
                            inp.tokens,
                        );
                        ui.add_space(SPACE_SM);
                    }
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            if is_swiss {
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                ui.painter().circle_filled(
                                    dr.center(),
                                    4.0,
                                    inp.tokens.signal_accent,
                                );
                            }
                            let heading = if show_gauge {
                                if is_brass {
                                    "SYSTEM HEALTH".to_string()
                                } else {
                                    "System Health".to_string()
                                }
                            } else if is_cyber {
                                format!("HEALTH // {health_text}")
                            } else {
                                format!("Health {health_text}")
                            };
                            ui.label(
                                RichText::new(heading)
                                    .font(font_semibold(TEXT_TITLE))
                                    .color(inp.tokens.text_primary),
                            );
                            let hero_pill_tone = if is_swiss && health_tone == StatusTone::Healthy {
                                StatusTone::Neutral
                            } else if is_brass && health_tone == StatusTone::Healthy {
                                StatusTone::Accent
                            } else {
                                health_tone
                            };
                            kit_status_pill(ui, health_label, hero_pill_tone, inp.spec, inp.tokens);
                            let pwr_pill = if inp.on_battery {
                                "Battery"
                            } else {
                                "AC Power"
                            };
                            kit_status_pill(
                                ui,
                                pwr_pill,
                                if inp.on_battery {
                                    StatusTone::Warning
                                } else {
                                    StatusTone::Neutral
                                },
                                inp.spec,
                                inp.tokens,
                            );
                        });
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} · {} processes active",
                                    inp.host_summary,
                                    inp.snap.processes.len()
                                ))
                                .font(FontId::proportional(TEXT_BODY))
                                .color(inp.tokens.text_secondary),
                            )
                            .truncate(),
                        );
                        if !show_gauge {
                            ui.add_space(4.0);
                            let bar_w = ui.available_width().clamp(100.0, 340.0);
                            let frac = (health_val.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
                            let bar_col = if is_swiss {
                                inp.tokens.text_primary
                            } else if is_washi && health_tone == StatusTone::Healthy {
                                inp.tokens.signal_accent
                            } else if is_cyber {
                                inp.tokens.accent
                            } else {
                                bp_dot_color(ui, inp.tokens, health_tone)
                            };
                            kit_meter(ui, bar_w, 8.0, frac, bar_col, inp.spec, inp.tokens);
                        }
                    });
                });
            });
            if gap > 0.0 {
                ui.add_space(gap);
            }

            // 2. Four KPI Cards: CPU, Memory, Power & Temp, Disk & Network.
            let cpu_odo = bp_step_kpi(ui, inp, "cpu", cpu);
            let mem_odo = bp_step_kpi(ui, inp, "mem", mem_pct);
            let pwr_odo = bp_step_kpi(ui, inp, "watts", watts);
            let net_mbps = match (net_down, net_up) {
                (Some(d), Some(u)) => Some((d + u) * 8.0 / 1_000_000.0),
                (Some(d), None) => Some(d * 8.0 / 1_000_000.0),
                (None, Some(u)) => Some(u * 8.0 / 1_000_000.0),
                (None, None) => None,
            };

            struct KpiCard<'a> {
                title: &'a str,
                value: String,
                dial_text: String,
                sub: String,
                frac: f32,
                tone: StatusTone,
                spark: Option<&'a CompressedHistoryGraph>,
                target: SummaryTileTarget,
            }

            let kpis = [
                KpiCard {
                    title: "CPU",
                    value: cpu_odo
                        .map(|v| format_slashed_zero_telemetry(&format!("{v:.0}%")))
                        .unwrap_or_else(|| "—".to_string()),
                    dial_text: cpu_odo
                        .map(|v| format_slashed_zero_telemetry(&format!("{v:.0}%")))
                        .unwrap_or_else(|| "—".to_string()),
                    sub: format!(
                        "Load {}",
                        format_slashed_zero_telemetry(&sys.load_avg_1m.format_with_unit(2, ""))
                    ),
                    frac: (cpu.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32,
                    tone: bp_tone(cpu, 60.0, 85.0),
                    spark: Some(inp.cpu_history),
                    target: SummaryTileTarget::CpuMeter,
                },
                KpiCard {
                    title: "Memory",
                    value: match (mem_used, mem_tot) {
                        (Some(u), Some(t)) => format_slashed_zero_telemetry(&format!(
                            "{:.1} / {:.0} GB",
                            u / BP_GIB,
                            t / BP_GIB
                        )),
                        _ => mem_odo
                            .map(|v| format_slashed_zero_telemetry(&format!("{v:.0}%")))
                            .unwrap_or_else(|| "—".to_string()),
                    },
                    dial_text: mem_odo
                        .map(|v| format_slashed_zero_telemetry(&format!("{v:.0}%")))
                        .unwrap_or_else(|| "—".to_string()),
                    sub: mem_pct
                        .map(|p| format_slashed_zero_telemetry(&format!("{p:.0}% used")))
                        .unwrap_or_else(|| BP_UNAVAILABLE.to_string()),
                    frac: (mem_pct.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32,
                    tone: bp_tone(mem_pct, 75.0, 88.0),
                    spark: Some(inp.mem_history),
                    target: SummaryTileTarget::MemoryUtilization,
                },
                KpiCard {
                    title: "Power & Temp",
                    value: match (pwr_odo, temp) {
                        (Some(w), Some(t)) => {
                            format_slashed_zero_telemetry(&format!("{w:.1} W / {t:.0} C"))
                        }
                        (Some(w), None) => format_slashed_zero_telemetry(&format!("{w:.1} W")),
                        (None, Some(t)) => format_slashed_zero_telemetry(&format!("{t:.0} C")),
                        (None, None) => "—".to_string(),
                    },
                    dial_text: temp
                        .map(|t| format_slashed_zero_telemetry(&format!("{t:.0}C")))
                        .unwrap_or_else(|| "—".to_string()),
                    sub: if temp.is_some() {
                        format!(
                            "Peak die {}",
                            temp.map_or_else(
                                || BP_UNAVAILABLE.to_string(),
                                |t| format!("{t:.0} C")
                            )
                        )
                    } else {
                        "Thermal sensor".to_string()
                    },
                    frac: (temp.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32,
                    tone: bp_tone(temp, 70.0, 88.0),
                    spark: None,
                    target: SummaryTileTarget::PowerMeter,
                },
                KpiCard {
                    title: "Disk & Network",
                    value: match (disk_pct, net_mbps) {
                        (Some(d), Some(n)) => {
                            format_slashed_zero_telemetry(&format!("{d:.0}% / {n:.1} Mbps"))
                        }
                        (Some(d), None) => format_slashed_zero_telemetry(&format!("{d:.0}%")),
                        (None, Some(n)) => format_slashed_zero_telemetry(&format!("{n:.1} Mbps")),
                        (None, None) => "—".to_string(),
                    },
                    dial_text: disk_pct
                        .map(|d| format_slashed_zero_telemetry(&format!("{d:.0}%")))
                        .unwrap_or_else(|| "—".to_string()),
                    sub: inp
                        .volume
                        .map(|(t, a)| format!("{} free", bp_gb(a.max(0.0).min(t))))
                        .unwrap_or_else(|| "Root volume".to_string()),
                    frac: (disk_pct.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32,
                    tone: bp_tone(disk_pct, 80.0, 92.0),
                    spark: None,
                    target: SummaryTileTarget::Disks,
                },
            ];

            let kpi_rows: [&[KpiCard<'_>]; 2] = if avail_w >= 820.0 {
                [&kpis[..], &[]]
            } else {
                [&kpis[..2], &kpis[2..]]
            };
            let eff_kpi_h = if kpi_vis == KpiVisual::GlossMeter {
                114.0
            } else {
                bp.kpi_card_height
            };
            let eff_chart_h = if kpi_vis == KpiVisual::GlossMeter {
                222.0
            } else {
                bp.chart_card_height
            };
            for chunk in kpi_rows {
                if chunk.is_empty() {
                    continue;
                }
                let weights = vec![1.0; chunk.len()];
                let r = bp_alloc_row(ui, eff_kpi_h);
                for (card, cell) in chunk.iter().zip(bp_split_h_gap(r, &weights, gap)) {
                    let resp = ui.interact(
                        cell,
                        egui::Id::unique(("dash_bp_kpi_click", card.title)),
                        Sense::click(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("{} {}", card.title, card.value),
                        )
                    });
                    if resp.clicked() {
                        act = Some(DashAction::Open(card.target));
                    }
                    let dot = bp_dot_color(ui, inp.tokens, card.tone);
                    bp_card_at(ui, cell, inp, |ui| match kpi_vis {
                        KpiVisual::AnalogDialAndMeter => {
                            ui.horizontal(|ui| {
                                kit_primary_gauge(
                                    ui,
                                    66.0,
                                    card.frac,
                                    "",
                                    &card.dial_text,
                                    inp.spec,
                                    inp.tokens,
                                );
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(card.title)
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(inp.tokens.text_secondary),
                                        )
                                        .truncate(),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&card.value)
                                                .font(font_semibold(TEXT_SECTION))
                                                .color(inp.tokens.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&card.sub)
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(inp.tokens.text_muted),
                                        )
                                        .truncate(),
                                    );
                                    ui.add_space(4.0);
                                    kit_meter(
                                        ui,
                                        ui.available_width().max(32.0),
                                        8.0,
                                        card.frac,
                                        dot,
                                        inp.spec,
                                        inp.tokens,
                                    );
                                });
                            });
                        }
                        KpiVisual::GlossMeter => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(card.title)
                                        .font(font_semibold(TEXT_CAPTION))
                                        .color(inp.tokens.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (dr, _) = ui
                                            .allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                        ui.painter().circle_filled(dr.center(), 4.0, dot);
                                    },
                                );
                            });
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.value)
                                        .font(font_semibold(TEXT_TITLE))
                                        .color(inp.tokens.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.sub)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(inp.tokens.text_muted),
                                )
                                .truncate(),
                            );
                            ui.add_space(3.0);
                            kit_meter(
                                ui,
                                ui.available_width().max(40.0),
                                10.0,
                                card.frac,
                                dot,
                                inp.spec,
                                inp.tokens,
                            );
                        }
                        KpiVisual::PureTypography => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(card.title)
                                        .font(font_semibold(TEXT_CAPTION))
                                        .color(inp.tokens.text_secondary),
                                );
                                if matches!(card.tone, StatusTone::Warning | StatusTone::Critical) {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let (dr, _) = ui.allocate_exact_size(
                                                Vec2::splat(10.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                dr.center(),
                                                4.0,
                                                inp.tokens.signal_accent,
                                            );
                                        },
                                    );
                                }
                            });
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.value)
                                        .font(FontId::monospace(22.0))
                                        .strong()
                                        .color(inp.tokens.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.sub)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(inp.tokens.text_muted),
                                )
                                .truncate(),
                            );
                        }
                        KpiVisual::VfdReadout => {
                            let is_warm = card.target == SummaryTileTarget::PowerMeter;
                            let vfd_col = if is_warm {
                                inp.tokens.signal_accent
                            } else {
                                inp.tokens.text_accent
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(card.title.to_ascii_uppercase())
                                        .font(font_semibold(TEXT_CAPTION))
                                        .color(inp.tokens.text_secondary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (dr, _) = ui
                                            .allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                        let sq =
                                            Rect::from_center_size(dr.center(), Vec2::splat(6.0));
                                        ui.painter().rect_filled(sq, CornerRadius::ZERO, vfd_col);
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.value)
                                        .font(FontId::monospace(21.0))
                                        .strong()
                                        .color(vfd_col),
                                )
                                .truncate(),
                            );
                            ui.add_space(2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(card.sub.to_ascii_uppercase())
                                        .font(FontId::monospace(TEXT_CAPTION))
                                        .color(inp.tokens.text_muted),
                                )
                                .truncate(),
                            );
                            ui.add_space(4.0);
                            kit_meter(
                                ui,
                                ui.available_width().max(40.0),
                                10.0,
                                card.frac,
                                vfd_col,
                                inp.spec,
                                inp.tokens,
                            );
                        }
                        KpiVisual::ConsoleTileBar => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(card.title.to_ascii_uppercase())
                                        .font(font_semibold(TEXT_CAPTION))
                                        .color(inp.tokens.text_secondary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (dr, _) = ui
                                            .allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                        ui.painter().circle_filled(dr.center(), 4.0, dot);
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.value)
                                        .font(font_semibold(23.0))
                                        .color(inp.tokens.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add_space(2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.sub)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(inp.tokens.text_muted),
                                )
                                .truncate(),
                            );
                            ui.add_space(6.0);
                            kit_meter(
                                ui,
                                ui.available_width().max(40.0),
                                11.0,
                                card.frac,
                                inp.tokens.accent,
                                inp.spec,
                                inp.tokens,
                            );
                        }
                        KpiVisual::ArcRingHero => {
                            let is_warm = card.target == SummaryTileTarget::PowerMeter;
                            let mut ring_tokens = *inp.tokens;
                            if is_warm {
                                ring_tokens.accent = inp.tokens.signal_accent;
                                ring_tokens.text_accent = inp.tokens.signal_accent;
                            }
                            let ring_sz = if avail_w >= 1100.0 { 82.0 } else { 70.0 };
                            ui.horizontal(|ui| {
                                kit_primary_gauge(
                                    ui,
                                    ring_sz,
                                    card.frac,
                                    "",
                                    &card.dial_text,
                                    inp.spec,
                                    &ring_tokens,
                                );
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(card.title.to_ascii_uppercase())
                                                .font(font_semibold(TEXT_CAPTION))
                                                .color(ring_tokens.text_accent),
                                        )
                                        .truncate(),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&card.value)
                                                .font(FontId::monospace(TEXT_SECTION))
                                                .strong()
                                                .color(inp.tokens.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&card.sub)
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(inp.tokens.text_muted),
                                        )
                                        .truncate(),
                                    );
                                    ui.add_space(6.0);
                                    kit_meter(
                                        ui,
                                        ui.available_width().max(32.0),
                                        8.0,
                                        card.frac,
                                        ring_tokens.accent,
                                        inp.spec,
                                        inp.tokens,
                                    );
                                });
                            });
                        }
                        KpiVisual::CyberDeckBar => {
                            let acid_gold = [1.0, 214.0 / 255.0, 0.0];
                            let raw_accent = match card.target {
                                SummaryTileTarget::MemoryUtilization => inp.tokens.signal_accent,
                                SummaryTileTarget::PowerMeter => Color32::from_rgb(255, 214, 0),
                                _ => inp.tokens.accent,
                            };
                            let val_col = match card.target {
                                SummaryTileTarget::MemoryUtilization => {
                                    crate::style::solve_text_contrast(
                                        [
                                            f32::from(inp.tokens.signal_accent.r()) / 255.0,
                                            f32::from(inp.tokens.signal_accent.g()) / 255.0,
                                            f32::from(inp.tokens.signal_accent.b()) / 255.0,
                                        ],
                                        &[inp.tokens.card_fill],
                                        4.5,
                                    )
                                }
                                SummaryTileTarget::PowerMeter => crate::style::solve_text_contrast(
                                    acid_gold,
                                    &[inp.tokens.card_fill],
                                    4.5,
                                ),
                                _ => inp.tokens.text_accent,
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(card.title.to_ascii_uppercase())
                                        .font(font_semibold(TEXT_CAPTION))
                                        .color(inp.tokens.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (dr, _) = ui.allocate_exact_size(
                                            Vec2::new(14.0, 10.0),
                                            Sense::hover(),
                                        );
                                        let pts = vec![
                                            Pos2::new(dr.left() + 3.0, dr.top()),
                                            Pos2::new(dr.right(), dr.top()),
                                            Pos2::new(dr.right() - 3.0, dr.bottom()),
                                            Pos2::new(dr.left(), dr.bottom()),
                                        ];
                                        ui.painter().add(Shape::convex_polygon(
                                            pts,
                                            raw_accent,
                                            Stroke::NONE,
                                        ));
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.value)
                                        .font(FontId::monospace(21.0))
                                        .strong()
                                        .color(val_col),
                                )
                                .truncate(),
                            );
                            ui.add_space(2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.sub)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(inp.tokens.text_secondary),
                                )
                                .truncate(),
                            );
                            ui.add_space(4.0);
                            kit_meter(
                                ui,
                                ui.available_width().max(40.0),
                                10.0,
                                card.frac,
                                raw_accent,
                                inp.spec,
                                inp.tokens,
                            );
                        }
                        KpiVisual::SparkOrMeter => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(card.title)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(inp.tokens.text_secondary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (dr, _) = ui
                                            .allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                        let dot_col =
                                            if is_washi && card.tone == StatusTone::Healthy {
                                                inp.tokens.signal_accent
                                            } else {
                                                dot
                                            };
                                        ui.painter().circle_filled(dr.center(), 4.0, dot_col);
                                    },
                                );
                            });
                            ui.add_space(2.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.value)
                                        .font(font_semibold(TEXT_TITLE))
                                        .color(inp.tokens.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&card.sub)
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(inp.tokens.text_muted),
                                )
                                .truncate(),
                            );
                            ui.add_space(4.0);
                            if let Some(g) = card.spark {
                                let (sr, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width().max(40.0), 22.0),
                                    Sense::hover(),
                                );
                                let spark_col = if is_washi
                                    && card.target == SummaryTileTarget::MemoryUtilization
                                {
                                    inp.tokens.signal_accent
                                } else {
                                    inp.accent
                                };
                                bp_draw_mini_spark(ui.painter(), sr, g, spark_col);
                            } else {
                                let meter_col = if is_washi && card.tone == StatusTone::Healthy {
                                    inp.tokens.signal_accent
                                } else {
                                    dot
                                };
                                kit_meter(
                                    ui,
                                    ui.available_width().max(40.0),
                                    8.0,
                                    card.frac,
                                    meter_col,
                                    inp.spec,
                                    inp.tokens,
                                );
                            }
                        }
                    });
                    if resp.has_focus() {
                        draw_focus_ring(
                            ui.painter(),
                            cell,
                            inp.spec.geometry.card_radius,
                            inp.tokens,
                        );
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                if gap > 0.0 {
                    ui.add_space(gap);
                }
            }

            // 3. CPU & Load chart + Top Processes card (split by DashboardBlueprint).
            let stacked_mid = avail_w < 760.0;
            let mid_cells = if stacked_mid {
                vec![bp_alloc_row(ui, eff_chart_h), {
                    if gap > 0.0 {
                        ui.add_space(gap);
                    }
                    bp_alloc_row(ui, 232.0)
                }]
            } else {
                bp_split_h_gap(bp_alloc_row(ui, eff_chart_h), &bp.chart_split, gap)
            };
            bp_card_at(ui, mid_cells[0], inp, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("CPU & Load")
                            .font(font_semibold(TEXT_SECTION))
                            .color(inp.tokens.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let load_txt = format_slashed_zero_telemetry(&format!(
                            "Load {} / {} / {}",
                            sys.load_avg_1m.format_with_unit(2, ""),
                            sys.load_avg_5m.format_with_unit(2, ""),
                            sys.load_avg_15m.format_with_unit(2, "")
                        ));
                        kit_status_pill(ui, &load_txt, StatusTone::Neutral, inp.spec, inp.tokens);
                    });
                });
                ui.add_space(4.0);
                let chart_sz = Vec2::new(
                    ui.available_width().max(80.0),
                    (ui.available_height() - 4.0).max(80.0),
                );
                let (cr, _) = ui.allocate_exact_size(chart_sz, Sense::hover());
                bp_draw_chart_canvas(ui, cr, inp);
            });
            bp_card_at(ui, mid_cells[1], inp, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Top Processes")
                            .font(font_semibold(TEXT_SECTION))
                            .color(inp.tokens.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("View all")
                                        .font(FontId::proportional(TEXT_CAPTION)),
                                )
                                .min_size(Vec2::new(56.0, 24.0)),
                            )
                            .clicked()
                        {
                            act = Some(DashAction::OpenProcesses);
                        }
                    });
                });
                ui.add_space(4.0);
                if inp.top_cpu.is_empty() {
                    ui.label(
                        RichText::new("No process telemetry yet.")
                            .font(FontId::proportional(TEXT_BODY))
                            .color(inp.tokens.text_muted),
                    );
                } else {
                    for &idx in inp.top_cpu.iter().take(5) {
                        let Some(proc_s) = inp.snap.processes.get(idx) else {
                            continue;
                        };
                        let pct = bp_measured(&proc_s.cpu_percent).unwrap_or(0.0);
                        let row_resp = ui
                            .vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.horizontal(|ui| {
                                    let proc_label = if is_vfd {
                                        proc_s.name.as_str().to_ascii_uppercase()
                                    } else {
                                        proc_s.name.as_str().to_string()
                                    };
                                    let proc_col = if is_vfd {
                                        inp.tokens.signal_accent
                                    } else {
                                        inp.tokens.text_primary
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(proc_label)
                                                .font(if is_vfd {
                                                    FontId::monospace(TEXT_BODY)
                                                } else {
                                                    FontId::proportional(TEXT_BODY)
                                                })
                                                .color(proc_col),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format_slashed_zero_telemetry(
                                                    &proc_s.cpu_percent.format_with_unit(1, "%"),
                                                ))
                                                .font(FontId::monospace(TEXT_CAPTION))
                                                .color(if is_vfd {
                                                    inp.tokens.signal_accent
                                                } else {
                                                    inp.tokens.text_secondary
                                                }),
                                            );
                                        },
                                    );
                                });
                                let proc_bar_col = if is_vfd || is_brass {
                                    inp.tokens.signal_accent
                                } else if is_hud || is_cyber || is_washi {
                                    inp.tokens.accent
                                } else {
                                    inp.accent
                                };
                                let proc_bar_h =
                                    if is_vfd || is_console || is_hud || is_cyber || is_brass {
                                        8.0
                                    } else {
                                        6.0
                                    };
                                kit_meter(
                                    ui,
                                    ui.available_width().max(60.0),
                                    proc_bar_h,
                                    (pct / 100.0).clamp(0.0, 1.0) as f32,
                                    proc_bar_col,
                                    inp.spec,
                                    inp.tokens,
                                );
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_text(format!(
                                "Open {} (PID {})",
                                proc_s.name, proc_s.key.pid
                            ));
                        if row_resp.clicked() {
                            act = Some(DashAction::JumpToProcess(proc_s.key));
                        }
                        if row_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.add_space(2.0);
                    }
                }
            });
            if gap > 0.0 {
                ui.add_space(gap);
            }

            // 4. Memory Composition Bar.
            let mem_card_h = if avail_w < 860.0 { 136.0 } else { 118.0 };
            let mem_rect = bp_alloc_row(ui, mem_card_h);
            bp_card_at(ui, mem_rect, inp, |ui| {
                let total_b = mem_tot.filter(|&v| v > 0.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Memory Composition")
                            .font(font_semibold(TEXT_SECTION))
                            .color(inp.tokens.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let tot_txt = total_b
                            .map(bp_gb)
                            .unwrap_or_else(|| BP_UNAVAILABLE.to_string());
                        ui.label(
                            RichText::new(tot_txt)
                                .font(FontId::monospace(TEXT_BODY))
                                .color(inp.tokens.text_secondary),
                        );
                    });
                });
                ui.add_space(6.0);
                let active = bp_measured(&sys.mem_active_bytes).unwrap_or(0.0);
                let wired = bp_measured(&sys.mem_wired_bytes).unwrap_or(0.0);
                let compressed = bp_measured(&sys.mem_compressed_bytes).unwrap_or(0.0);
                let cached = bp_measured(&sys.mem_cached_files_bytes).unwrap_or(0.0);
                let free = bp_measured(&sys.mem_free_bytes).unwrap_or(0.0);
                let has_breakdown = active + wired + compressed + cached > 0.0;
                let denom = total_b.unwrap_or_else(|| {
                    (active + wired + compressed + cached + free)
                        .max(mem_used.unwrap_or(0.0))
                        .max(1.0)
                });
                let segs: Vec<(&str, f64, Color32)> = if is_swiss {
                    // Monochrome archival ramp keeps Braun orange strictly on active dot & alerts.
                    if has_breakdown {
                        vec![
                            ("Active", active, Color32::from_rgb(0x14, 0x14, 0x14)),
                            ("Wired", wired, Color32::from_rgb(0x4A, 0x49, 0x44)),
                            (
                                "Compressed",
                                compressed,
                                Color32::from_rgb(0x7A, 0x78, 0x70),
                            ),
                            ("Cached", cached, Color32::from_rgb(0xB8, 0xB5, 0xAC)),
                            ("Free", free, Color32::from_rgb(0xE6, 0xE4, 0xDC)),
                        ]
                    } else {
                        let used = mem_used.unwrap_or(0.0);
                        vec![
                            ("Used", used, Color32::from_rgb(0x14, 0x14, 0x14)),
                            (
                                "Free",
                                (denom - used).max(0.0),
                                Color32::from_rgb(0xE6, 0xE4, 0xDC),
                            ),
                        ]
                    }
                } else if is_cyber {
                    if has_breakdown {
                        vec![
                            ("Active", active, Color32::from_rgb(0x00, 0xE5, 0xFF)),
                            ("Wired", wired, Color32::from_rgb(0xFF, 0x2E, 0x63)),
                            (
                                "Compressed",
                                compressed,
                                Color32::from_rgb(0xFF, 0xD6, 0x00),
                            ),
                            ("Cached", cached, Color32::from_rgb(0x9D, 0x7C, 0xFF)),
                            ("Free", free, Color32::from_rgb(0x3E, 0x44, 0x5C)),
                        ]
                    } else {
                        let used = mem_used.unwrap_or(0.0);
                        vec![
                            ("Used", used, Color32::from_rgb(0x00, 0xE5, 0xFF)),
                            (
                                "Free",
                                (denom - used).max(0.0),
                                Color32::from_rgb(0x3E, 0x44, 0x5C),
                            ),
                        ]
                    }
                } else if is_washi {
                    if has_breakdown {
                        vec![
                            ("Active", active, Color32::from_rgb(0xDF, 0x6E, 0x8A)),
                            ("Wired", wired, Color32::from_rgb(0xF0, 0x9A, 0x6E)),
                            (
                                "Compressed",
                                compressed,
                                Color32::from_rgb(0x7D, 0x54, 0x68),
                            ),
                            ("Cached", cached, Color32::from_rgb(0x5E, 0x9C, 0x76)),
                            ("Free", free, Color32::from_rgb(0xF2, 0xE4, 0xE8)),
                        ]
                    } else {
                        let used = mem_used.unwrap_or(0.0);
                        vec![
                            ("Used", used, Color32::from_rgb(0xDF, 0x6E, 0x8A)),
                            (
                                "Free",
                                (denom - used).max(0.0),
                                Color32::from_rgb(0xF2, 0xE4, 0xE8),
                            ),
                        ]
                    }
                } else if is_brass {
                    if has_breakdown {
                        vec![
                            ("Active", active, Color32::from_rgb(0xB8, 0x5D, 0x32)),
                            ("Wired", wired, Color32::from_rgb(0xC8, 0x9B, 0x54)),
                            (
                                "Compressed",
                                compressed,
                                Color32::from_rgb(0xA6, 0x2B, 0x2B),
                            ),
                            ("Cached", cached, Color32::from_rgb(0x3E, 0x8A, 0x78)),
                            ("Free", free, Color32::from_rgb(0x3A, 0x32, 0x2C)),
                        ]
                    } else {
                        let used = mem_used.unwrap_or(0.0);
                        vec![
                            ("Used", used, Color32::from_rgb(0xB8, 0x5D, 0x32)),
                            (
                                "Free",
                                (denom - used).max(0.0),
                                Color32::from_rgb(0x3A, 0x32, 0x2C),
                            ),
                        ]
                    }
                } else if has_breakdown {
                    vec![
                        ("Active", active, hig_blue(ui)),
                        ("Wired", wired, hig_purple(ui)),
                        ("Compressed", compressed, hig_amber(ui)),
                        ("Cached", cached, hig_green(ui)),
                        ("Free", free, inp.tokens.border),
                    ]
                } else {
                    let used = mem_used.unwrap_or(0.0);
                    vec![
                        ("Used", used, hig_blue(ui)),
                        ("Free", (denom - used).max(0.0), inp.tokens.border),
                    ]
                };
                let bar_w = ui.available_width().max(80.0);
                let bar_r = if is_console {
                    (bp.memory_bar_height * 0.5).round() as u8
                } else if inp.spec.geometry.card_radius == 0.0 || is_vfd || is_hud {
                    0
                } else {
                    inp.spec.geometry.card_radius.min(6.0).round() as u8
                };
                let bar_top = ui.cursor().min;
                if is_vfd {
                    // Segmented multi-color VFD block bar inside the memory composition card.
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(bar_w, bp.memory_bar_height),
                        Sense::hover(),
                    );
                    let seg_w = 6.0;
                    let gap = 2.0;
                    let total_segs = ((bar_w + gap) / (seg_w + gap)).floor().max(1.0) as usize;
                    let painter = ui.painter();
                    let mut cumulative = 0.0_f64;
                    let mut boundaries: Vec<(usize, Color32)> = Vec::with_capacity(segs.len());
                    for &(_, bytes, col) in &segs {
                        cumulative += bytes.max(0.0);
                        let end = ((cumulative / denom).clamp(0.0, 1.0) * total_segs as f64).round()
                            as usize;
                        boundaries.push((end, col));
                    }
                    let unlit = Color32::from_rgb(20, 26, 26);
                    for i in 0..total_segs {
                        let x = bar_rect.left() + i as f32 * (seg_w + gap);
                        let seg = Rect::from_min_size(
                            Pos2::new(x, bar_rect.top()),
                            Vec2::new(seg_w, bar_rect.height()),
                        );
                        let col = boundaries
                            .iter()
                            .find(|(end, _)| i < *end)
                            .map_or(unlit, |&(_, c)| c);
                        painter.rect_filled(seg, CornerRadius::ZERO, col);
                    }
                } else {
                    draw_stacked_bar(ui, bar_w, bp.memory_bar_height, bar_r, &segs, denom);
                    let bar_rect =
                        Rect::from_min_size(bar_top, Vec2::new(bar_w, bp.memory_bar_height));
                    if is_gloss {
                        draw_gloss_bar_overlay(
                            ui.painter(),
                            bar_rect,
                            f32::from(bar_r),
                            inp.spec,
                            inp.tokens,
                        );
                    } else if is_swiss {
                        ui.painter().rect_stroke(
                            bar_rect,
                            CornerRadius::ZERO,
                            Stroke::new(1.0, inp.tokens.border),
                            egui::StrokeKind::Inside,
                        );
                    } else if is_hud || is_cyber {
                        ui.painter().rect_stroke(
                            bar_rect,
                            CornerRadius::ZERO,
                            Stroke::new(
                                if is_cyber { 2.0 } else { 1.0 },
                                if is_cyber {
                                    inp.tokens.border
                                } else {
                                    inp.tokens.accent
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                    } else if is_brass {
                        ui.painter().rect_stroke(
                            bar_rect,
                            CornerRadius::same(bar_r),
                            Stroke::new(1.5, inp.tokens.accent),
                            egui::StrokeKind::Inside,
                        );
                        for cap_x in [bar_rect.left(), bar_rect.right() - 5.0] {
                            let cap = Rect::from_min_size(
                                Pos2::new(cap_x, bar_rect.top() - 1.0),
                                Vec2::new(5.0, bar_rect.height() + 2.0),
                            );
                            ui.painter()
                                .rect_filled(cap, CornerRadius::same(2), inp.tokens.accent);
                        }
                    }
                }
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    for (lbl, bytes, col) in &segs {
                        let pct = (*bytes / denom * 100.0).clamp(0.0, 100.0);
                        let txt = format_slashed_zero_telemetry(&format!(
                            "{lbl} {} ({pct:.0}%)",
                            bp_gb(*bytes)
                        ));
                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        let sw = Rect::from_center_size(sr.center(), Vec2::splat(8.0));
                        let sw_r = if is_swiss {
                            CornerRadius::ZERO
                        } else {
                            CornerRadius::same(2)
                        };
                        ui.painter().rect_filled(sw, sw_r, *col);
                        ui.painter().rect_stroke(
                            sw,
                            sw_r,
                            Stroke::new(0.8, inp.tokens.border),
                            egui::StrokeKind::Inside,
                        );
                        ui.label(
                            RichText::new(txt)
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(inp.tokens.text_secondary),
                        );
                        ui.add_space(4.0);
                    }
                });
            });
            if gap > 0.0 {
                ui.add_space(gap);
            }

            // 5. Bottom 3-column summary: Storage, Network, GPU / NPU.
            let bot_rect = bp_alloc_row(ui, 92.0);
            let bot_cells = bp_split_h_gap(bot_rect, &[1.0, 1.0, 1.0], gap);

            // Storage
            if ui
                .interact(
                    bot_cells[0],
                    egui::Id::unique("dash_bp_storage"),
                    Sense::click(),
                )
                .clicked()
            {
                act = Some(DashAction::Open(SummaryTileTarget::Disks));
            }
            bp_card_at(ui, bot_cells[0], inp, |ui| {
                ui.label(
                    RichText::new("Storage")
                        .font(font_semibold(TEXT_BODY))
                        .color(inp.tokens.text_primary),
                );
                let txt = inp
                    .volume
                    .filter(|(t, _)| *t > 0.0)
                    .map(|(t, a)| format!("{} / {}", bp_gb((t - a).max(0.0)), bp_gb(t)))
                    .unwrap_or_else(|| BP_UNAVAILABLE.to_string());
                ui.label(
                    RichText::new(txt)
                        .font(FontId::monospace(TEXT_BODY))
                        .color(inp.tokens.text_secondary),
                );
                ui.add_space(6.0);
                kit_meter(
                    ui,
                    ui.available_width().max(40.0),
                    8.0,
                    (disk_pct.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32,
                    if is_vfd || is_hud {
                        inp.tokens.accent
                    } else {
                        inp.accent
                    },
                    inp.spec,
                    inp.tokens,
                );
            });

            // Network
            if ui
                .interact(
                    bot_cells[1],
                    egui::Id::unique("dash_bp_network"),
                    Sense::click(),
                )
                .clicked()
            {
                act = Some(DashAction::Open(SummaryTileTarget::Network));
            }
            bp_card_at(ui, bot_cells[1], inp, |ui| {
                ui.label(
                    RichText::new("Network")
                        .font(font_semibold(TEXT_BODY))
                        .color(inp.tokens.text_primary),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let (down_col, up_col) = if is_swiss {
                        (inp.tokens.text_primary, inp.tokens.text_secondary)
                    } else {
                        (hig_green(ui), hig_blue(ui))
                    };
                    ui.label(
                        RichText::new(format!("↓ {}", bp_rate(net_down)))
                            .font(FontId::monospace(TEXT_BODY))
                            .color(down_col),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(format!("↑ {}", bp_rate(net_up)))
                            .font(FontId::monospace(TEXT_BODY))
                            .color(up_col),
                    );
                });
            });

            // GPU / NPU
            if ui
                .interact(
                    bot_cells[2],
                    egui::Id::unique("dash_bp_gpu"),
                    Sense::click(),
                )
                .clicked()
            {
                act = Some(DashAction::Open(SummaryTileTarget::GpuMeter));
            }
            bp_card_at(ui, bot_cells[2], inp, |ui| {
                ui.label(
                    RichText::new(format!("GPU / {}", inp.npu_label))
                        .font(font_semibold(TEXT_BODY))
                        .color(inp.tokens.text_primary),
                );
                ui.add_space(4.0);
                let gpu_txt = sys.gpu_utilization_percent.format_with_unit(0, "%");
                let npu_txt = match sp.ane_active_residency_percent.reading {
                    MetricReading::Measured { .. } => {
                        sp.ane_active_residency_percent.format_with_unit(0, "%")
                    }
                    _ => match sp.ane_watts.reading {
                        MetricReading::Measured { .. } => sp.ane_watts.format_with_unit(1, "W"),
                        _ => BP_UNAVAILABLE.to_string(),
                    },
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format_slashed_zero_telemetry(&format!("GPU {gpu_txt}")))
                            .font(FontId::monospace(TEXT_BODY))
                            .color(inp.tokens.text_primary),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(format_slashed_zero_telemetry(&format!("NPU {npu_txt}")))
                            .font(FontId::monospace(TEXT_BODY))
                            .color(inp.tokens.text_secondary),
                    );
                });
            });
        });

    act
}

#[cfg(test)]
mod blueprint_tests {
    use super::*;
    use crate::style::{EnvFlags, ShellArchetype, UiStyle, resolve_surface_tokens};
    use nexus_core::{MetricProvenance, MetricQuality, SourceId};

    fn measured_metric(value: f64, now_ns: u64) -> Metric<f64> {
        Metric {
            reading: MetricReading::Measured {
                value,
                stale: false,
            },
            provenance: MetricProvenance {
                source: SourceId(1),
                unit_tag: None,
                sampled_at_ns: now_ns,
                window_ns: 1_000_000_000,
                quality: MetricQuality::Authoritative,
                contributed_by_stale: false,
            },
        }
    }

    fn render_blueprint(style: UiStyle, size: Vec2, with_data: bool) {
        let ctx = egui::Context::default();
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        let now_ns = 1_000_000_000;
        let mut snap = SystemSnapshot::new_empty(1, now_ns);
        let mut cpu_hist = CompressedHistoryGraph::new(64);
        let mut mem_hist = CompressedHistoryGraph::new(64);
        if with_data {
            snap.system.cpu_percent = measured_metric(24.0, now_ns);
            snap.system.mem_used_percent = measured_metric(57.5, now_ns);
            snap.system.mem_used_bytes = measured_metric(18.4 * BP_GIB, now_ns);
            snap.system.mem_total_bytes = measured_metric(32.0 * BP_GIB, now_ns);
            snap.system.mem_active_bytes = measured_metric(12.0 * BP_GIB, now_ns);
            snap.system.mem_wired_bytes = measured_metric(4.0 * BP_GIB, now_ns);
            snap.system.mem_compressed_bytes = measured_metric(2.4 * BP_GIB, now_ns);
            snap.system.mem_cached_files_bytes = measured_metric(5.6 * BP_GIB, now_ns);
            snap.system.mem_free_bytes = measured_metric(8.0 * BP_GIB, now_ns);
            snap.hardware_telemetry.soc_power.package_watts = measured_metric(14.2, now_ns);
            snap.hardware_telemetry.thermals.max_die_celsius = measured_metric(48.0, now_ns);
            snap.system.gpu_utilization_percent = measured_metric(18.0, now_ns);
            for i in 0..16 {
                cpu_hist.push_raw(i as f64, Some(18.0 + (i as f64) * 1.2));
                mem_hist.push_raw(i as f64, Some(50.0 + (i as f64) * 0.4));
            }
        }
        let inputs = DashInputs {
            snap: &snap,
            cpu_history: &cpu_hist,
            mem_history: &mem_hist,
            spec: style.spec(),
            tokens: &tokens,
            instrument: InstrumentStyleOverride::Auto.resolve(style),
            instrument_override: InstrumentStyleOverride::Auto,
            reduced_motion: true,
            accent: tokens.accent,
            top_cpu: &[],
            volume: with_data.then_some((1000.0 * BP_GIB, 580.0 * BP_GIB)),
            on_battery: false,
            npu_label: "NPU",
            health_score: with_data.then_some(96.0),
            health_level: with_data.then_some(HealthLevel::Excellent),
            host_summary: "Test Host · macOS",
        };
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = draw_dashboard_blueprint_body(ui, &inputs);
            },
        );
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty(), "{style:?} produced zero shapes");
        for clipped in &out.shapes {
            let b = clipped.shape.visual_bounding_rect();
            if b.is_positive() {
                assert!(
                    b.min.x.is_finite()
                        && b.min.y.is_finite()
                        && b.max.x.is_finite()
                        && b.max.y.is_finite(),
                    "{style:?} produced non-finite bounds: {b:?}"
                );
            }
        }
    }

    #[test]
    fn dashboard_blueprint_renders_all_five_shell_archetypes() {
        for arch in ShellArchetype::ALL {
            let style = UiStyle::ALL
                .into_iter()
                .find(|s| s.manifest().shell_archetype == arch)
                .expect("archetype has at least one style");
            render_blueprint(style, Vec2::new(1280.0, 820.0), true);
            render_blueprint(style, Vec2::new(900.0, 700.0), false);
        }
    }

    #[test]
    fn dashboard_blueprint_renders_all_thirteen_styles_with_and_without_data() {
        for style in UiStyle::ALL {
            render_blueprint(style, Vec2::new(1280.0, 820.0), true);
            render_blueprint(style, Vec2::new(1024.0, 768.0), false);
        }
    }

    #[test]
    fn dashboard_blueprint_covers_every_dashboard_archetype_distinctly() {
        let vista = DashboardBlueprint::for_archetype(DashboardArchetype::AeroGadgets);
        let studio = DashboardBlueprint::for_archetype(DashboardArchetype::StudioGrid);
        let swiss = DashboardBlueprint::for_archetype(DashboardArchetype::SwissEditorial);
        let jarvis = DashboardBlueprint::for_archetype(DashboardArchetype::ArcCommand);
        assert_eq!(vista.hero_layout, HeroLayout::GaugeCenterpiece);
        assert_eq!(studio.hero_layout, HeroLayout::WideBanner);
        assert_eq!(jarvis.hero_layout, HeroLayout::GaugeCenterpiece);
        assert!(swiss.memory_bar_height < studio.memory_bar_height);
        assert_eq!(swiss.card_gap, 0.0);
        assert_eq!(
            vista.kpi_visual(UiStyle::WindowsVista.manifest().primary_gauge),
            KpiVisual::AnalogDialAndMeter
        );
        assert_eq!(
            vista.kpi_visual(UiStyle::Windows7.manifest().primary_gauge),
            KpiVisual::GlossMeter
        );
        assert_eq!(
            swiss.kpi_visual(UiStyle::Minimalist.manifest().primary_gauge),
            KpiVisual::PureTypography
        );
        let vfd = DashboardBlueprint::for_archetype(DashboardArchetype::VfdDeck);
        let console = DashboardBlueprint::for_archetype(DashboardArchetype::ConsoleHub);
        assert_eq!(console.hero_layout, HeroLayout::WideBanner);
        assert_eq!(
            vfd.kpi_visual(UiStyle::Retro.manifest().primary_gauge),
            KpiVisual::VfdReadout
        );
        assert_eq!(
            console.kpi_visual(UiStyle::SteamOs.manifest().primary_gauge),
            KpiVisual::ConsoleTileBar
        );
        assert!(
            jarvis.kpi_visual(UiStyle::Jarvis.manifest().primary_gauge) == KpiVisual::ArcRingHero
        );
        let anime = DashboardBlueprint::for_archetype(DashboardArchetype::CyberDeck);
        let brass = DashboardBlueprint::for_archetype(DashboardArchetype::BrassGaugePanel);
        assert_eq!(
            anime.kpi_visual(UiStyle::Anime.manifest().primary_gauge),
            KpiVisual::CyberDeckBar
        );
        assert_eq!(
            brass.kpi_visual(UiStyle::SteamPunk.manifest().primary_gauge),
            KpiVisual::AnalogDialAndMeter
        );
        assert_eq!(brass.hero_layout, HeroLayout::GaugeCenterpiece);
    }

    #[test]
    fn all_13_styles_dashboard_settle_to_zero_hz_idle_and_batch_c_visuals() {
        use std::time::Duration;
        let parchment = Color32::from_rgb(243, 232, 210);
        for style in UiStyle::ALL {
            let ctx = egui::Context::default();
            let meta = style.manifest().paired_preset.metadata();
            let tokens =
                resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
            let now_ns = 1_000_000_000;
            let mut snap = SystemSnapshot::new_empty(1, now_ns);
            snap.system.cpu_percent = measured_metric(24.0, now_ns);
            snap.system.mem_used_percent = measured_metric(57.5, now_ns);
            snap.system.mem_used_bytes = measured_metric(18.4 * BP_GIB, now_ns);
            snap.system.mem_total_bytes = measured_metric(32.0 * BP_GIB, now_ns);
            snap.hardware_telemetry.soc_power.package_watts = measured_metric(14.2, now_ns);
            snap.hardware_telemetry.thermals.max_die_celsius = measured_metric(48.0, now_ns);
            let mut cpu_hist = CompressedHistoryGraph::new(64);
            let mut mem_hist = CompressedHistoryGraph::new(64);
            for i in 0..16 {
                cpu_hist.push_raw(i as f64, Some(20.0 + i as f64 * 0.5));
                mem_hist.push_raw(i as f64, Some(50.0 + i as f64 * 0.3));
            }
            let inputs = DashInputs {
                snap: &snap,
                cpu_history: &cpu_hist,
                mem_history: &mem_hist,
                spec: style.spec(),
                tokens: &tokens,
                instrument: InstrumentStyleOverride::Auto.resolve(style),
                instrument_override: InstrumentStyleOverride::Auto,
                reduced_motion: false,
                accent: tokens.accent,
                top_cpu: &[],
                volume: Some((1000.0 * BP_GIB, 580.0 * BP_GIB)),
                on_battery: false,
                npu_label: "NPU",
                health_score: Some(96.0),
                health_level: Some(HealthLevel::Excellent),
                host_summary: "Test Host · macOS",
            };
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0));
            let mut final_delay = Duration::ZERO;
            let mut parchment_dials = 0usize;
            let mut chamfer_polys = 0usize;
            for frame in 0..20 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = draw_dashboard_blueprint_body(ui, &inputs);
                    },
                );
                out.textures_delta.clear();
                parchment_dials = out
                    .shapes
                    .iter()
                    .filter(|cs| matches!(cs.shape, Shape::Circle(c) if c.fill == parchment))
                    .count();
                chamfer_polys = out
                    .shapes
                    .iter()
                    .filter(
                        |cs| matches!(&cs.shape, Shape::Path(p) if p.closed && p.points.len() == 6),
                    )
                    .count();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Dashboard must settle to 0 Hz idle (repaint_delay={final_delay:?})"
            );
            if style == UiStyle::SteamPunk {
                assert!(
                    parchment_dials >= 5,
                    "SteamPunk Dashboard must render hero + 4 KPI parchment AnalogDials (got {parchment_dials})"
                );
            }
            if style == UiStyle::Anime {
                assert!(
                    chamfer_polys >= 8,
                    "Anime Dashboard must render chamfered ink card polygons (got {chamfer_polys})"
                );
            }
        }
    }

    #[test]
    fn batch_b_dashboard_blueprints_zero_hz_idle_and_jarvis_shows_arc_rings() {
        use std::time::Duration;
        for style in [UiStyle::Retro, UiStyle::SteamOs, UiStyle::Jarvis] {
            let ctx = egui::Context::default();
            let meta = style.manifest().paired_preset.metadata();
            let tokens =
                resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
            let now_ns = 1_000_000_000;
            let mut snap = SystemSnapshot::new_empty(1, now_ns);
            snap.system.cpu_percent = measured_metric(24.0, now_ns);
            snap.system.mem_used_percent = measured_metric(57.5, now_ns);
            snap.system.mem_used_bytes = measured_metric(18.4 * BP_GIB, now_ns);
            snap.system.mem_total_bytes = measured_metric(32.0 * BP_GIB, now_ns);
            snap.hardware_telemetry.soc_power.package_watts = measured_metric(14.2, now_ns);
            snap.hardware_telemetry.thermals.max_die_celsius = measured_metric(48.0, now_ns);
            let mut cpu_hist = CompressedHistoryGraph::new(64);
            let mut mem_hist = CompressedHistoryGraph::new(64);
            for i in 0..16 {
                cpu_hist.push_raw(i as f64, Some(20.0 + i as f64 * 0.5));
                mem_hist.push_raw(i as f64, Some(50.0 + i as f64 * 0.3));
            }
            let inputs = DashInputs {
                snap: &snap,
                cpu_history: &cpu_hist,
                mem_history: &mem_hist,
                spec: style.spec(),
                tokens: &tokens,
                instrument: InstrumentStyleOverride::Auto.resolve(style),
                instrument_override: InstrumentStyleOverride::Auto,
                reduced_motion: false,
                accent: tokens.accent,
                top_cpu: &[],
                volume: Some((1000.0 * BP_GIB, 580.0 * BP_GIB)),
                on_battery: false,
                npu_label: "NPU",
                health_score: Some(96.0),
                health_level: Some(HealthLevel::Excellent),
                host_summary: "Test Host · macOS",
            };
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0));
            let mut final_delay = Duration::ZERO;
            let mut circle_count = 0usize;
            for frame in 0..20 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = draw_dashboard_blueprint_body(ui, &inputs);
                    },
                );
                out.textures_delta.clear();
                circle_count = out
                    .shapes
                    .iter()
                    .filter(|cs| matches!(cs.shape, Shape::Circle(_)))
                    .count();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Dashboard must settle to 0 Hz idle (repaint_delay={final_delay:?})"
            );
            if style == UiStyle::Jarvis {
                assert!(
                    circle_count >= 20,
                    "JARVIS Dashboard must render hero + 4 KPI ArcRings (circles={circle_count})"
                );
            }
        }
    }

    #[test]
    fn batch_a_dashboard_blueprints_render_at_zero_hz_idle_and_vista_shows_kpi_dials() {
        use std::time::Duration;
        for style in [
            UiStyle::Windows7,
            UiStyle::WindowsVista,
            UiStyle::Minimalist,
        ] {
            let ctx = egui::Context::default();
            let meta = style.manifest().paired_preset.metadata();
            let tokens =
                resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
            let now_ns = 1_000_000_000;
            let mut snap = SystemSnapshot::new_empty(1, now_ns);
            snap.system.cpu_percent = measured_metric(24.0, now_ns);
            snap.system.mem_used_percent = measured_metric(57.5, now_ns);
            snap.system.mem_used_bytes = measured_metric(18.4 * BP_GIB, now_ns);
            snap.system.mem_total_bytes = measured_metric(32.0 * BP_GIB, now_ns);
            snap.hardware_telemetry.soc_power.package_watts = measured_metric(14.2, now_ns);
            snap.hardware_telemetry.thermals.max_die_celsius = measured_metric(48.0, now_ns);
            let mut cpu_hist = CompressedHistoryGraph::new(64);
            let mut mem_hist = CompressedHistoryGraph::new(64);
            for i in 0..16 {
                cpu_hist.push_raw(i as f64, Some(20.0 + i as f64 * 0.5));
                mem_hist.push_raw(i as f64, Some(50.0 + i as f64 * 0.3));
            }
            let inputs = DashInputs {
                snap: &snap,
                cpu_history: &cpu_hist,
                mem_history: &mem_hist,
                spec: style.spec(),
                tokens: &tokens,
                instrument: InstrumentStyleOverride::Auto.resolve(style),
                instrument_override: InstrumentStyleOverride::Auto,
                reduced_motion: false,
                accent: tokens.accent,
                top_cpu: &[],
                volume: Some((1000.0 * BP_GIB, 580.0 * BP_GIB)),
                on_battery: false,
                npu_label: "NPU",
                health_score: Some(96.0),
                health_level: Some(HealthLevel::Excellent),
                host_summary: "Test Host · macOS",
            };
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 820.0));
            let mut final_delay = Duration::ZERO;
            let mut circle_count = 0usize;
            for frame in 0..20 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(f64::from(frame) * 0.05),
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = draw_dashboard_blueprint_body(ui, &inputs);
                    },
                );
                out.textures_delta.clear();
                circle_count = out
                    .shapes
                    .iter()
                    .filter(|cs| matches!(cs.shape, Shape::Circle(_)))
                    .count();
                final_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map_or(Duration::MAX, |v| v.repaint_delay);
            }
            assert!(
                final_delay >= Duration::from_secs(60),
                "{style:?} Dashboard must settle to 0 Hz idle (repaint_delay={final_delay:?})"
            );
            if style == UiStyle::WindowsVista {
                assert!(
                    circle_count >= 25,
                    "Vista Dashboard must render hero + 4 KPI AnalogDials (circles={circle_count})"
                );
            }
        }
    }

    #[test]
    fn dashboard_endpoint_pill_clears_wcag_aa_contrast() {
        use crate::style::contrast_ratio;
        use crate::theme::CrystalGlassPreset;

        for style in UiStyle::ALL {
            for preset in CrystalGlassPreset::ALL {
                let meta = preset.metadata();
                let tokens = resolve_surface_tokens(
                    style,
                    &meta,
                    DisplayMode::Color,
                    1.0,
                    EnvFlags::default(),
                );
                for lead_col in [tokens.accent, tokens.text_accent, Color32::WHITE] {
                    let (bg, fg) = endpoint_pill_colors(lead_col, &tokens);
                    let ratio = contrast_ratio(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "{style:?} / {preset:?} / lead={lead_col:?}: endpoint pill contrast {ratio:.2}:1 < 4.5:1"
                    );
                }
            }
        }
    }
}
