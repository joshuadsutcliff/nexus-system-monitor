#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::theme::spacing::{SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION};
use crate::views::power::draw_power_rail_row;
use crate::views::{Destination, GuiView, PerfSubTab};
use crate::widgets::banners::provenance_badge_label;
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_card_header_with_pill, hig_gray, hig_green,
    hig_purple, hig_red, hig_status_pill, hig_view_header,
};
use crate::widgets::format::{
    format_bytes, format_metric_bytes, measured_opt, measured_zero, sum_measured_metrics,
};
use crate::widgets::kit::{StatusTone, kit_meter, kit_status_pill, kit_sub_tab_strip};
use crate::widgets::meters::{draw_hig_progress_bar, draw_stacked_bar};
use crate::widgets::motion::view_motion_key;
use crate::widgets::sparklines::{
    draw_inline_sparkline, draw_multi_series_history_canvas,
    draw_multi_series_history_canvas_with_units,
};
use egui::{Color32, FontId, RichText};
use nexus_collectors_macos::system_ops::collect_storage_inspector;
use nexus_core::{HostPlatform, LogicalProcessorClass, MetricReading, format_perf_levels};
use std::sync::Arc;

impl GuiApp {
    pub(crate) fn draw_performance_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        hig_view_header(
            ui,
            "Performance Telemetry Studio",
            "Live subsystem telemetry across processor tiers, memory, storage, network, GPU, ANE, energy, and thermals.",
            accent,
        );

        let plat = HostPlatform::current();
        self.platform_cache.ensure_volumes();
        if self.perf_subtab == PerfSubTab::Disks
            && self.storage_inspector.is_empty()
            && !self.storage_inspector_loading
        {
            self.storage_inspector_loading = true;
            let slot = Arc::clone(&self.storage_inspector_slot);
            std::thread::spawn(move || {
                let data = collect_storage_inspector();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
            });
        }

        let disk_read_mbs =
            sum_measured_metrics(self.snapshot.disks.iter().map(|d| &d.read_bytes_per_sec))
                .map(|b| b / (1024.0 * 1024.0));
        let disk_write_mbs =
            sum_measured_metrics(self.snapshot.disks.iter().map(|d| &d.write_bytes_per_sec))
                .map(|b| b / (1024.0 * 1024.0));
        let disk_total_str = match (disk_read_mbs, disk_write_mbs) {
            (Some(r), Some(w)) => format!("{:.1} MB/s", r + w),
            (Some(r), None) => format!("{r:.1} MB/s"),
            (None, Some(w)) => format!("{w:.1} MB/s"),
            (None, None) => "N/A".to_string(),
        };
        let net_down_mbps =
            sum_measured_metrics(self.snapshot.networks.iter().map(|n| &n.rx_bytes_per_sec))
                .map(|b| b * 8.0 / 1_000_000.0);
        let net_up_mbps =
            sum_measured_metrics(self.snapshot.networks.iter().map(|n| &n.tx_bytes_per_sec))
                .map(|b| b * 8.0 / 1_000_000.0);
        let net_total_str = match (net_down_mbps, net_up_mbps) {
            (Some(d), Some(u)) => {
                let total = d + u;
                if total < 1.0 {
                    format!("{:.0} KB/s", total * 125.0)
                } else {
                    format!("{total:.1} Mbps")
                }
            }
            _ => "N/A".to_string(),
        };

        let scroll_once = std::mem::take(&mut self.scroll_to_perf_subtab);
        let style_spec = self.style_spec;
        let style_tokens = self.style_tokens;
        let reduced_motion = crate::theme::os_prefers_reduced_motion();
        let sp = &self.snapshot.hardware_telemetry.soc_power;
        let th = &self.snapshot.hardware_telemetry.thermals;
        let tab_labels: Vec<&'static str> =
            PerfSubTab::ALL.iter().map(|t| t.label_for(plat)).collect();
        let mut selected_idx = PerfSubTab::ALL
            .iter()
            .position(|&t| t == self.perf_subtab)
            .unwrap_or(0);

        // Compact top horizontal sub-tab strip (retires inner double sidebar).
        let active_summary = match self.perf_subtab {
            PerfSubTab::Cpu => format!(
                "Total {} · User {} · System {}",
                self.snapshot.system.cpu_percent.format_with_unit(1, "%"),
                self.snapshot
                    .system
                    .cpu_user_percent
                    .format_with_unit(1, "%"),
                self.snapshot
                    .system
                    .cpu_kernel_percent
                    .format_with_unit(1, "%"),
            ),
            PerfSubTab::Memory => format!(
                "{} ({})",
                format_metric_bytes(&self.snapshot.system.mem_used_bytes),
                self.snapshot
                    .system
                    .mem_used_percent
                    .format_with_unit(0, "%"),
            ),
            PerfSubTab::Disks => disk_total_str.clone(),
            PerfSubTab::Network => net_total_str.clone(),
            PerfSubTab::Gpu => self
                .snapshot
                .system
                .gpu_utilization_percent
                .format_with_unit(1, "%"),
            PerfSubTab::Npu => match sp.ane_active_residency_percent.reading {
                MetricReading::Measured { .. } => {
                    sp.ane_active_residency_percent.format_with_unit(1, "%")
                }
                _ => sp.ane_watts.format_with_unit(2, "W"),
            },
            PerfSubTab::Energy => sp.package_watts.format_with_unit(1, "W"),
            PerfSubTab::Thermals => th.max_die_celsius.format_with_unit(1, "°C"),
        };

