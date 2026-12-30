#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::shaders::SHADER_BENCHMARK_WGSL;
use crate::style_painters::{SurfacePainter, format_slashed_zero_telemetry};
use crate::theme::spacing::{
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, font_semibold,
};
use crate::views::{Destination, GuiView};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_green, hig_purple, hig_status_pill,
    hig_view_header,
};
use crate::widgets::format::format_unix_timestamp_utc;
use crate::widgets::kit::{
    KitButtonKind, StatusTone, kit_button, kit_meter, kit_segmented_selector, kit_status_pill,
    kit_sub_tab_strip,
};
use crate::widgets::meters::draw_hig_progress_bar;
use crate::widgets::motion::{salted_motion_id, step_odometer, view_motion_key};
use egui::{Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use nexus_automation::now_unix_ms;
use nexus_collectors_macos::system_ops::MacOsUncachedDiskIo;
use nexus_core::{
    DEFAULT_BENCHMARK_DURATION_SECS, DEFAULT_NEXUS_BASELINE, benchmark_ratios, nexus_score,
    run_cpu_suite, six_character_ratio,
};
use nexus_disk::{
    BenchmarkCategory, BenchmarkHistoryStore, default_benchmark_history_path, run_disk_benchmark,
};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

pub(crate) struct BenchmarkUiState {
    pub(crate) running: bool,
    pub(crate) active_suite: String,
    pub(crate) progress: f32,
    pub(crate) status: String,
    pub(crate) cpu_single_mops: f64,
    pub(crate) cpu_multi_mops: f64,
    pub(crate) gpu_compute_gflops: f64,
    pub(crate) gpu_graphics_gflops: f64,
    pub(crate) disk_read_mbps: f64,
    pub(crate) disk_write_mbps: f64,
    pub(crate) net_down_mbps: f64,
    pub(crate) net_up_mbps: f64,
    pub(crate) history: BenchmarkHistoryStore,
}

impl BenchmarkUiState {
    pub(crate) fn empty_redacted() -> Self {
        Self {
            running: false,
            active_suite: "Idle".to_string(),
            progress: 0.0,
            status: "Ready (5.0s per pass)".to_string(),
            cpu_single_mops: 0.0,
            cpu_multi_mops: 0.0,
            gpu_compute_gflops: 0.0,
            gpu_graphics_gflops: 0.0,
            disk_read_mbps: 0.0,
            disk_write_mbps: 0.0,
            net_down_mbps: 0.0,
            net_up_mbps: 0.0,
            history: BenchmarkHistoryStore::default(),
        }
    }

    pub(crate) fn load() -> Self {
        let history = BenchmarkHistoryStore::load(&default_benchmark_history_path());
        let (cpu_l, cpu_r) = history
            .latest(BenchmarkCategory::CPU)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        let (gpu_l, gpu_r) = history
            .latest(BenchmarkCategory::GPU)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        let (disk_l, disk_r) = history
            .latest(BenchmarkCategory::Disk)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        let (net_l, net_r) = history
            .latest(BenchmarkCategory::Internet)
            .map(|e| (e.left, e.right))
            .unwrap_or((0.0, 0.0));
        Self {
            running: false,
            active_suite: "Idle".to_string(),
            progress: 0.0,
            status: "Ready (5.0s per pass)".to_string(),
            cpu_single_mops: cpu_l,
            cpu_multi_mops: cpu_r,
            gpu_compute_gflops: gpu_l,
            gpu_graphics_gflops: gpu_r,
            disk_read_mbps: disk_l,
            disk_write_mbps: disk_r,
            net_down_mbps: net_l,
            net_up_mbps: net_r,
            history,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BenchmarkSubTab {
    #[default]
    OverallScore,
    Cpu,
    Gpu,
    Disk,
    Internet,
}

impl BenchmarkSubTab {
    pub const ALL: [Self; 5] = [
        Self::OverallScore,
        Self::Cpu,
        Self::Gpu,
        Self::Disk,
        Self::Internet,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::OverallScore => "Overall Score",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Disk => "Disk",
            Self::Internet => "Internet",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::OverallScore => {
                "Composite 100-point Nexus baseline across CPU, GPU, and uncached Disk."
            }
            Self::Cpu => "SplitMix64 throughput (5s single-core + 5s multi-core).",
            Self::Gpu => "Offscreen Metal / wgpu compute and graphics shader throughput.",
            Self::Disk => "Uncached sequential I/O (F_NOCACHE + F_FULLFSYNC).",
            Self::Internet => "Live HTTPS transfer throughput (download & upload).",
        }
    }

    pub const fn category(self) -> Option<BenchmarkCategory> {
        match self {
            Self::OverallScore => None,
            Self::Cpu => Some(BenchmarkCategory::CPU),
            Self::Gpu => Some(BenchmarkCategory::GPU),
            Self::Disk => Some(BenchmarkCategory::Disk),
            Self::Internet => Some(BenchmarkCategory::Internet),
        }
    }

    pub fn suites(self) -> Vec<BenchmarkCategory> {
        match self.category() {
            Some(c) => vec![c],
            None => BenchmarkCategory::ALL.to_vec(),
        }
    }
}

impl GuiApp {
    pub(crate) fn draw_benchmarks_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        hig_view_header(
            ui,
            "Hardware Benchmark Studio",
            "Measure processor, graphics, uncached disk, and internet throughput against the 100-point Nexus reference baseline.",
            accent,
        );

        let snapshot_state = {
            let st = self.bench_state.lock().unwrap_or_else(|e| e.into_inner());
            (
                st.running,
                st.active_suite.clone(),
                st.progress,
                st.status.clone(),
                st.cpu_single_mops,
                st.cpu_multi_mops,
                st.gpu_compute_gflops,
                st.gpu_graphics_gflops,
                st.disk_read_mbps,
                st.disk_write_mbps,
                st.net_down_mbps,
                st.net_up_mbps,
            )
        };
        let (
            running,
            active_suite,
            progress,
            status,
            cpu_s,
            cpu_m,
            gpu_c,
            gpu_g,
            disk_r,
            disk_w,
            net_d,
            net_u,
        ) = snapshot_state;

        let raw_6 = [cpu_s, cpu_m, gpu_c, gpu_g, disk_r, disk_w];
        let ratios = benchmark_ratios(&raw_6, &DEFAULT_NEXUS_BASELINE);
        let score = nexus_score(&ratios);
        let mut requested_suites: Option<Vec<BenchmarkCategory>> = None;
        let style_spec = self.style_spec;
        let style_tokens = self.style_tokens;
        let reduced_motion = crate::theme::os_prefers_reduced_motion();
        let view_key = view_motion_key(GuiView::Dest(Destination::Benchmarks));

        // Compact top horizontal sub-tab strip (retires inner double sidebar).
        let tab_labels: [&str; 5] = [
            BenchmarkSubTab::OverallScore.label(),
            BenchmarkSubTab::Cpu.label(),
            BenchmarkSubTab::Gpu.label(),
            BenchmarkSubTab::Disk.label(),
            BenchmarkSubTab::Internet.label(),
        ];
        let mut tab_idx = BenchmarkSubTab::ALL
            .iter()
            .position(|&t| t == self.benchmark_subtab)
            .unwrap_or(0);
        if kit_sub_tab_strip(
            ui,
            "bench_top_subtabs",
            view_key,
            &tab_labels,
            &mut tab_idx,
            style_spec,
            &style_tokens,
            reduced_motion,
        ) && let Some(&next) = BenchmarkSubTab::ALL.get(tab_idx)
        {
            self.benchmark_subtab = next;
            self.bench_history_filter = next.category();
        }
        ui.add_space(SPACE_SM);

        let active_tab = self.benchmark_subtab;
        let suite_col = match active_tab {
            BenchmarkSubTab::OverallScore => accent,
            BenchmarkSubTab::Cpu => hig_blue(ui),
            BenchmarkSubTab::Gpu => hig_purple(ui),
            BenchmarkSubTab::Disk => hig_amber(ui),
            BenchmarkSubTab::Internet => hig_green(ui),
        };

        let content_h = (ui.available_height() - 4.0).max(220.0);
        egui::ScrollArea::vertical()
            .id_salt("bench_detail_scroll")
            .max_height(content_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Hero NexusScore gauge card + Run All Suites / Cancel button-to-progress.
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let odo_id = salted_motion_id(
                        egui::Id::unique("bench_nexus_score_odo"),
                        style_spec.style,
                        view_key,
                        "score",
                    );
                    let dt = ui.input(|i| i.stable_dt);
                    let (score_disp, _) = step_odometer(
                        ui.ctx(),
                        odo_id,
                        score as f32,
                        style_spec.manifest.motion_profile.tab_glide_omega,
                        dt,
                        reduced_motion,
                    );

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("NexusScore")
                                    .font(font_semibold(TEXT_SECTION))
                                    .color(style_tokens.text_secondary),
                            );
                            let score_font = if self.app.theme.effective_instrument_style()
                                == nexus_core::InstrumentStyle::RetroVfd
                            {
                                FontId::new(38.0, FontFamily::Name("led".into()))
                            } else {
                                font_semibold(38.0)
                            };
                            ui.label(
                                RichText::new(format_slashed_zero_telemetry(&format!(
                                    "{score_disp:.0}"
                                )))
                                .font(score_font)
                                .color(style_tokens.text_primary),
                            );
                        });
                        ui.add_space(SPACE_MD);
                        ui.vertical(|ui| {
                            let gauge_w = (ui.available_width() - 180.0).clamp(140.0, 560.0);
                            let (g_rect, _) = ui.allocate_exact_size(
                                Vec2::new(gauge_w, 22.0),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter_at(g_rect);
                            let track = Color32::from_rgba_unmultiplied(
                                style_tokens.border.r(),
                                style_tokens.border.g(),
                                style_tokens.border.b(),
                                80,
                            );
                            painter.rect_filled(g_rect, CornerRadius::same(8), track);
                            let fill_frac =
                                (score.clamp(0, 300) as f32 / 300.0).clamp(0.0, 1.0);
                            if fill_frac > 0.005 {
                                painter.rect_filled(
                                    Rect::from_min_size(
                                        g_rect.min,
                                        Vec2::new(g_rect.width() * fill_frac, g_rect.height()),
                                    ),
                                    CornerRadius::same(8),
                                    hig_green(ui),
                                );
                            }
                            let baseline_x = g_rect.min.x + g_rect.width() * (100.0 / 300.0);
                            painter.line_segment(
                                [
                                    Pos2::new(baseline_x, g_rect.min.y - 3.0),
                                    Pos2::new(baseline_x, g_rect.max.y + 3.0),
                                ],
                                Stroke::new(2.0, hig_amber(ui)),
                            );
                            if fill_frac > 0.01 {
                                let cur_x = g_rect.min.x + g_rect.width() * fill_frac;
                                painter.line_segment(
                                    [
                                        Pos2::new(cur_x, g_rect.min.y - 2.0),
                                        Pos2::new(cur_x, g_rect.max.y + 2.0),
                                    ],
                                    Stroke::new(2.5, Color32::WHITE),
                                );
                            }
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("0")
                                        .font(FontId::monospace(TEXT_CAPTION))
                                        .color(style_tokens.text_muted),
                                );
                                ui.add_space((gauge_w * 0.25).max(12.0));
                                ui.label(
                                    RichText::new("100 Baseline")
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(style_tokens.text_secondary),
                                );
                                ui.add_space((gauge_w * 0.25).max(12.0));
                                ui.label(
                                    RichText::new("300 Max")
                                        .font(FontId::monospace(TEXT_CAPTION))
                                        .color(style_tokens.text_muted),
                                );
                            });
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !running {
                                let btn_lbl = if active_tab == BenchmarkSubTab::OverallScore {
                                    "Run All Suites"
                                } else {
                                    "Run Suite"
                                };
                                if kit_button(
                                    ui,
                                    btn_lbl,
                                    KitButtonKind::Primary,
                                    120.0,
                                    style_spec,
                                    &style_tokens,
                                )
                                .clicked()
                                {
                                    requested_suites = Some(active_tab.suites());
                                }
                            } else if kit_button(
                                ui,
                                "Cancel",
                                KitButtonKind::Destructive,
                                96.0,
                                style_spec,
                                &style_tokens,
                            )
                            .clicked()
                            {
                                self.bench_cancel.store(true, AtomicOrdering::Relaxed);
                            }
                        });
                    });
                    if running {
                        ui.add_space(SPACE_XS);
                        ui.add(
                            egui::ProgressBar::new(progress)
                                .text(format!("{active_suite}: {status}"))
                                .show_percentage(),
                        );
                    }
                });

                ui.add_space(SPACE_SM);

                // 4 Large Suite Cards (4 columns on wide viewports, 2x2 on narrow).
                let suites: [(BenchmarkSubTab, &str, String, &str, f32, Color32); 4] = [
                    (
                        BenchmarkSubTab::Cpu,
                        "CPU",
                        format!("{} Mops/s", six_character_ratio(cpu_m)),
                        "Multi-core throughput",
                        (ratios[1] / 3.0).clamp(0.0, 1.0) as f32,
                        hig_blue(ui),
                    ),
                    (
                        BenchmarkSubTab::Gpu,
                        "GPU",
                        format!("{} GFLOPS", six_character_ratio(gpu_c)),
                        "Compute shader",
                        (ratios[2] / 3.0).clamp(0.0, 1.0) as f32,
                        hig_purple(ui),
                    ),
                    (
                        BenchmarkSubTab::Disk,
                        "Disk",
                        format!("{} MB/s", six_character_ratio(disk_r)),
                        "Sequential read",
                        (ratios[4] / 3.0).clamp(0.0, 1.0) as f32,
                        hig_amber(ui),
                    ),
                    (
                        BenchmarkSubTab::Internet,
                        "Internet",
                        format!("{} Mbps", six_character_ratio(net_d)),
                        "Download speed",
                        (net_d / net_d.max(100.0)).clamp(0.0, 1.0) as f32,
                        hig_green(ui),
                    ),
                ];

                let cols = if ui.available_width() >= 760.0 { 4 } else { 2 };
                for chunk in suites.chunks(cols) {
                    let row_w = ui.available_width();
                    let gap = SPACE_SM;
                    let card_w = ((row_w - gap * (chunk.len().saturating_sub(1) as f32))
                        / (chunk.len() as f32))
                        .max(120.0);
                    let (row_rect, _) =
                        ui.allocate_exact_size(Vec2::new(row_w, 114.0), egui::Sense::hover());
                    let sp = SurfacePainter::new(style_spec, &style_tokens);
                    for (idx, (sub, name, readout, desc, frac, col)) in chunk.iter().enumerate() {
                        let cell = Rect::from_min_size(
                            Pos2::new(row_rect.min.x + idx as f32 * (card_w + gap), row_rect.min.y),
                            Vec2::new(card_w, row_rect.height()),
                        );
                        let resp = ui.interact(
                            cell,
                            egui::Id::unique(("bench_suite_card", *name)),
                            egui::Sense::click(),
                        );
                        if resp.clicked() {
                            self.benchmark_subtab = *sub;
                            self.bench_history_filter = sub.category();
                        }
                        let selected = self.benchmark_subtab == *sub;
                        ui.painter().extend(sp.card_shapes(cell, resp.hovered(), selected));
                        let inner = cell.shrink(12.0);
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        child.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                            paint_bench_suite_icon(ui.painter(), ir, *sub, *col);
                            ui.label(
                                RichText::new(*name)
                                    .font(font_semibold(TEXT_BODY))
                                    .color(style_tokens.text_primary),
                            );
                        });
                        child.add_space(4.0);
                        child.add(
                            egui::Label::new(
                                RichText::new(format_slashed_zero_telemetry(readout))
                                    .font(font_semibold(18.0))
                                    .color(style_tokens.text_primary),
                            )
                            .truncate(),
                        );
                        child.label(
                            RichText::new(*desc)
                                .font(FontId::proportional(TEXT_CAPTION))
                                .color(style_tokens.text_muted),
                        );
                        child.add_space(6.0);
                        let meter_w = child.available_width().max(40.0);
                        kit_meter(
                            &mut child,
                            meter_w,
                            7.0,
                            *frac,
                            *col,
                            style_spec,
                            &style_tokens,
                        );
                    }
                    ui.add_space(SPACE_SM);
                }

                // Active single-suite detail breakdown when not on Overall Score.
                if active_tab != BenchmarkSubTab::OverallScore {
                    hig_card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        hig_card_header(ui, active_tab.label(), active_tab.subtitle(), suite_col);
                        let draw_metric_gauge = |ui: &mut egui::Ui,
                                                 lbl: &str,
                                                 val_str: String,
                                                 ratio: Option<f64>,
                                                 col: Color32| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{lbl}: {val_str}")).strong());
                                if let Some(r) = ratio {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| hig_status_pill(ui, &format!("{r:.2}x ref"), col),
                                    );
                                }
                            });
                            if let Some(r) = ratio {
                                ui.add_space(4.0);
                                draw_hig_progress_bar(
                                    ui,
                                    ui.available_width(),
                                    8.0,
                                    (r / 3.0).clamp(0.0, 1.0) as f32,
                                    col,
                                );
                            }
                        };
                        match active_tab {
                            BenchmarkSubTab::Cpu => {
                                draw_metric_gauge(
                                    ui,
                                    "Single-Core",
                                    format!("{} Mops/s", six_character_ratio(cpu_s)),
                                    Some(ratios[0]),
                                    hig_blue(ui),
                                );
                                ui.add_space(SPACE_SM);
                                draw_metric_gauge(
                                    ui,
                                    "Multi-Core",
                                    format!("{} Mops/s", six_character_ratio(cpu_m)),
                                    Some(ratios[1]),
                                    hig_green(ui),
                                );
                            }
                            BenchmarkSubTab::Gpu => {
                                draw_metric_gauge(
                                    ui,
                                    "Compute Shader",
                                    format!("{} GFLOPS", six_character_ratio(gpu_c)),
                                    Some(ratios[2]),
                                    hig_purple(ui),
                                );
                                ui.add_space(SPACE_SM);
                                draw_metric_gauge(
                                    ui,
                                    "Graphics Raster",
                                    format!("{} GFLOPS", six_character_ratio(gpu_g)),
                                    Some(ratios[3]),
                                    hig_green(ui),
                                );
                            }
                            BenchmarkSubTab::Disk => {
                                draw_metric_gauge(
                                    ui,
                                    "Sequential Read",
                                    format!("{} MB/s", six_character_ratio(disk_r)),
                                    Some(ratios[4]),
                                    hig_amber(ui),
                                );
                                ui.add_space(SPACE_SM);
                                draw_metric_gauge(
                                    ui,
                                    "Sequential Write",
                                    format!("{} MB/s", six_character_ratio(disk_w)),
                                    Some(ratios[5]),
                                    hig_green(ui),
                                );
                            }
                            BenchmarkSubTab::Internet => {
                                let max_net = net_d.max(net_u).max(100.0);
                                draw_metric_gauge(
                                    ui,
                                    "Download",
                                    format!("{} Mbps", six_character_ratio(net_d)),
                                    Some((net_d / max_net) * 3.0),
                                    hig_green(ui),
                                );
                                ui.add_space(SPACE_SM);
                                draw_metric_gauge(
                                    ui,
                                    "Upload",
                                    format!("{} Mbps", six_character_ratio(net_u)),
                                    Some((net_u / max_net) * 3.0),
                                    hig_blue(ui),
                                );
                            }
                            BenchmarkSubTab::OverallScore => {}
                        }
                    });
                    ui.add_space(SPACE_SM);
                }

                // Filterable Recent Benchmark History Table.
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            hig_card_header(
                                ui,
                                "Recent Benchmark History",
                                "Persisted local runs (up to 100 entries per category).",
                                accent,
                            );
                        });
                        if active_tab == BenchmarkSubTab::OverallScore {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mut f_idx = match self.bench_history_filter {
                                    None => 0,
                                    Some(BenchmarkCategory::CPU) => 1,
                                    Some(BenchmarkCategory::GPU) => 2,
                                    Some(BenchmarkCategory::Disk) => 3,
                                    Some(BenchmarkCategory::Internet) => 4,
                                };
                                if kit_segmented_selector(
                                    ui,
                                    "bench_history_filter_seg",
                                    view_key,
                                    &["All", "CPU", "GPU", "Disk", "Internet"],
                                    &mut f_idx,
                                    style_spec,
                                    &style_tokens,
                                    reduced_motion,
                                ) {
                                    self.bench_history_filter = match f_idx {
                                        1 => Some(BenchmarkCategory::CPU),
                                        2 => Some(BenchmarkCategory::GPU),
                                        3 => Some(BenchmarkCategory::Disk),
                                        4 => Some(BenchmarkCategory::Internet),
                                        _ => None,
                                    };
                                }
                            });
                        }
                    });
                    let effective_filter = match active_tab.category() {
                        Some(cat) => Some(cat),
                        None => self.bench_history_filter,
                    };
                    let st = self.bench_state.lock().unwrap_or_else(|e| e.into_inner());
                    let cats_to_show: &[BenchmarkCategory] = match effective_filter {
                        Some(c) => std::slice::from_ref(match c {
                            BenchmarkCategory::CPU => &BenchmarkCategory::CPU,
                            BenchmarkCategory::GPU => &BenchmarkCategory::GPU,
                            BenchmarkCategory::Disk => &BenchmarkCategory::Disk,
                            BenchmarkCategory::Internet => &BenchmarkCategory::Internet,
                        }),
                        None => &BenchmarkCategory::ALL,
                    };
                    let mut rows: Vec<(BenchmarkCategory, i64, f64, f64, Option<f64>, String)> =
                        Vec::new();
                    for &cat in cats_to_show {
                        let entries = st.history.entries(cat);
                        for (idx, e) in entries.iter().take(15).enumerate() {
                            let delta_pct = entries.get(idx + 1).and_then(|prev| {
                                if prev.left > 0.0 && prev.left.is_finite() && e.left.is_finite() {
                                    Some(((e.left - prev.left) / prev.left) * 100.0)
                                } else {
                                    None
                                }
                            });
                            rows.push((cat, e.recorded_at, e.left, e.right, delta_pct, e.note.clone()));
                        }
                    }
                    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
                    rows.truncate(25);
                    if rows.is_empty() {
                        ui.label(
                            RichText::new("No saved benchmark runs yet. Click Run All Suites above to record baseline history.")
                                .color(style_tokens.text_muted),
                        );
                    } else {
                        egui::ScrollArea::horizontal()
                            .id_salt("bench_history_table_scroll")
                            .show(ui, |ui| {
                                egui::Grid::new("bench_history_table")
                                    .num_columns(6)
                                    .striped(true)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Date").strong());
                                        ui.label(RichText::new("Suite").strong());
                                        ui.label(RichText::new("Primary").strong());
                                        ui.label(RichText::new("Secondary").strong());
                                        ui.label(RichText::new("Change").strong());
                                        ui.label(RichText::new("Note").strong());
                                        ui.end_row();
                                        for (cat, ts, left, right, delta, note) in rows {
                                            let (cat_lbl, cat_col, p_unit, s_unit) = match cat {
                                                BenchmarkCategory::CPU => {
                                                    ("CPU", hig_blue(ui), "Mops/s", "Mops/s")
                                                }
                                                BenchmarkCategory::GPU => {
                                                    ("GPU", hig_purple(ui), "GFLOPS", "GFLOPS")
                                                }
                                                BenchmarkCategory::Disk => {
                                                    ("Disk", hig_amber(ui), "MB/s", "MB/s")
                                                }
                                                BenchmarkCategory::Internet => {
                                                    ("Internet", hig_green(ui), "Mbps", "Mbps")
                                                }
                                            };
                                            ui.label(
                                                RichText::new(format_unix_timestamp_utc(ts))
                                                    .font(FontId::monospace(TEXT_CAPTION)),
                                            );
                                            hig_status_pill(ui, cat_lbl, cat_col);
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {p_unit}",
                                                    six_character_ratio(left)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY))
                                                .strong(),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {s_unit}",
                                                    six_character_ratio(right)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                            match delta {
                                                Some(d) if d >= 0.5 => {
                                                    kit_status_pill(
                                                        ui,
                                                        &format!("+{d:.1}%"),
                                                        StatusTone::Healthy,
                                                        style_spec,
                                                        &style_tokens,
                                                    );
                                                }
                                                Some(d) if d <= -0.5 => {
                                                    kit_status_pill(
                                                        ui,
                                                        &format!("{d:.1}%"),
                                                        StatusTone::Critical,
                                                        style_spec,
                                                        &style_tokens,
                                                    );
                                                }
                                                Some(d) => {
                                                    kit_status_pill(
                                                        ui,
                                                        &format!("{d:+.1}%"),
                                                        StatusTone::Neutral,
                                                        style_spec,
                                                        &style_tokens,
                                                    );
                                                }
                                                None => {
                                                    ui.label(
                                                        RichText::new("--")
                                                            .color(style_tokens.text_muted),
                                                    );
                                                }
                                            }
                                            ui.label(
                                                RichText::new(note)
                                                    .font(FontId::proportional(TEXT_CAPTION))
                                                    .color(style_tokens.text_muted),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                });
            });

        if let Some(suites) = requested_suites {
            self.launch_benchmark_worker(suites);
        }
    }

    pub(crate) fn launch_benchmark_worker(&self, suites: Vec<BenchmarkCategory>) {
        self.bench_cancel.store(false, AtomicOrdering::Relaxed);
        let state_arc = Arc::clone(&self.bench_state);
        let cancel_arc = Arc::clone(&self.bench_cancel);
        let gpu_handles = self
            .painter
            .render_state()
            .map(|rs| (rs.device.clone(), rs.queue.clone(), rs.target_format));

        {
            let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            if st.running {
                return;
            }
            st.running = true;
            st.progress = 0.0;
            st.status = "Starting...".to_string();
        }

        std::thread::spawn(move || {
            let duration = Duration::from_secs_f64(DEFAULT_BENCHMARK_DURATION_SECS);
            let total_suites = suites.len().max(1) as f32;
            for (idx, cat) in suites.into_iter().enumerate() {
                if cancel_arc.load(AtomicOrdering::Relaxed) {
                    break;
                }
                let base_p = (idx as f32) / total_suites;
                let span_p = 1.0 / total_suites;
                {
                    let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                    st.active_suite = cat.as_str().to_string();
                    st.status = format!("Running {} benchmark...", cat.as_str());
                }

                let now_ts = (now_unix_ms() / 1000) as i64;
                match cat {
                    BenchmarkCategory::CPU => {
                        let res = run_cpu_suite(duration, &cancel_arc, |p| {
                            if let Ok(mut st) = state_arc.lock() {
                                st.progress = base_p + p * span_p;
                            }
                        });
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        st.cpu_single_mops = res.single_core_mops;
                        st.cpu_multi_mops = res.multi_core_mops;
                        st.history.record(
                            BenchmarkCategory::CPU,
                            now_ts,
                            res.single_core_mops,
                            res.multi_core_mops,
                            &format!(
                                "SplitMix64 single={:.1} multi={:.1} Mops/s",
                                res.single_core_mops, res.multi_core_mops
                            ),
                        );
                        let _ = st.history.save(&default_benchmark_history_path());
                    }
                    BenchmarkCategory::GPU => {
                        let (comp, gfx, note) = if let Some((dev, queue, fmt)) = &gpu_handles {
                            let (c, g) = run_gpu_benchmark_offscreen(
                                dev,
                                queue,
                                *fmt,
                                duration,
                                &cancel_arc,
                                |p| {
                                    if let Ok(mut st) = state_arc.lock() {
                                        st.progress = base_p + p * span_p;
                                    }
                                },
                            );
                            (c, g, format!("wgpu compute={c:.1} gfx={g:.1} GFLOPS/s"))
                        } else {
                            (0.0, 0.0, "No wgpu device available".to_string())
                        };
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        st.gpu_compute_gflops = comp;
                        st.gpu_graphics_gflops = gfx;
                        st.history
                            .record(BenchmarkCategory::GPU, now_ts, comp, gfx, &note);
                        let _ = st.history.save(&default_benchmark_history_path());
                    }
                    BenchmarkCategory::Disk => {
                        let io = MacOsUncachedDiskIo;
                        let dir = std::env::temp_dir();
                        let res = run_disk_benchmark(&io, &dir, duration, &cancel_arc, None);
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        match res {
                            Ok(r) => {
                                st.disk_read_mbps = r.read_mb_per_sec;
                                st.disk_write_mbps = r.write_mb_per_sec;
                                st.history.record(
                                    BenchmarkCategory::Disk,
                                    now_ts,
                                    r.read_mb_per_sec,
                                    r.write_mb_per_sec,
                                    &format!(
                                        "F_NOCACHE+F_FULLFSYNC read={:.1} write={:.1} MB/s",
                                        r.read_mb_per_sec, r.write_mb_per_sec
                                    ),
                                );
                                let _ = st.history.save(&default_benchmark_history_path());
                            }
                            Err(err) => {
                                st.status = format!("Disk bench failed: {err}");
                            }
                        }
                    }
                    BenchmarkCategory::Internet => {
                        let (down, up, note) = run_internet_benchmark(duration, &cancel_arc);
                        let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
                        st.net_down_mbps = down;
                        st.net_up_mbps = up;
                        st.history
                            .record(BenchmarkCategory::Internet, now_ts, down, up, &note);
                        let _ = st.history.save(&default_benchmark_history_path());
                    }
                }
            }

            let mut st = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
            st.progress = 1.0;
            st.active_suite = "Idle".to_string();
            if cancel_arc.load(AtomicOrdering::Relaxed) {
                st.status = "Cancelled".to_string();
            } else {
                st.status = "Completed".to_string();
            }
        });
    }
}

/// Runs timed offscreen `wgpu` Compute (`benchmarkCompute`) and Fragment (`benchmarkFragment`)
/// benchmark passes using `device.poll(wgpu::PollType::wait_indefinitely())` on each batch.
pub fn run_gpu_benchmark_offscreen(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target_format: wgpu::TextureFormat,
    duration: Duration,
    cancel: &AtomicBool,
    mut progress_cb: impl FnMut(f32),
) -> (f64, f64) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("nexus_bench_offscreen_wgsl"),
        source: wgpu::ShaderSource::Wgsl(SHADER_BENCHMARK_WGSL.into()),
    });

    let compute_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("nexus_bench_offscreen_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let compute_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("nexus_bench_offscreen_cpl"),
        bind_group_layouts: &[Some(&compute_bgl)],
        immediate_size: 0,
    });
    let compute_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("nexus_bench_offscreen_cp"),
        layout: Some(&compute_pl),
        module: &shader,
        entry_point: Some("benchmarkCompute"),
        compilation_options: Default::default(),
        cache: None,
    });
    let storage_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nexus_bench_offscreen_buf"),
        size: 16_384 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let compute_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nexus_bench_offscreen_bg"),
        layout: &compute_bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: storage_buf.as_entire_binding(),
        }],
    });

    // Pass 1: Compute (256 workgroups * 64 threads * 512 FLOPs = 8,388,608 FLOPs per dispatch)
    const WORKGROUPS: u32 = 256;
    const THREADS_PER_WG: f64 = 64.0;
    const COMPUTE_FLOPS_PER_THREAD: f64 = 512.0;
    const DISPATCHES_PER_BATCH: u32 = 8;
    let flops_per_compute_batch = (WORKGROUPS as f64)
        * THREADS_PER_WG
        * COMPUTE_FLOPS_PER_THREAD
        * (DISPATCHES_PER_BATCH as f64);

    let comp_start = Instant::now();
    let mut comp_flops = 0.0_f64;
    let dur_secs = duration.as_secs_f64().max(1e-6);
    while comp_start.elapsed() < duration && !cancel.load(AtomicOrdering::Relaxed) {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("nexus_bench_comp_enc"),
        });
        {
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("nexus_bench_comp_pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&compute_pipe);
            cpass.set_bind_group(0, &compute_bg, &[]);
            for _ in 0..DISPATCHES_PER_BATCH {
                cpass.dispatch_workgroups(WORKGROUPS, 1, 1);
            }
        }
        queue.submit(Some(enc.finish()));
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        comp_flops += flops_per_compute_batch;
        progress_cb(((comp_start.elapsed().as_secs_f64() / dur_secs) * 0.5).clamp(0.0, 0.5) as f32);
    }
    let comp_gflops = comp_flops / (comp_start.elapsed().as_secs_f64().max(1e-6) * 1e9);

    // Pass 2: Offscreen Graphics (`benchmarkFragment`, 512 FLOPs/pixel over 1024x1024 target)
    let render_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("nexus_bench_offscreen_rpl"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let render_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nexus_bench_offscreen_rp"),
        layout: Some(&render_pl),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("benchmarkVertex"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("benchmarkFragment"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    const TEX_DIM: u32 = 1024;
    const GFX_DRAWS_PER_BATCH: u32 = 4;
    const FRAG_FLOPS_PER_PIXEL: f64 = 512.0;
    let flops_per_gfx_batch =
        (TEX_DIM as f64) * (TEX_DIM as f64) * FRAG_FLOPS_PER_PIXEL * (GFX_DRAWS_PER_BATCH as f64);

    let offscreen_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nexus_bench_offscreen_tex"),
        size: wgpu::Extent3d {
            width: TEX_DIM,
            height: TEX_DIM,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let offscreen_view = offscreen_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let gfx_start = Instant::now();
    let mut gfx_flops = 0.0_f64;
    while gfx_start.elapsed() < duration && !cancel.load(AtomicOrdering::Relaxed) {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("nexus_bench_gfx_enc"),
        });
        {
            let mut rpass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nexus_bench_gfx_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &offscreen_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(&render_pipe);
            for _ in 0..GFX_DRAWS_PER_BATCH {
                rpass.draw(0..3, 0..1);
            }
        }
        queue.submit(Some(enc.finish()));
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        gfx_flops += flops_per_gfx_batch;
        progress_cb(
            (0.5 + (gfx_start.elapsed().as_secs_f64() / dur_secs) * 0.5).clamp(0.5, 1.0) as f32,
        );
    }
    let gfx_gflops = gfx_flops / (gfx_start.elapsed().as_secs_f64().max(1e-6) * 1e9);
    progress_cb(1.0);
    (comp_gflops, gfx_gflops)
}

/// Runs headless `wgpu` Compute (`benchmarkCompute`) and Fragment (`benchmarkFragment`)
/// benchmarks using a temporary current-thread Tokio runtime and default high-performance adapter
/// (falling back to software/Lavapipe adapter when running inside a headless VM or Wine).
pub fn run_headless_gpu_benchmark(duration: Duration, cancel: &AtomicBool) -> Option<(f64, f64)> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let instance = wgpu::Instance::default();
    let adapter = match rt.block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        ..Default::default()
    })) {
        Ok(a) => a,
        Err(_) => rt
            .block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: true,
                ..Default::default()
            }))
            .ok()?,
    };
    let (device, queue) = rt
        .block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .ok()?;
    Some(run_gpu_benchmark_offscreen(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8Unorm,
        duration,
        cancel,
        |_| {},
    ))
}