        ui.horizontal_wrapped(|ui| {
            let changed = kit_sub_tab_strip(
                ui,
                "perf_top_subtabs",
                view_motion_key(GuiView::Dest(Destination::Performance)),
                &tab_labels,
                &mut selected_idx,
                style_spec,
                &style_tokens,
                reduced_motion,
            );
            if changed && let Some(&next_tab) = PerfSubTab::ALL.get(selected_idx) {
                self.perf_subtab = next_tab;
                self.scroll_to_perf_subtab = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                kit_status_pill(
                    ui,
                    &active_summary,
                    StatusTone::Accent,
                    style_spec,
                    &style_tokens,
                );
            });
        });
        ui.add_space(SPACE_SM);

        let content_h = (ui.available_height() - 4.0).max(220.0);
        let detail_w = ui.available_width().max(260.0);
        let mut detail_scroll = egui::ScrollArea::vertical()
            .id_salt("perf_detail_canvas_scroll")
            .max_height(content_h)
            .auto_shrink([false, false]);
        if scroll_once {
            detail_scroll = detail_scroll.vertical_scroll_offset(0.0);
        }
        detail_scroll.show(ui, |ui| {
            ui.set_min_width((detail_w - 6.0).max(240.0));
            self.draw_performance_detail_pane(
                ui,
                self.perf_subtab,
                scroll_once,
                accent,
                disk_read_mbs,
                disk_write_mbs,
                net_down_mbps,
                net_up_mbps,
            );
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_performance_detail_pane(
        &mut self,
        ui: &mut egui::Ui,
        subtab: PerfSubTab,
        scroll_once: bool,
        accent: Color32,
        disk_read_mbs: Option<f64>,
        disk_write_mbs: Option<f64>,
        net_down_mbps: Option<f64>,
        net_up_mbps: Option<f64>,
    ) {
        let plat = HostPlatform::current();
        let sp = &self.snapshot.hardware_telemetry.soc_power;
        let th = &self.snapshot.hardware_telemetry.thermals;
        let hw = self.platform_cache.ensure_hardware().clone();

        match subtab {
            PerfSubTab::Cpu => {
                let latest_user = self
                    .perf_cpu_user_history
                    .samples
                    .back()
                    .and_then(|s| s.value);
                let latest_sys = self
                    .perf_cpu_sys_history
                    .samples
                    .back()
                    .and_then(|s| s.value);
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    self.snapshot.system.cpu_percent.provenance.source,
                    "Mach + IOReport",
                );

                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Processor Telemetry (CPU)",
                        "Real-time CPU utilization across all logical cores with 4-band non-linear history.",
                        prov_badge,
                        accent,
                    );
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
                                latest_user.map_or_else(
                                    || self
                                        .snapshot
                                        .system
                                        .cpu_user_percent
                                        .format_with_unit(1, "%"),
                                    |v| format!("{v:.1}%")
                                )
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "System: {}",
                                latest_sys.map_or_else(
                                    || self
                                        .snapshot
                                        .system
                                        .cpu_kernel_percent
                                        .format_with_unit(1, "%"),
                                    |v| format!("{v:.1}%")
                                )
                            ),
                            hig_red(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "Load Avg: {} / {} / {}",
                                self.snapshot.system.load_avg_1m.format_with_unit(2, ""),
                                self.snapshot.system.load_avg_5m.format_with_unit(2, ""),
                                self.snapshot.system.load_avg_15m.format_with_unit(2, "")
                            ),
                            hig_gray(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Processes: {}", self.snapshot.processes.len()),
                            hig_green(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let cpu_series = [
                        ("Total CPU", accent, &self.app.cpu_history),
                        (
                            "User",
                            Color32::from_rgb(10, 132, 255),
                            &self.perf_cpu_user_history,
                        ),
                        (
                            "System",
                            Color32::from_rgb(255, 69, 58),
                            &self.perf_cpu_sys_history,
                        ),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &cpu_series,
                        accent,
                        160.0,
                        true,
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
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                // Apple M6 3-tier / cluster core topology summary
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let levels = if !self.snapshot.system.perf_levels.is_empty() {
                        self.snapshot.system.perf_levels.as_slice()
                    } else {
                        hw.perf_levels.as_slice()
                    };
                    let topo_summary = if !levels.is_empty() {
                        format_perf_levels(levels)
                    } else {
                        format!(
                            "{}P + {}E",
                            self.snapshot.system.performance_core_count,
                            self.snapshot.system.efficiency_core_count
                        )
                    };
                    hig_card_header_with_pill(
                        ui,
                        "Core Topology & Cluster Activity",
                        &format!("{} ({topo_summary})", hw.chip_model),
                        if levels.len() >= 3 {
                            "3-Tier Topology"
                        } else {
                            "Cluster Topology"
                        },
                        hig_blue(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if !levels.is_empty() {
                            for (i, lvl) in levels.iter().enumerate() {
                                let col = match i {
                                    0 => hig_purple(ui),
                                    1 => hig_blue(ui),
                                    _ => hig_green(ui),
                                };
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "{} {} ({} logical)",
                                        lvl.physical_cores, lvl.name, lvl.logical_cores
                                    ),
                                    col,
                                );
                            }
                        } else {
                            hig_status_pill(
                                ui,
                                &format!(
                                    "{} Performance",
                                    self.snapshot.system.performance_core_count
                                ),
                                hig_blue(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "{} Efficiency",
                                    self.snapshot.system.efficiency_core_count
                                ),
                                hig_green(ui),
                            );
                        }
                        if plat.is_macos() {
                            hig_status_pill(
                                ui,
                                &format!(
                                    "P-Cluster: {} ({})",
                                    sp.p_cluster_mhz.format_with_unit(0, "MHz"),
                                    sp.p_cluster_active_residency_percent
                                        .format_with_unit(1, "%")
                                ),
                                hig_blue(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "E-Cluster: {} ({})",
                                    sp.e_cluster_mhz.format_with_unit(0, "MHz"),
                                    sp.e_cluster_active_residency_percent
                                        .format_with_unit(1, "%")
                                ),
                                hig_green(ui),
                            );
                        }
                    });
                    ui.add_space(SPACE_SM);

                    if self.snapshot.system.cores.is_empty() {
                        ui.label("Per-core processor telemetry is pending warm-up.");
                    } else {
                        let avail_w = ui.available_width();
                        let core_cols = ((avail_w + 10.0) / 172.0).floor().clamp(2.0, 5.0) as usize;
                        egui::Grid::new("per_core_grid")
                            .num_columns(core_cols)
                            .spacing([10.0, 10.0])
                            .show(ui, |ui| {
                                for (idx, core) in self.snapshot.system.cores.iter().enumerate() {
                                    let (cluster_tag, cluster_col) = match core.class {
                                        LogicalProcessorClass::Efficiency => {
                                            ("Efficiency", hig_green(ui))
                                        }
                                        LogicalProcessorClass::Performance => {
                                            ("Performance", hig_blue(ui))
                                        }
                                        LogicalProcessorClass::Unknown => ("Core", hig_gray(ui)),
                                    };
                                    let pct_opt = measured_opt(&core.total_percent);
                                    let pct_frac =
                                        (pct_opt.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
                                    let pct_text = core.total_percent.format_with_unit(1, "%");
                                    let val_col = if pct_opt.is_some_and(|v| v >= 85.0) {
                                        hig_red(ui)
                                    } else if pct_opt.is_some_and(|v| v >= 55.0) {
                                        hig_amber(ui)
                                    } else {
                                        cluster_col
                                    };

                                    crate::desktop_views::hig_inner_tile(ui, SPACE_MD, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_min_width(134.0);
                                            ui.set_max_width(160.0);
                                            ui.horizontal(|ui| {
                                                let (badge_txt, badge_tone) = match core.class {
                                                    LogicalProcessorClass::Efficiency => (
                                                        format!("E{}", core.core_index),
                                                        StatusTone::Healthy,
                                                    ),
                                                    LogicalProcessorClass::Performance => (
                                                        format!("P{}", core.core_index),
                                                        StatusTone::Info,
                                                    ),
                                                    LogicalProcessorClass::Unknown => (
                                                        format!("C{}", core.core_index),
                                                        StatusTone::Neutral,
                                                    ),
                                                };
                                                kit_status_pill(
                                                    ui,
                                                    &badge_txt,
                                                    badge_tone,
                                                    self.style_spec,
                                                    &self.style_tokens,
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&pct_text)
                                                                .font(FontId::monospace(TEXT_BODY))
                                                                .strong()
                                                                .color(val_col),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(SPACE_XS);
                                            kit_meter(
                                                ui,
                                                126.0,
                                                7.0,
                                                pct_frac,
                                                val_col,
                                                self.style_spec,
                                                &self.style_tokens,
                                            );
                                            ui.label(
                                                RichText::new(cluster_tag)
                                                    .font(FontId::proportional(TEXT_CAPTION))
                                                    .color(self.style_tokens.text_muted),
                                            );
                                            if let Some(spark) = self
                                                .perf_core_sparklines
                                                .get(core.core_index as usize)
                                            {
                                                ui.add_space(SPACE_XS);
                                                draw_inline_sparkline(
                                                    ui,
                                                    spark,
                                                    true,
                                                    "",
                                                    cluster_col,
                                                );
                                            }
                                        });
                                    });
                                    if (idx + 1).is_multiple_of(core_cols) {
                                        ui.end_row();
                                    }
                                }
                            });
                    }
                });
            }

            PerfSubTab::Memory => {
                let mem_pct = measured_opt(&self.snapshot.system.mem_used_percent);
                let (pres_lbl, pres_col) = match mem_pct {
                    Some(m) if m > 88.0 => ("High", hig_red(ui)),
                    Some(m) if m >= 75.0 => ("Moderate", hig_amber(ui)),
                    _ => ("Normal", hig_green(ui)),
                };
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    self.snapshot.system.mem_used_percent.provenance.source,
                    "Mach vm_statistics64",
                );
                let total_b = measured_zero(&self.snapshot.system.mem_total_bytes).max(1.0);
                let active_b = measured_zero(&self.snapshot.system.mem_active_bytes);
                let wired_b = measured_zero(&self.snapshot.system.mem_wired_bytes);
                let comp_b = measured_zero(&self.snapshot.system.mem_compressed_bytes);
                let cached_b = measured_zero(&self.snapshot.system.mem_cached_files_bytes);
                let free_b = measured_zero(&self.snapshot.system.mem_free_bytes);
                let cached_free_b = cached_b + free_b;

                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        if plat.is_macos() {
                            "Unified Memory & Swap Pressure"
                        } else {
                            "Physical Memory & Swap Pressure"
                        },
                        "Physical RAM allocation across apps, kernel wired memory, compression, and disk swap.",
                        prov_badge,
                        hig_blue(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, &format!("Pressure: {pres_lbl}"), pres_col);
                        hig_status_pill(
                            ui,
                            &format!(
                                "Used: {} ({})",
                                format_metric_bytes(&self.snapshot.system.mem_used_bytes),
                                self.snapshot
                                    .system
                                    .mem_used_percent
                                    .format_with_unit(1, "%")
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Total RAM: {}", format_bytes(total_b as u64)),
                            hig_gray(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "Swap: {} / {}",
                                format_metric_bytes(&self.snapshot.system.swap_used_bytes),
                                format_metric_bytes(&self.snapshot.system.swap_total_bytes)
                            ),
                            hig_amber(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let mem_segs = [
                        ("App Memory", active_b, hig_blue(ui)),
                        ("Wired", wired_b, hig_amber(ui)),
                        ("Compressed", comp_b, hig_purple(ui)),
                        ("Cached / Free", cached_free_b, hig_green(ui)),
                    ];
                    draw_stacked_bar(ui, ui.available_width(), 18.0, 5, &mem_segs, total_b);
                    ui.add_space(SPACE_SM);
                    let mem_series = [("Memory Used %", hig_blue(ui), &self.perf_mem_history)];
                    draw_multi_series_history_canvas(
                        ui,
                        "",
                        &mem_series,
                        accent,
                        155.0,
                        true,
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
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Memory Allocation Breakdown",
                        "Live page-pool accounting and swap usage.",
                        accent,
                    );
                    let rows = [
                        (
                            "Active / App Memory",
                            format_bytes(active_b as u64),
                            active_b / total_b,
                            hig_blue(ui),
                        ),
                        (
                            "Wired (Kernel / Unpageable)",
                            format_bytes(wired_b as u64),
                            wired_b / total_b,
                            hig_amber(ui),
                        ),
                        (
                            "Compressed",
                            format_bytes(comp_b as u64),
                            comp_b / total_b,
                            hig_purple(ui),
                        ),
                        (
                            "Cached Files",
                            format_bytes(cached_b as u64),
                            cached_b / total_b,
                            hig_green(ui),
                        ),
                        (
                            "Free Pages",
                            format_bytes(free_b as u64),
                            free_b / total_b,
                            hig_gray(ui),
                        ),
                    ];
                    egui::Grid::new("perf_mem_breakdown_grid")
                        .num_columns(4)
                        .striped(true)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Pool").strong());
                            ui.label(RichText::new("Size").strong());
                            ui.label(RichText::new("Share").strong());
                            ui.label(RichText::new("Bar").strong());
                            ui.end_row();
                            for (name, val, frac, col) in rows {
                                ui.label(name);
                                ui.label(RichText::new(val).strong());
                                ui.label(format!("{:.1}%", (frac * 100.0).clamp(0.0, 100.0)));
                                draw_hig_progress_bar(
                                    ui,
                                    130.0,
                                    7.0,
                                    frac.clamp(0.0, 1.0) as f32,
                                    col,
                                );
                                ui.end_row();
                            }
                            ui.label("Swap Used / Total");
                            ui.label(format!(
                                "{} / {}",
                                format_metric_bytes(&self.snapshot.system.swap_used_bytes),
                                format_metric_bytes(&self.snapshot.system.swap_total_bytes)
                            ));
                            ui.label(
                                self.snapshot
                                    .system
                                    .swap_used_percent
                                    .format_with_unit(1, "%"),
                            );
                            ui.label(format!(
                                "Pressure: {}",
                                self.snapshot
                                    .system
                                    .system_pressure_percent
                                    .format_with_unit(1, "%")
                            ));
                            ui.end_row();
                        });
                });
            }

            PerfSubTab::Disks => {
                let prov_badge = self
                    .snapshot
                    .disks
                    .first()
                    .map_or("IOKit BlockStorage", |d| {
                        provenance_badge_label(
                            &self.snapshot,
                            d.read_bytes_per_sec.provenance.source,
                            "IOKit BlockStorage",
                        )
                    });
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Storage & Disk I/O",
                        "Aggregate block storage read/write throughput, per-device IOPS, and volume capacity.",
                        prov_badge,
                        hig_amber(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Read: {:.1} MB/s", disk_read_mbs.unwrap_or(0.0)),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Write: {:.1} MB/s", disk_write_mbs.unwrap_or(0.0)),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Devices: {}", self.snapshot.disks.len()),
                            hig_gray(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let disk_series = [
                        ("Disk Read", hig_blue(ui), &self.perf_disk_read_history),
                        ("Disk Write", hig_amber(ui), &self.perf_disk_write_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "Disk Throughput (MB/s)",
                        &disk_series,
                        accent,
                        155.0,
                        true,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        " MB/s",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Block Devices & Volumes",
                        "Live per-device throughput counters and SMART/mount metadata.",
                        accent,
                    );
                    if self.snapshot.disks.is_empty() && self.storage_inspector.is_empty() {
                        ui.label("No active storage device telemetry in snapshot.");
                    } else if !self.snapshot.disks.is_empty() {
                        egui::ScrollArea::horizontal()
                            .id_salt("perf_disks_table_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("perf_disks_table")
                                    .num_columns(6)
                                    .striped(true)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Device").strong());
                                        ui.label(RichText::new("Read / s").strong());
                                        ui.label(RichText::new("Write / s").strong());
                                        ui.label(RichText::new("Total Read / Write").strong());
                                        ui.label(RichText::new("Total Ops (R/W)").strong());
                                        ui.label(RichText::new("Root Used").strong());
                                        ui.end_row();
                                        for d in &self.snapshot.disks {
                                            ui.label(RichText::new(d.bsd_name.as_str()).strong());
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&d.read_bytes_per_sec)
                                            ));
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&d.write_bytes_per_sec)
                                            ));
                                            ui.label(format!(
                                                "{} / {}",
                                                format_metric_bytes(&d.read_bytes_total),
                                                format_metric_bytes(&d.write_bytes_total)
                                            ));
                                            ui.label(format!(
                                                "{} / {}",
                                                d.read_ops_total.format_with_unit(0, ""),
                                                d.write_ops_total.format_with_unit(0, "")
                                            ));
                                            ui.label(d.root_used_percent.format_with_unit(1, "%"));
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                    if !self.storage_inspector.is_empty() {
                        ui.add_space(SPACE_SM);
                        egui::ScrollArea::horizontal()
                            .id_salt("perf_storage_insp_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("perf_storage_insp_grid")
                                    .num_columns(5)
                                    .striped(true)
                                    .spacing([14.0, 5.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Model").strong());
                                        ui.label(RichText::new("Protocol").strong());
                                        ui.label(RichText::new("SMART").strong());
                                        ui.label(RichText::new("Mount").strong());
                                        ui.label(RichText::new("Free / Total").strong());
                                        ui.end_row();
                                        for dev in &self.storage_inspector {
                                            ui.label(format!(
                                                "{} [{}]",
                                                dev.model_name, dev.bsd_name
                                            ));
                                            ui.label(dev.protocol.as_str());
                                            let smart_col = if dev
                                                .smart_status
                                                .eq_ignore_ascii_case("verified")
                                                || dev.smart_status.eq_ignore_ascii_case("ok")
                                            {
                                                hig_green(ui)
                                            } else {
                                                hig_gray(ui)
                                            };
                                            hig_status_pill(
                                                ui,
                                                dev.smart_status.as_str(),
                                                smart_col,
                                            );
                                            ui.label(dev.mount_point.as_deref().unwrap_or("-"));
                                            ui.label(format!(
                                                "{} / {}",
                                                format_bytes(dev.available_bytes),
                                                format_bytes(dev.total_bytes)
                                            ));
                                            ui.end_row();
                                        }
                                    });
                            });
                    } else if !self.platform_cache.volumes.is_empty() {
                        ui.add_space(SPACE_SM);
                        for v in self.platform_cache.volumes.iter().take(6) {
                            ui.label(format!(
                                "Mount {} ({}): {} free / {}",
                                v.mount_point,
                                v.filesystem,
                                format_metric_bytes(&v.available_bytes),
                                format_metric_bytes(&v.total_bytes)
                            ));
                        }
                    }
                });
            }

            PerfSubTab::Network => {
                let prov_badge = self
                    .snapshot
                    .networks
                    .first()
                    .map_or("sysctl / if_data", |n| {
                        provenance_badge_label(
                            &self.snapshot,
                            n.rx_bytes_per_sec.provenance.source,
                            "sysctl / if_data",
                        )
                    });
                let primary_ip = self
                    .platform_cache
                    .primary_ip
                    .as_deref()
                    .unwrap_or("Unavailable");
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Network Interfaces & Bandwidth",
                        "Live receive/transmit throughput and cumulative packet counters per interface.",
                        prov_badge,
                        hig_green(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Download: {:.2} Mbps", net_down_mbps.unwrap_or(0.0)),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Upload: {:.2} Mbps", net_up_mbps.unwrap_or(0.0)),
                            hig_purple(ui),
                        );
                        hig_status_pill(ui, &format!("Primary IP: {primary_ip}"), hig_blue(ui));
                        hig_status_pill(
                            ui,
                            &format!("Interfaces: {}", self.snapshot.networks.len()),
                            hig_gray(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let net_series = [
                        ("Net Down", hig_green(ui), &self.perf_net_down_history),
                        ("Net Up", hig_purple(ui), &self.perf_net_up_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "Network Throughput (Mbps)",
                        &net_series,
                        accent,
                        155.0,
                        true,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        " Mbps",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Per-Interface Breakdown",
                        "Live transfer rates and cumulative byte totals.",
                        accent,
                    );
                    if self.snapshot.networks.is_empty() {
                        ui.label("No active network interface telemetry in snapshot.");
                    } else {
                        let first_active_iface = self
                            .snapshot
                            .networks
                            .iter()
                            .find(|n| {
                                !n.interface.starts_with("lo")
                                    && (measured_zero(&n.rx_bytes_total) > 0.0
                                        || measured_zero(&n.tx_bytes_total) > 0.0)
                            })
                            .map(|n| n.interface.as_str());
                        egui::ScrollArea::horizontal()
                            .id_salt("perf_net_table_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("perf_net_table")
                                    .num_columns(6)
                                    .striped(true)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Interface").strong());
                                        ui.label(RichText::new("Address").strong());
                                        ui.label(RichText::new("RX / sec").strong());
                                        ui.label(RichText::new("TX / sec").strong());
                                        ui.label(RichText::new("Total RX").strong());
                                        ui.label(RichText::new("Total TX").strong());
                                        ui.end_row();
                                        for net in &self.snapshot.networks {
                                            let ip_display = if net.interface.starts_with("lo") {
                                                "127.0.0.1"
                                            } else if first_active_iface
                                                == Some(net.interface.as_str())
                                            {
                                                self.platform_cache
                                                    .primary_ip
                                                    .as_deref()
                                                    .unwrap_or("-")
                                            } else {
                                                "-"
                                            };
                                            ui.label(
                                                RichText::new(net.interface.as_str()).strong(),
                                            );
                                            ui.label(ip_display);
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&net.rx_bytes_per_sec)
                                            ));
                                            ui.label(format!(
                                                "{}/s",
                                                format_metric_bytes(&net.tx_bytes_per_sec)
                                            ));
                                            ui.label(format_metric_bytes(&net.rx_bytes_total));
                                            ui.label(format_metric_bytes(&net.tx_bytes_total));
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                });
            }

            PerfSubTab::Gpu => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    self.snapshot
                        .system
                        .gpu_utilization_percent
                        .provenance
                        .source,
                    "IOReport GPU",
                );
                let gpu_cores_str = hw.gpu_cores.map_or_else(
                    || {
                        self.snapshot
                            .system
                            .gpu_core_count
                            .format_with_unit(0, " cores")
                    },
                    |c| format!("{c} cores"),
                );
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Graphics Processor (GPU)",
                        &format!("{} ({gpu_cores_str})", self.snapshot.system.gpu_model),
                        prov_badge,
                        hig_purple(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Utilization: {}",
                                self.snapshot
                                    .system
                                    .gpu_utilization_percent
                                    .format_with_unit(1, "%")
                            ),
                            hig_purple(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("Clock: {}", sp.gpu_clock_mhz.format_with_unit(0, "MHz")),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("GPU Power: {}", sp.gpu_watts.format_with_unit(2, "W")),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!(
                                "In-Use VRAM: {}",
                                format_metric_bytes(&self.snapshot.system.gpu_in_use_memory_bytes)
                            ),
                            hig_blue(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let gpu_series = [
                        ("GPU Active %", hig_purple(ui), "%", &self.perf_gpu_history),
                        (
                            "GPU Power",
                            hig_amber(ui),
                            " W",
                            &self.perf_gpu_watts_history,
                        ),
                    ];
                    draw_multi_series_history_canvas_with_units(
                        ui,
                        "",
                        &gpu_series,
                        accent,
                        160.0,
                        true,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "GPU Hardware & Telemetry Provenance",
                        "Accelerator memory residency, clock, and media engine block activity.",
                        accent,
                    );
                    egui::Grid::new("perf_gpu_details_grid")
                        .num_columns(2)
                        .striped(true)
                        .spacing([18.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Adapter Model");
                            ui.label(
                                RichText::new(self.snapshot.system.gpu_model.as_str()).strong(),
                            );
                            ui.end_row();
                            ui.label("Shader / Execution Cores");
                            ui.label(&gpu_cores_str);
                            ui.end_row();
                            ui.label("Memory In-Use / Allocated");
                            ui.label(format!(
                                "{} / {}",
                                format_metric_bytes(&self.snapshot.system.gpu_in_use_memory_bytes),
                                format_metric_bytes(&self.snapshot.system.gpu_alloc_memory_bytes)
                            ));
                            ui.end_row();
                            ui.label("Telemetry Source");
                            ui.label(
                                self.snapshot.source_name(
                                    self.snapshot
                                        .system
                                        .gpu_utilization_percent
                                        .provenance
                                        .source,
                                ),
                            );
                            ui.end_row();
                        });
                    if !sp.media_blocks.is_empty() {
                        ui.add_space(SPACE_SM);
                        ui.label(RichText::new("Media Engine Blocks").strong());
                        ui.horizontal_wrapped(|ui| {
                            for block in &sp.media_blocks {
                                hig_status_pill(
                                    ui,
                                    &format!(
                                        "{}: {}",
                                        block.label,
                                        block.active_residency_percent.format_with_unit(1, "%")
                                    ),
                                    hig_blue(ui),
                                );
                            }
                        });
                    }
                });
            }

            PerfSubTab::Npu => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    sp.ane_active_residency_percent.provenance.source,
                    "IOReport ANE",
                );
                let residency_opt = measured_opt(&sp.ane_active_residency_percent);
                let watts_opt = measured_opt(&sp.ane_watts);
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        if plat.is_macos() {
                            "Apple Neural Engine (ANE)"
                        } else {
                            "Neural Processing Unit (NPU)"
                        },
                        "Dedicated matrix accelerator residency and power draw for on-device ML workloads.",
                        prov_badge,
                        hig_blue(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!(
                                "Residency: {}",
                                sp.ane_active_residency_percent.format_with_unit(1, "%")
                            ),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("ANE Power: {}", sp.ane_watts.format_with_unit(2, "W")),
                            hig_amber(ui),
                        );
                        let state_lbl = match (residency_opt, watts_opt) {
                            (Some(r), _) if r > 0.5 => ("Active", hig_green(ui)),
                            (_, Some(w)) if w > 0.05 => ("Active", hig_green(ui)),
                            (Some(_), _) | (_, Some(_)) => ("Idle", hig_gray(ui)),
                            (None, None) => ("Unavailable", hig_amber(ui)),
                        };
                        hig_status_pill(ui, state_lbl.0, state_lbl.1);
                    });
                    ui.add_space(SPACE_SM);
                    let npu_series = [
                        ("ANE Residency %", hig_blue(ui), "%", &self.perf_npu_history),
                        (
                            "ANE Power",
                            hig_amber(ui),
                            " W",
                            &self.perf_ane_watts_history,
                        ),
                    ];
                    draw_multi_series_history_canvas_with_units(
                        ui,
                        "",
                        &npu_series,
                        accent,
                        160.0,
                        true,
                        48,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        "%",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Neural Engine Telemetry Status",
                        "Honest hardware reporting when idle or unsupported.",
                        accent,
                    );
                    match (residency_opt, watts_opt) {
                        (None, None) => {
                            ui.label(
                                RichText::new("ANE / NPU telemetry is unavailable on this host or requires IOReport entitlements.")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        (r, w) if r.unwrap_or(0.0) <= 0.1 && w.unwrap_or(0.0) <= 0.05 => {
                            ui.label(
                                RichText::new("The Neural Engine is currently idle (0% active workload). Residency and power rise when CoreML or Metal ML inference runs.")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                        _ => {
                            ui.label(format!(
                                "ANE active at {} drawing {}.",
                                sp.ane_active_residency_percent.format_with_unit(1, "%"),
                                sp.ane_watts.format_with_unit(2, "W")
                            ));
                        }
                    }
                });
            }

            PerfSubTab::Energy => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    sp.package_watts.provenance.source,
                    "IOReport Energy",
                );
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Energy & Power Rails",
                        "Package, CPU, GPU, ANE, and DRAM power draw from IOReport energy model channels.",
                        prov_badge,
                        hig_amber(ui),
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Package: {}", sp.package_watts.format_with_unit(1, "W")),
                            hig_red(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("CPU: {}", sp.cpu_watts.format_with_unit(1, "W")),
                            hig_blue(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("GPU: {}", sp.gpu_watts.format_with_unit(1, "W")),
                            hig_green(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("ANE: {}", sp.ane_watts.format_with_unit(2, "W")),
                            hig_amber(ui),
                        );
                        hig_status_pill(
                            ui,
                            &format!("DRAM: {}", sp.dram_watts.format_with_unit(1, "W")),
                            hig_purple(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let energy_series = [
                        ("Package W", hig_red(ui), &self.perf_pkg_watts_history),
                        ("CPU W", hig_blue(ui), &self.perf_cpu_watts_history),
                        ("GPU W", hig_green(ui), &self.perf_gpu_watts_history),
                        ("ANE W", hig_amber(ui), &self.perf_ane_watts_history),
                        ("DRAM W", hig_purple(ui), &self.perf_dram_watts_history),
                    ];
                    draw_multi_series_history_canvas(
                        ui,
                        "SoC Power Rails (Watts)",
                        &energy_series,
                        accent,
                        160.0,
                        true,
                        42,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        100.0,
                        " W",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Power Rail & DVFS Clock Breakdown",
                        "Instantaneous rail power draw and active DVFS clock frequencies.",
                        accent,
                    );
                    let max_rail_w = measured_zero(&sp.package_watts)
                        .max(
                            measured_zero(&sp.cpu_watts)
                                + measured_zero(&sp.gpu_watts)
                                + measured_zero(&sp.ane_watts)
                                + measured_zero(&sp.dram_watts),
                        )
                        .max(measured_zero(&sp.system_power_in_watts))
                        .max(20.0);
                    draw_power_rail_row(ui, "CPU Rail", &sp.cpu_watts, max_rail_w, hig_blue(ui));
                    draw_power_rail_row(ui, "GPU Rail", &sp.gpu_watts, max_rail_w, hig_green(ui));
                    if plat.is_macos() {
                        draw_power_rail_row(
                            ui,
                            "ANE Rail",
                            &sp.ane_watts,
                            max_rail_w,
                            hig_amber(ui),
                        );
                    }
                    draw_power_rail_row(
                        ui,
                        "DRAM Rail",
                        &sp.dram_watts,
                        max_rail_w,
                        hig_purple(ui),
                    );
                    draw_power_rail_row(
                        ui,
                        "Package Total",
                        &sp.package_watts,
                        max_rail_w,
                        hig_red(ui),
                    );
                    draw_power_rail_row(
                        ui,
                        "System Power In",
                        &sp.system_power_in_watts,
                        max_rail_w,
                        accent,
                    );
                    if plat.is_macos() {
                        ui.add_space(SPACE_SM);
                        ui.horizontal_wrapped(|ui| {
                            hig_status_pill(
                                ui,
                                &format!(
                                    "P-Cluster: {}",
                                    sp.p_cluster_mhz.format_with_unit(0, "MHz")
                                ),
                                hig_blue(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "E-Cluster: {}",
                                    sp.e_cluster_mhz.format_with_unit(0, "MHz")
                                ),
                                hig_green(ui),
                            );
                            hig_status_pill(
                                ui,
                                &format!(
                                    "SoC Floor Residency: {}",
                                    sp.soc_floor_residency_percent.format_with_unit(1, "%")
                                ),
                                hig_gray(ui),
                            );
                        });
                    }
                });
            }

            PerfSubTab::Thermals => {
                let prov_badge = provenance_badge_label(
                    &self.snapshot,
                    th.max_die_celsius.provenance.source,
                    "AppleSMC",
                );
                let die_c = measured_opt(&th.max_die_celsius);
                let die_col = match die_c {
                    Some(t) if t > 85.0 => hig_red(ui),
                    Some(t) if t >= 65.0 => hig_amber(ui),
                    Some(_) => hig_green(ui),
                    None => hig_gray(ui),
                };
                let pressure_lbl = match measured_opt(&th.warning_level) {
                    Some(v) if v >= 3.0 => ("Critical", hig_red(ui)),
                    Some(v) if v >= 2.0 => ("Heavy", hig_red(ui)),
                    Some(v) if v >= 1.0 => ("Moderate", hig_amber(ui)),
                    Some(_) => ("Nominal", hig_green(ui)),
                    None => ("Unavailable", hig_gray(ui)),
                };
                let header_card = hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header_with_pill(
                        ui,
                        "Thermals & Cooling",
                        "Die thermal sensors, OS thermal pressure state, and cooling telemetry.",
                        prov_badge,
                        die_col,
                    );
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(
                            ui,
                            &format!("Max Die: {}", th.max_die_celsius.format_with_unit(1, "°C")),
                            die_col,
                        );
                        hig_status_pill(
                            ui,
                            &format!("Thermal Pressure: {}", pressure_lbl.0),
                            pressure_lbl.1,
                        );
                        hig_status_pill(
                            ui,
                            &format!("Sensors: {}", th.sensors.len()),
                            hig_gray(ui),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    let therm_series = [("Max Die Temp", die_col, &self.perf_thermal_history)];
                    draw_multi_series_history_canvas(
                        ui,
                        "Peak Die Temperature (°C)",
                        &therm_series,
                        accent,
                        155.0,
                        true,
                        44,
                        true,
                        self.app.theme.smooth_graph_curves,
                        self.app.theme.visual_bloom,
                        self.app.theme.visual_bloom_level,
                        true,
                        0.0,
                        110.0,
                        " °C",
                    );
                });
                if scroll_once {
                    header_card.response.scroll_to_me(Some(egui::Align::TOP));
                }

                ui.add_space(SPACE_MD);

                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Thermal Sensor Table",
                        "Individual CPU, GPU, SoC, battery, and fan telemetry sensors.",
                        accent,
                    );
                    if th.sensors.is_empty() {
                        ui.label(
                            RichText::new(
                                "No individual SMC/thermal sensors reported in this snapshot.",
                            )
                            .color(ui.visuals().weak_text_color()),
                        );
                    } else {
                        egui::Grid::new("perf_thermal_sensors_grid")
                            .num_columns(3)
                            .striped(true)
                            .spacing([16.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Sensor").strong());
                                ui.label(RichText::new("Reading").strong());
                                ui.label(RichText::new("State").strong());
                                ui.end_row();
                                for sensor in &th.sensors {
                                    let is_fan = sensor.name.to_ascii_lowercase().contains("fan")
                                        || sensor.name.to_ascii_lowercase().contains("rpm");
                                    ui.label(sensor.name.as_str());
                                    if is_fan {
                                        ui.label(
                                            RichText::new(
                                                sensor.celsius.format_with_unit(0, " RPM"),
                                            )
                                            .strong(),
                                        );
                                        hig_status_pill(ui, "Fan", hig_blue(ui));
                                    } else {
                                        let v = measured_opt(&sensor.celsius);
                                        let (lbl, col) = match v {
                                            Some(t) if t > 85.0 => ("Hot", hig_red(ui)),
                                            Some(t) if t >= 65.0 => ("Warm", hig_amber(ui)),
                                            Some(_) => ("Nominal", hig_green(ui)),
                                            None => ("N/A", hig_gray(ui)),
                                        };
                                        ui.label(
                                            RichText::new(sensor.celsius.format_with_unit(1, "°C"))
                                                .strong(),
                                        );
                                        hig_status_pill(ui, lbl, col);
                                    }
                                    ui.end_row();
                                }
                            });
                    }
                });
            }
        }
    }
}