/// Runs an HTTP download/upload transfer benchmark via `curl` (returning `(down_mbps, up_mbps, note)`).
/// Returns `0.0` honestly if offline or unreachable.
pub fn run_internet_benchmark(duration: Duration, cancel: &AtomicBool) -> (f64, f64, String) {
    if cancel.load(AtomicOrdering::Relaxed) {
        return (0.0, 0.0, "Cancelled".to_string());
    }
    let max_secs = duration.as_secs().clamp(2, 10).to_string();
    let curl_bin = if cfg!(target_os = "macos") && Path::new("/usr/bin/curl").exists() {
        "/usr/bin/curl"
    } else {
        "curl"
    };
    let dev_null = if cfg!(windows) { "NUL" } else { "/dev/null" };

    let mut down_cmd = std::process::Command::new(curl_bin);
    down_cmd.args([
        "-sS",
        "-o",
        dev_null,
        "--max-time",
        &max_secs,
        "-w",
        "%{speed_download}",
        "https://speed.cloudflare.com/__down?bytes=25000000",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        down_cmd.creation_flags(0x0800_0000);
    }
    let down_mbps = down_cmd
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        })
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|bps| (bps * 8.0) / 1_000_000.0)
        .unwrap_or(0.0);

    if cancel.load(AtomicOrdering::Relaxed) {
        return (down_mbps, 0.0, "Cancelled".to_string());
    }

    let tmp_upload = std::env::temp_dir().join(format!("nexus_up_{}.bin", std::process::id()));
    let _ = std::fs::write(&tmp_upload, vec![0xA5u8; 2 * 1024 * 1024]);
    let mut up_cmd = std::process::Command::new(curl_bin);
    up_cmd
        .args(["-sS", "-o", dev_null, "--max-time", &max_secs, "-T"])
        .arg(&tmp_upload)
        .args(["-w", "%{speed_upload}", "https://speed.cloudflare.com/__up"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        up_cmd.creation_flags(0x0800_0000);
    }
    let up_mbps = up_cmd
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        })
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|bps| (bps * 8.0) / 1_000_000.0)
        .unwrap_or(0.0);
    let _ = std::fs::remove_file(&tmp_upload);

    let note = if down_mbps == 0.0 && up_mbps == 0.0 {
        "Offline or transfer endpoint unreachable".to_string()
    } else {
        format!("curl HTTP down={down_mbps:.2} Mbps up={up_mbps:.2} Mbps")
    };
    (down_mbps, up_mbps, note)
}

fn paint_bench_suite_icon(painter: &egui::Painter, rect: Rect, tab: BenchmarkSubTab, col: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.5, col);
    match tab {
        BenchmarkSubTab::Cpu => {
            let body = Rect::from_center_size(c, Vec2::splat(9.0));
            painter.rect_stroke(body, CornerRadius::same(1), s, egui::StrokeKind::Inside);
            for off in [-3.0, 0.0, 3.0] {
                painter.line_segment(
                    [
                        Pos2::new(c.x + off, body.top() - 2.0),
                        Pos2::new(c.x + off, body.top()),
                    ],
                    s,
                );
                painter.line_segment(
                    [
                        Pos2::new(c.x + off, body.bottom()),
                        Pos2::new(c.x + off, body.bottom() + 2.0),
                    ],
                    s,
                );
                painter.line_segment(
                    [
                        Pos2::new(body.left() - 2.0, c.y + off),
                        Pos2::new(body.left(), c.y + off),
                    ],
                    s,
                );
                painter.line_segment(
                    [
                        Pos2::new(body.right(), c.y + off),
                        Pos2::new(body.right() + 2.0, c.y + off),
                    ],
                    s,
                );
            }
        }
        BenchmarkSubTab::Gpu => {
            for dy in [-3.0_f32, 0.0, 3.0] {
                let pts = vec![
                    Pos2::new(c.x, c.y + dy - 2.5),
                    Pos2::new(c.x + 6.0, c.y + dy),
                    Pos2::new(c.x, c.y + dy + 2.5),
                    Pos2::new(c.x - 6.0, c.y + dy),
                    Pos2::new(c.x, c.y + dy - 2.5),
                ];
                painter.add(egui::Shape::line(pts, s));
            }
        }
        BenchmarkSubTab::Disk => {
            let body = Rect::from_center_size(c, Vec2::new(11.0, 12.0));
            painter.rect_stroke(body, CornerRadius::same(2), s, egui::StrokeKind::Inside);
            painter.hline((body.left() + 1.5)..=(body.right() - 1.5), c.y + 1.5, s);
            painter.circle_filled(Pos2::new(c.x + 3.0, body.bottom() - 2.5), 1.0, col);
        }
        BenchmarkSubTab::Internet => {
            for r in [2.5_f32, 5.5] {
                let pts: Vec<Pos2> = (0..=8)
                    .map(|i| {
                        let a = (-135.0_f32 + i as f32 * (90.0 / 8.0)).to_radians();
                        Pos2::new(c.x + a.cos() * r, c.y + 4.0 + a.sin() * r)
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, s));
            }
            painter.circle_filled(Pos2::new(c.x, c.y + 4.0), 1.3, col);
        }
        BenchmarkSubTab::OverallScore => {
            painter.circle_stroke(c, 6.0, s);
            painter.line_segment([c, Pos2::new(c.x + 3.5, c.y - 3.5)], s);
        }
    }
}
