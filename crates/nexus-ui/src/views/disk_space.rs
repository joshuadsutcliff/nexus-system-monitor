#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::shaders::GpuDiskUniforms;
use crate::shell::gpu_passes::{ShaderPassKind, embed_wgsl_pass};
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION};
use crate::views::platform_cache::DiskSubTab;
use crate::views::{Destination, GuiView};
use crate::widgets::banners::{
    SlimBannerSpec, draw_slim_permission_banner, open_macos_privacy_pane,
};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_gray, hig_green, hig_status_pill,
    hig_view_header,
};
use crate::widgets::format::{format_bytes, format_metric_bytes, measured_zero, srgb_to_color32};
use crate::widgets::kit::{StatusTone, kit_status_pill, kit_sub_tab_strip};
use crate::widgets::meters::draw_stacked_bar;
use crate::widgets::motion::view_motion_key;
use compact_str::CompactString;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use nexus_collectors_macos::system_ops::{collect_storage_inspector, statvfs_volume_bytes};
use nexus_core::{HostPlatform, VolumeSpaceSummary};
use nexus_disk::{
    CategoryTotal, DiskCategory, DiskNode, DiskScanReport, DiskSnapshotDiff, DiskSnapshotInfo,
    DiskSnapshotStore, DuplicateGroup, RectBounds, TreemapRect, compute_squarified_treemap,
    entry_at_normalized, find_duplicates,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub fn draw_disk_top_entries_list(
    ui: &mut egui::Ui,
    empty_msg: &str,
    scroll_id: &str,
    max_height: f32,
    entries: &[nexus_disk::DiskNodeSummary],
    limit: usize,
    accent: Color32,
) {
    if entries.is_empty() {
        ui.label(RichText::new(empty_msg).color(ui.visuals().weak_text_color()));
    } else {
        let row_w = (ui.available_width() - 12.0).max(80.0);
        let row_h = (ui.text_style_height(&egui::TextStyle::Body) + 4.0).max(20.0);
        let gap = ui.spacing().item_spacing.y;
        let row_pitch = (row_h + gap).max(1.0);
        let visible_rows = ((max_height + gap) / row_pitch).floor().max(1.0);
        let snapped_max_height = visible_rows * row_h + (visible_rows - 1.0) * gap;
        egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink([false, true])
            .max_height(snapped_max_height)
            .show(ui, |ui| {
                for entry in entries.iter().take(limit) {
                    ui.allocate_ui(Vec2::new(row_w, row_h), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:>9}", format_bytes(entry.size)))
                                    .monospace()
                                    .color(accent),
                            );
                            ui.add(egui::Label::new(entry.full_path.as_str()).truncate())
                                .on_hover_text(entry.full_path.as_str());
                        });
                    });
                }
            });
    }
}

/// Canonical top sub-tab order matching the Studio Design spec.
pub const DISK_SUBTAB_LABELS: [&str; 5] =
    ["Treemap", "3D View", "Duplicates", "Snapshots", "Volumes"];

pub fn disk_subtab_to_index(tab: DiskSubTab) -> usize {
    match tab {
        DiskSubTab::Treemap => 0,
        DiskSubTab::Visualizer => 1,
        DiskSubTab::Duplicates => 2,
        DiskSubTab::Snapshots => 3,
        DiskSubTab::Volumes => 4,
    }
}

pub fn disk_subtab_from_index(idx: usize) -> DiskSubTab {
    match idx {
        0 => DiskSubTab::Treemap,
        1 => DiskSubTab::Visualizer,
        2 => DiskSubTab::Duplicates,
        3 => DiskSubTab::Snapshots,
        _ => DiskSubTab::Volumes,
    }
}

/// Nested treemap tile preserving parent folder nesting depth and full path.
#[derive(Debug, Clone)]
pub struct NestedTreemapTile {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub depth: u8,
    pub is_dir: bool,
    pub name: CompactString,
    pub full_path: CompactString,
    pub size: u64,
    pub category: DiskCategory,
}

/// Computes a hierarchical nested squarified treemap up to `max_depth` levels deep.
/// Returns finite, non-overlapping padded rects safe for zero-sized bounds.
pub fn compute_nested_treemap_rects(
    nodes: &[DiskNode],
    bounds: RectBounds,
    depth: u8,
    max_depth: u8,
    out: &mut Vec<NestedTreemapTile>,
) {
    if nodes.is_empty()
        || !bounds.width.is_finite()
        || !bounds.height.is_finite()
        || bounds.width <= 4.0
        || bounds.height <= 4.0
    {
        return;
    }
    let level = compute_squarified_treemap(nodes, bounds);
    for tr in level {
        if !tr.x.is_finite()
            || !tr.y.is_finite()
            || !tr.width.is_finite()
            || !tr.height.is_finite()
            || tr.width < 2.0
            || tr.height < 2.0
        {
            continue;
        }
        out.push(NestedTreemapTile {
            x: tr.x,
            y: tr.y,
            width: tr.width,
            height: tr.height,
            depth,
            is_dir: tr.is_dir,
            name: tr.name.clone(),
            full_path: tr.full_path.clone(),
            size: tr.size,
            category: tr.category,
        });
        if depth < max_depth
            && tr.is_dir
            && tr.width > 56.0
            && tr.height > 44.0
            && let Some(node) = nodes.iter().find(|n| n.full_path == tr.full_path)
            && !node.children.is_empty()
        {
            let header_h = 20.0;
            let pad = 4.0;
            let inner = RectBounds {
                x: tr.x + pad,
                y: tr.y + header_h,
                width: (tr.width - pad * 2.0).max(0.0),
                height: (tr.height - header_h - pad).max(0.0),
            };
            compute_nested_treemap_rects(&node.children, inner, depth + 1, max_depth, out);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_disk_space_extra_tabs(
    ui: &mut egui::Ui,
    tab: DiskSubTab,
    disk_report: &Arc<DiskScanReport>,
    _treemap_rects: &mut Vec<TreemapRect>,
    _treemap_last_size: &mut Option<Vec2>,
    duplicate_groups: &Arc<Mutex<Vec<DuplicateGroup>>>,
    dup_scanning: &mut bool,
    disk_store: &mut DiskSnapshotStore,
    disk_snapshots: &mut Vec<DiskSnapshotInfo>,
    selected_diff: &mut Option<DiskSnapshotDiff>,
    volumes: &[VolumeSpaceSummary],
    accent: Color32,
) {
    match tab {
        DiskSubTab::Visualizer => {
            ui.add_space(SPACE_SM);
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::CollapsingHeader::new(
                    RichText::new(format!(
                        "Largest Files ({})",
                        disk_report.largest_files.len().min(10)
                    ))
                    .strong(),
                )
                .id_salt("disk_largest_files_footer")
                .default_open(false)
                .show(ui, |ui| {
                    draw_disk_top_entries_list(
                        ui,
                        "Scan a directory to list largest files.",
                        "disk_largest_files_scroll",
                        200.0,
                        &disk_report.largest_files,
                        10,
                        accent,
                    );
                });
            });
        }
        DiskSubTab::Treemap => {
            let draw_treemap_card = |ui: &mut egui::Ui| {
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    hig_card_header(
                        ui,
                        "Treemap",
                        "Nested hierarchical map of folders and files colored by content category.",
                        accent,
                    );
                    let avail = Vec2::new(ui.available_width().max(240.0), 330.0);
                    let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::hover());
                    let mut nested = Vec::new();
                    if !disk_report.root_node.children.is_empty() {
                        compute_nested_treemap_rects(
                            &disk_report.root_node.children,
                            RectBounds {
                                x: 0.0,
                                y: 0.0,
                                width: rect.width(),
                                height: rect.height(),
                            },
                            0,
                            2,
                            &mut nested,
                        );
                    }
                    let painter = ui.painter_at(rect);
                    let map_bg = if ui.visuals().dark_mode {
                        Color32::from_rgb(12, 16, 22)
                    } else {
                        Color32::from_rgb(236, 240, 246)
                    };
                    painter.rect_filled(rect, CornerRadius::same(8), map_bg);
                    if nested.is_empty() {
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Scan a directory to generate a nested storage treemap.",
                            FontId::proportional(TEXT_BODY),
                            ui.visuals().weak_text_color(),
                        );
                    }
                    let hover_pos = resp.hover_pos();
                    let mut hovered_info: Option<String> = None;
                    for tr in &nested {
                        let r = Rect::from_min_size(
                            Pos2::new(rect.min.x + tr.x, rect.min.y + tr.y),
                            Vec2::new((tr.width - 1.5).max(1.0), (tr.height - 1.5).max(1.0)),
                        );
                        let col = srgb_to_color32(tr.category.default_color_srgb());
                        let alpha = match (tr.depth, tr.is_dir) {
                            (0, true) => 118,
                            (1, true) => 152,
                            (_, true) => 176,
                            _ => 210,
                        };
                        let fill =
                            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), alpha);
                        painter.rect_filled(r, CornerRadius::same(4), fill);
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(4),
                            Stroke::new(if tr.depth == 0 { 1.4 } else { 0.8 }, map_bg),
                            StrokeKind::Inside,
                        );
                        if r.width() > 62.0 && r.height() > 20.0 {
                            let title = if tr.height > 44.0 && tr.depth == 0 {
                                format!("{}  {}", tr.name, format_bytes(tr.size))
                            } else {
                                tr.name.to_string()
                            };
                            ui.painter_at(r.shrink(3.0)).text(
                                r.min + Vec2::new(5.0, 2.5),
                                egui::Align2::LEFT_TOP,
                                title,
                                FontId::proportional(TEXT_CAPTION),
                                Color32::WHITE,
                            );
                        }
                        if let Some(hp) = hover_pos
                            && r.contains(hp)
                        {
                            hovered_info = Some(format!(
                                "{}  ·  {}  [{}]",
                                tr.full_path,
                                format_bytes(tr.size),
                                tr.category.label()
                            ));
                        }
                    }
                    ui.add_space(SPACE_XS);
                    if let Some(tip) = hovered_info {
                        ui.label(
                            RichText::new(tip)
                                .font(FontId::monospace(TEXT_CAPTION))
                                .color(accent),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("Scan root: {}", disk_report.root_path))
                                .font(FontId::monospace(TEXT_CAPTION))
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                });
            };
            if ui.available_width() >= 760.0 {
                let left_w = (ui.available_width() * 0.64).max(320.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        draw_treemap_card(ui);
                    });
                    ui.add_space(SPACE_SM);
                    let right_w = ui.available_width().max(200.0);
                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        hig_card(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(ui, "File Types", "Storage by category.", accent);
                            for c in &disk_report.categories {
                                let col = srgb_to_color32(c.category.default_color_srgb());
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [86.0, 18.0],
                                        egui::Label::new(
                                            RichText::new(c.category.label())
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(col),
                                        )
                                        .truncate(),
                                    );
                                    let bar_w = (ui.available_width() - 80.0).max(40.0);
                                    let (br, _) = ui.allocate_exact_size(
                                        Vec2::new(bar_w, 7.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        br,
                                        CornerRadius::same(3),
                                        Color32::from_rgba_unmultiplied(128, 128, 128, 40),
                                    );
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            br.min,
                                            Vec2::new(
                                                br.width() * c.share_fraction.clamp(0.0, 1.0),
                                                br.height(),
                                            ),
                                        ),
                                        CornerRadius::same(3),
                                        col,
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format_bytes(c.bytes))
                                                    .font(FontId::monospace(TEXT_CAPTION)),
                                            );
                                        },
                                    );
                                });
                            }
                        });
                        ui.add_space(SPACE_SM);
                        hig_card(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            hig_card_header(
                                ui,
                                "Largest Folders",
                                "Top directories by size.",
                                accent,
                            );
                            draw_disk_top_entries_list(
                                ui,
                                "Scan a directory to list top folders.",
                                "treemap_top_dirs_scroll",
                                120.0,
                                &disk_report.top_directories,
                                6,
                                accent,
                            );
                        });
                    });
                });
            } else {
                draw_treemap_card(ui);
            }
        }
        DiskSubTab::Duplicates => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Duplicate File Finder",
                    "Runs a two-pass size and SHA-256 content check to locate exact duplicate files.",
                    accent,
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Run 2-Pass SHA-256 Duplicate Scan").clicked() && !*dup_scanning {
                        *dup_scanning = true;
                        let report_arc = Arc::clone(disk_report);
                        let slot = Arc::clone(duplicate_groups);
                        std::thread::spawn(move || {
                            let res = find_duplicates(&report_arc.root_node);
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = res;
                        });
                    }
                    let groups_count = duplicate_groups
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .len();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if *dup_scanning {
                            hig_status_pill(ui, "Hashing...", hig_blue(ui));
                        } else {
                            hig_status_pill(
                                ui,
                                &format!("{groups_count} groups"),
                                if groups_count == 0 {
                                    hig_gray(ui)
                                } else {
                                    accent
                                },
                            );
                        }
                    });
                });
                let groups = duplicate_groups.lock().unwrap_or_else(|e| e.into_inner());
                if *dup_scanning && !groups.is_empty() {
                    *dup_scanning = false;
                }
                ui.add_space(SPACE_SM);
                if groups.is_empty() {
                    let msg = if *dup_scanning {
                        "Hashing candidate files with SHA-256..."
                    } else {
                        "No duplicate groups listed yet. Run a 2-pass SHA-256 scan to check scanned files."
                    };
                    ui.label(RichText::new(msg).color(ui.visuals().weak_text_color()));
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("dup_groups_scroll")
                        .auto_shrink([false, true])
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for g in groups.iter().take(40) {
                                hig_card(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new(format!(
                                            "SHA256 {}.. · Size {} · Wasted {} ({} copies)",
                                            &g.hash_hex[..12.min(g.hash_hex.len())],
                                            format_bytes(g.file_size),
                                            format_bytes(g.wasted_bytes),
                                            g.paths.len()
                                        ))
                                        .strong(),
                                    );
                                    for p in &g.paths {
                                        ui.label(
                                            RichText::new(p.as_str())
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                    }
                                });
                                ui.add_space(SPACE_XS);
                            }
                        });
                }
            });
        }
        DiskSubTab::Snapshots => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Saved Disk Snapshots & Growth Diff",
                    "Save point-in-time directory trees to SQLite and compare disk usage changes.",
                    accent,
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Save Disk Snapshot to SQLite").clicked() {
                        let _ = disk_store.save_disk_snapshot(disk_report, Some("GUI Disk Scan"));
                        *disk_snapshots = disk_store.list_disk_snapshots(None).unwrap_or_default();
                    }
                    if disk_snapshots.len() >= 2 && ui.button("Diff Latest 2 Snapshots").clicked() {
                        let base = disk_snapshots[1].id;
                        let targ = disk_snapshots[0].id;
                        *selected_diff = disk_store.diff_disk_snapshots(base, targ).ok();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        hig_status_pill(
                            ui,
                            &format!("{} saved", disk_snapshots.len()),
                            if disk_snapshots.is_empty() {
                                hig_gray(ui)
                            } else {
                                accent
                            },
                        );
                    });
                });
                ui.add_space(SPACE_SM);
                if disk_snapshots.is_empty() {
                    ui.label(
                        RichText::new(
                            "No saved snapshots yet. Save a snapshot to track storage growth over time.",
                        )
                        .color(ui.visuals().weak_text_color()),
                    );
                } else {
                    egui::ScrollArea::both()
                        .id_salt("disk_snapshots_scroll")
                        .auto_shrink([false, true])
                        .max_height(220.0)
                        .show(ui, |ui| {
                            egui::Grid::new("disk_snapshots_grid")
                                .num_columns(5)
                                .striped(true)
                                .spacing([12.0, 5.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("ID").strong());
                                    ui.label(RichText::new("Label").strong());
                                    ui.label(RichText::new("Root Path").strong());
                                    ui.label(RichText::new("Size").strong());
                                    ui.label(RichText::new("Files").strong());
                                    ui.end_row();
                                    for snap in disk_snapshots.iter().take(16) {
                                        ui.label(format!("#{}", snap.id));
                                        ui.label(snap.label.as_str());
                                        ui.label(snap.root_path.as_str());
                                        ui.label(format_bytes(snap.total_bytes));
                                        ui.label(snap.total_files.to_string());
                                        ui.end_row();
                                    }
                                });
                        });
                }
                if let Some(diff) = selected_diff {
                    ui.add_space(SPACE_XS);
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "Diff #{} to #{}: deltaBytes={:+} bytes, deltaFiles={:+}, Added={}, Removed={}, Grown={}",
                            diff.baseline_id,
                            diff.target_id,
                            diff.total_delta_bytes,
                            diff.total_delta_files,
                            diff.added_paths.len(),
                            diff.removed_paths.len(),
                            diff.grown_paths.len()
                        ))
                        .color(accent),
                    );
                }
            });
        }
        DiskSubTab::Volumes => {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                hig_card_header(
                    ui,
                    "Physical & Mounted Volumes",
                    if HostPlatform::current().is_macos() {
                        "Capacity, filesystem type, and available space across mounted APFS and external volumes."
                    } else {
                        "Capacity, filesystem type, and available space across mounted storage volumes."
                    },
                    accent,
                );
                if volumes.is_empty() {
                    ui.label(
                        RichText::new("No mounted volumes detected.")
                            .color(ui.visuals().weak_text_color()),
                    );
                } else {
                    egui::ScrollArea::both()
                        .id_salt("disk_volumes_scroll")
                        .auto_shrink([false, true])
                        .max_height(240.0)
                        .show(ui, |ui| {
                            egui::Grid::new("volumes_grid")
                                .num_columns(6)
                                .striped(true)
                                .spacing([14.0, 6.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Mount Point").strong());
                                    ui.label(RichText::new("Filesystem").strong());
                                    ui.label(RichText::new("Total").strong());
                                    ui.label(RichText::new("Used").strong());
                                    ui.label(RichText::new("Available").strong());
                                    ui.label(RichText::new("Used %").strong());
                                    ui.end_row();

                                    for v in volumes {
                                        ui.label(v.mount_point.as_str());
                                        ui.label(v.filesystem.as_str());
                                        ui.label(format_metric_bytes(&v.total_bytes));
                                        ui.label(format_metric_bytes(&v.used_bytes));
                                        ui.label(format_metric_bytes(&v.available_bytes));
                                        ui.label(v.used_percent.format_with_unit(1, "%"));
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        }
    }
}

impl GuiApp {
    pub(crate) fn draw_disk_space_view(&mut self, ui: &mut egui::Ui, accent: Color32) {
        if !self.disk_scan_started && !self.disk_scanning {
            let target = PathBuf::from(self.disk_scan_path_input.trim());
            if target.exists() {
                self.start_disk_scan(target);
            }
        }
        self.platform_cache.ensure_volumes();
        if self.storage_inspector.is_empty() && !self.storage_inspector_loading {
            self.storage_inspector_loading = true;
            let slot = Arc::clone(&self.storage_inspector_slot);
            std::thread::spawn(move || {
                let data = collect_storage_inspector();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
            });
        }

        hig_view_header(
            ui,
            "Storage & Disk Space Analyzer",
            "Inspect volume capacity, file category breakdown, interactive 3D/2D maps, duplicate files, and snapshots.",
            accent,
        );

        let (vol_total_b, vol_avail_b, vol_used_b) =
            statvfs_volume_bytes(Path::new(&self.disk_scan_path_input)).unwrap_or_else(|_| {
                if let Some(v) = self
                    .platform_cache
                    .volumes
                    .iter()
                    .find(|v| v.mount_point == "/")
                    .or_else(|| self.platform_cache.volumes.first())
                {
                    let tot = measured_zero(&v.total_bytes) as u64;
                    let avail = measured_zero(&v.available_bytes) as u64;
                    (tot.max(1), avail, tot.saturating_sub(avail))
                } else {
                    (1, 0, 0)
                }
            });

        egui::ScrollArea::vertical()
            .id_salt("disk_space_main_scroll")
            .max_height((ui.available_height() - 4.0).max(220.0))
            .show(ui, |ui| {
                // Compact top horizontal sub-tab strip via WidgetKit.
                let mut tab_idx = disk_subtab_to_index(self.disk_subtab);
                if kit_sub_tab_strip(
                    ui,
                    "disk_space_top_subtabs",
                    view_motion_key(GuiView::Dest(Destination::DiskSpace)),
                    &DISK_SUBTAB_LABELS,
                    &mut tab_idx,
                    self.style_spec,
                    &self.style_tokens,
                    crate::theme::os_prefers_reduced_motion(),
                ) {
                    self.disk_subtab = disk_subtab_from_index(tab_idx);
                }
                ui.add_space(SPACE_SM);

                // Top multi-category capacity bar card.
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Storage Usage · {} of {} ({:.0}%)",
                                format_bytes(vol_used_b),
                                format_bytes(vol_total_b),
                                (self.disk_water_level * 100.0).clamp(0.0, 100.0)
                            ))
                            .font(FontId::proportional(TEXT_BODY))
                            .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            kit_status_pill(
                                ui,
                                &format!("Free: {}", format_bytes(vol_avail_b)),
                                StatusTone::Healthy,
                                self.style_spec,
                                &self.style_tokens,
                            );
                        });
                    });
                    ui.add_space(SPACE_SM);

                    let cap_segs: Vec<(&str, f64, Color32)> = self
                        .disk_report
                        .categories
                        .iter()
                        .map(|c| {
                            (
                                c.category.label(),
                                f64::from(c.share_fraction.max(0.0))
                                    * f64::from(self.disk_water_level.clamp(0.0, 1.0)),
                                srgb_to_color32(c.category.default_color_srgb()),
                            )
                        })
                        .collect();
                    draw_stacked_bar(ui, ui.available_width(), 20.0, 6, &cap_segs, 1.0);
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        for c in &self.disk_report.categories {
                            let col = srgb_to_color32(c.category.default_color_srgb());
                            ui.colored_label(
                                col,
                                RichText::new(format!(
                                    "● {}: {}",
                                    c.category.label(),
                                    format_bytes(c.bytes)
                                ))
                                .font(FontId::proportional(TEXT_CAPTION)),
                            );
                        }
                    });
                    ui.add_space(SPACE_XS);
                });

                ui.add_space(SPACE_SM);

                // Slim Full Disk Access banner shown ONLY when access is missing
                if !self.disk_omissions.full_disk_access_granted {
                    let action_lbl = if cfg!(target_os = "macos") {
                        Some("Open Full Disk Access")
                    } else {
                        None
                    };
                    let copy_cmd = if cfg!(target_os = "linux") {
                        Some("sudo nexus-monitor")
                    } else {
                        None
                    };
                    let msg = if cfg!(target_os = "macos") {
                        "Full Disk Access is off: Mail, Messages, Safari, and container sizes are hidden."
                    } else if cfg!(target_os = "linux") {
                        "Running without root: /root and protected /var directories were skipped."
                    } else {
                        "Standard user scope: run as Administrator to inspect protected system folders."
                    };
                    if draw_slim_permission_banner(
                        ui,
                        SlimBannerSpec {
                            id_salt: "disk_fda",
                            badge: if cfg!(target_os = "macos") {
                                "Full Disk Access"
                            } else {
                                "Limited Scope"
                            },
                            badge_color: hig_amber(ui),
                            message: msg,
                            action_label: action_lbl,
                            copy_cmd,
                            accent,
                        },
                        &mut self.platform_cache.banner_dismissed_disk_fda,
                    ) {
                        open_macos_privacy_pane(
                            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                        );
                    }
                    if !self.platform_cache.banner_dismissed_disk_fda {
                        ui.add_space(SPACE_SM);
                    }
                }

                // Single-row Scan Root + Rescan + File Locks toolbar.
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let row_w = ui.available_width();
                    let root_w = (row_w - 340.0).clamp(160.0, 320.0);
                    let (pill_txt, pill_col) = if self.disk_scanning {
                        (
                            format!(
                                "Scanning {:.1}% · {} files",
                                self.disk_scan_progress * 100.0,
                                self.disk_report.total_files
                            ),
                            hig_blue(ui),
                        )
                    } else {
                        (
                            format!(
                                "{} files · {} scanned",
                                self.disk_report.total_files,
                                format_bytes(self.disk_report.total_bytes)
                            ),
                            hig_green(ui),
                        )
                    };
                    let mut draw_root_controls = |ui: &mut egui::Ui| {
                        ui.label(RichText::new("Scan Root:").strong());
                        ui.add(
                            egui::TextEdit::singleline(&mut self.disk_scan_path_input)
                                .hint_text("/path/to/scan")
                                .desired_width(root_w),
                        );
                        if ui.button("Rescan").clicked() {
                            let target = PathBuf::from(self.disk_scan_path_input.trim());
                            if target.exists() {
                                self.start_disk_scan(target);
                            }
                        }
                        if ui
                            .button("File Locks...")
                            .on_hover_text(
                                "Inspect which processes hold open file handles on a file or folder.",
                            )
                            .clicked()
                        {
                            self.file_lock_finder.open_dialog();
                        }
                    };
                    if row_w >= 540.0 {
                        ui.horizontal(|ui| {
                            draw_root_controls(ui);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| hig_status_pill(ui, &pill_txt, pill_col),
                            );
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            draw_root_controls(ui);
                            hig_status_pill(ui, &pill_txt, pill_col);
                        });
                    }
                });

                ui.add_space(SPACE_SM);

                if self.disk_subtab == DiskSubTab::Visualizer {
                    let avail_w = ui.available_width().max(480.0);
                    let left_w = (avail_w * 0.56).clamp(280.0, 680.0);
                    ui.horizontal_top(|ui| {
                        // Left Pane: 3D/2D Visualizer
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(
                                        &mut self.disk_shader_mode,
                                        1,
                                        "Mode 1: Ocean Metaballs",
                                    );
                                    ui.selectable_value(
                                        &mut self.disk_shader_mode,
                                        2,
                                        "Mode 2: 48x26 Defrag",
                                    );
                                    ui.selectable_value(
                                        &mut self.disk_shader_mode,
                                        3,
                                        "Mode 3: Vector Tunnel",
                                    );
                                    ui.checkbox(&mut self.disk_patterned, "Hatch Patterns");
                                    if let Some(sel) = self.disk_selected_category {
                                        hig_status_pill(ui, &format!("Filter: {}", sel.label()), accent);
                                        if ui.small_button("Clear").clicked() {
                                            self.disk_selected_category = None;
                                        }
                                    }
                                });
                                ui.add_space(SPACE_SM);
                                let shader_sz = Vec2::new(ui.available_width(), 280.0);
                                let resp = self.embed_disk_shader_with_mode(
                                    ui,
                                    shader_sz,
                                    self.disk_shader_mode,
                                );

                                if self.disk_shader_mode == 3 {
                                    self.disk_hovered_category = None;
                                } else {
                                    let mut fracs = [0.0_f32; 7];
                                    for c in &self.disk_report.categories {
                                        fracs[c.category as usize] = c.share_fraction;
                                    }
                                    let elapsed = if self
                                        .gaming_mode
                                        .visual_throttle()
                                        .background_shaders_paused
                                    {
                                        0.0
                                    } else {
                                        self.start_instant.elapsed().as_secs_f32()
                                    };
                                    let aspect =
                                        resp.rect.width().max(1.0) / resp.rect.height().max(1.0);
                                    let prog = if self.disk_scanning {
                                        self.disk_scan_progress.max(0.05)
                                    } else {
                                        1.0
                                    };
                                    self.disk_hovered_category = resp.hover_pos().and_then(|pos| {
                                        let nx = ((pos.x - resp.rect.min.x)
                                            / resp.rect.width().max(1.0))
                                        .clamp(0.0, 1.0);
                                        let ny = ((pos.y - resp.rect.min.y)
                                            / resp.rect.height().max(1.0))
                                        .clamp(0.0, 1.0);
                                        entry_at_normalized(
                                            (nx, 1.0 - ny),
                                            aspect,
                                            self.disk_shader_mode as u32,
                                            elapsed,
                                            &fracs,
                                            prog,
                                        )
                                    });
                                    if let Some(hov) = self.disk_hovered_category {
                                        if let Some(ct) = self
                                            .disk_report
                                            .categories
                                            .iter()
                                            .find(|c| c.category == hov)
                                        {
                                            resp.clone().on_hover_text(format!(
                                                "{}: {:.1}% ({}, {} files) - click to filter",
                                                hov.label(),
                                                ct.share_fraction * 100.0,
                                                format_bytes(ct.bytes),
                                                ct.file_count
                                            ));
                                        }
                                        if resp.clicked() {
                                            self.disk_selected_category = Some(hov);
                                        }
                                    }
                                }

                                if let Some(sel) = self.disk_selected_category {
                                    ui.add_space(SPACE_SM);
                                    ui.label(
                                        RichText::new(format!(
                                            "Filtered Subdirectories ({})",
                                            sel.label()
                                        ))
                                        .strong(),
                                    );
                                    let sub_matches: Vec<_> = self
                                        .disk_report
                                        .root_node
                                        .children
                                        .iter()
                                        .filter(|n| n.category == sel)
                                        .take(8)
                                        .collect();
                                    if sub_matches.is_empty() {
                                        ui.label(
                                            RichText::new(
                                                "No top-level subdirectories match this category.",
                                            )
                                            .color(ui.visuals().weak_text_color()),
                                        );
                                    } else {
                                        egui::ScrollArea::vertical()
                                            .id_salt("disk_filtered_subdirs_scroll")
                                            .auto_shrink([false, true])
                                            .max_height(120.0)
                                            .show(ui, |ui| {
                                                for node in sub_matches {
                                                    ui.label(format!(
                                                        "• {}: {} ({} files)",
                                                        node.full_path,
                                                        format_bytes(node.size),
                                                        node.file_count
                                                    ));
                                                }
                                            });
                                    }
                                }
                            });

                            ui.add_space(SPACE_SM);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        hig_card_header(
                                            ui,
                                            "History",
                                            "Saved disk scan snapshots.",
                                            accent,
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::TOP),
                                        |ui| {
                                            if ui.small_button("Save Snapshot").clicked() {
                                                let _ = self.disk_store.save_disk_snapshot(
                                                    &self.disk_report,
                                                    Some("GUI Disk Scan"),
                                                );
                                                self.disk_snapshots = self
                                                    .disk_store
                                                    .list_disk_snapshots(None)
                                                    .unwrap_or_default();
                                            }
                                        },
                                    );
                                });
                                if let Some(latest) = self.disk_snapshots.first() {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} saved · Latest #{}: {} ({} files)",
                                            self.disk_snapshots.len(),
                                            latest.id,
                                            format_bytes(latest.total_bytes),
                                            latest.total_files
                                        ))
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(ui.visuals().weak_text_color()),
                                    );
                                    if let Some(ref diff) = self.disk_diff {
                                        ui.label(
                                            RichText::new(format!(
                                                "Diff #{} -> #{}: {:+} bytes",
                                                diff.baseline_id,
                                                diff.target_id,
                                                diff.total_delta_bytes
                                            ))
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(accent),
                                        );
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("No snapshots saved yet.")
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                }
                            });
                        });

                        ui.add_space(SPACE_SM);

                        // Right Pane: File Type + Largest Folders
                        let right_w = ui.available_width().max(220.0);
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                hig_card_header(
                                    ui,
                                    "File Type",
                                    "Click a category to highlight and filter subdirectories.",
                                    accent,
                                );
                                egui::Grid::new("disk_filetype_summary_grid")
                                    .num_columns(3)
                                    .striped(true)
                                    .spacing([10.0, 4.0])
                                    .show(ui, |ui| {
                                        for cat in &self.disk_report.categories {
                                            let is_sel =
                                                self.disk_selected_category == Some(cat.category);
                                            let is_hov =
                                                self.disk_hovered_category == Some(cat.category);
                                            let col = srgb_to_color32(
                                                cat.category.default_color_srgb(),
                                            );
                                            let lbl_txt =
                                                RichText::new(cat.category.label()).color(col);
                                            let lbl_txt = if is_sel || is_hov {
                                                lbl_txt.strong()
                                            } else {
                                                lbl_txt
                                            };
                                            if ui.selectable_label(is_sel, lbl_txt).clicked() {
                                                self.disk_selected_category = if is_sel {
                                                    None
                                                } else {
                                                    Some(cat.category)
                                                };
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1}%",
                                                    cat.share_fraction * 100.0
                                                ))
                                                .monospace(),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} ({})",
                                                    format_bytes(cat.bytes),
                                                    cat.file_count
                                                ))
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                            );
                                            ui.end_row();
                                        }
                                    });
                            });

                            ui.add_space(SPACE_SM);
                            hig_card(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                hig_card_header(
                                    ui,
                                    "Largest Folders",
                                    "Top directories consuming scanned storage.",
                                    accent,
                                );
                                draw_disk_top_entries_list(
                                    ui,
                                    "Scan a directory to list top folders.",
                                    "disk_top_dirs_scroll",
                                    120.0,
                                    &self.disk_report.top_directories,
                                    8,
                                    accent,
                                );
                            });
                        });
                    });
                } else if self.disk_subtab == DiskSubTab::Volumes {
                    hig_card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                let (insp_title, insp_sub) = match HostPlatform::current() {
                                    HostPlatform::MacOs => (
                                        "Physical Storage Inspector (diskutil)",
                                        "Hardware disk models, bus protocol, SMART status, and quick Finder actions.",
                                    ),
                                    HostPlatform::Windows => (
                                        "Physical Storage Inspector",
                                        "Mounted drives, filesystem type, capacity, and quick File Explorer actions.",
                                    ),
                                    HostPlatform::Linux => (
                                        "Physical Storage Inspector",
                                        "Block devices, filesystem type, SMART health, and quick file manager actions.",
                                    ),
                                };
                                hig_card_header(ui, insp_title, insp_sub, accent);
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::TOP),
                                |ui| {
                                    if ui.button("Refresh Hardware").clicked()
                                        && !self.storage_inspector_loading
                                    {
                                        self.storage_inspector_loading = true;
                                        let slot = Arc::clone(&self.storage_inspector_slot);
                                        std::thread::spawn(move || {
                                            let data = collect_storage_inspector();
                                            *slot.lock().unwrap_or_else(|e| e.into_inner()) =
                                                Some(data);
                                        });
                                    }
                                },
                            );
                        });
                        if self.storage_inspector_loading {
                            ui.label(
                                RichText::new("Inspecting physical storage devices...")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        } else if self.storage_inspector.is_empty() {
                            ui.label(
                                RichText::new("No physical storage devices reported.")
                                    .color(ui.visuals().weak_text_color()),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("storage_inspector_scroll")
                                .auto_shrink([false, true])
                                .max_height(200.0)
                                .show(ui, |ui| {
                                    for dev in &self.storage_inspector {
                                        ui.horizontal_wrapped(|ui| {
                                            let mount_str = dev.mount_point.as_deref().unwrap_or("-");
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} [{}]",
                                                    dev.model_name, dev.bsd_name
                                                ))
                                                .strong(),
                                            );
                                            hig_status_pill(ui, &dev.protocol, hig_blue(ui));
                                            let smart_col =
                                                if dev.smart_status.eq_ignore_ascii_case("Verified")
                                                {
                                                    hig_green(ui)
                                                } else {
                                                    hig_amber(ui)
                                                };
                                            hig_status_pill(
                                                ui,
                                                &format!("SMART: {}", dev.smart_status),
                                                smart_col,
                                            );
                                            ui.label(format!(
                                                "FS: {} · Free: {} / {} · Mount: {}",
                                                dev.file_system.as_deref().unwrap_or("Unknown"),
                                                format_bytes(dev.available_bytes),
                                                format_bytes(dev.total_bytes),
                                                mount_str
                                            ));
                                            if let Some(m) = &dev.mount_point {
                                                if ui
                                                    .small_button(
                                                        HostPlatform::current()
                                                            .reveal_in_file_manager_label(),
                                                    )
                                                    .clicked()
                                                {
                                                    if cfg!(target_os = "macos") {
                                                        let _ = std::process::Command::new(
                                                            "/usr/bin/open",
                                                        )
                                                        .args(["-R", m.as_str()])
                                                        .spawn();
                                                    } else if cfg!(target_os = "windows") {
                                                        let _ =
                                                            std::process::Command::new("explorer")
                                                                .arg(m.as_str())
                                                                .spawn();
                                                    } else {
                                                        let _ =
                                                            std::process::Command::new("xdg-open")
                                                                .arg(m.as_str())
                                                                .spawn();
                                                    }
                                                }
                                                if dev.is_ejectable && ui.small_button("Eject").clicked()
                                                {
                                                    let _ = std::process::Command::new(
                                                        "/usr/sbin/diskutil",
                                                    )
                                                    .args(["eject", m.as_str()])
                                                    .spawn();
                                                }
                                            }
                                        });
                                        ui.add_space(SPACE_XS);
                                    }
                                });
                        }
                    });
                    ui.add_space(SPACE_SM);
                }

                draw_disk_space_extra_tabs(
                    ui,
                    self.disk_subtab,
                    &self.disk_report,
                    &mut self.treemap_rects,
                    &mut self.treemap_last_size,
                    &self.dup_groups_slot,
                    &mut self.dup_scanning,
                    &mut self.disk_store,
                    &mut self.disk_snapshots,
                    &mut self.disk_diff,
                    &self.platform_cache.volumes,
                    accent,
                );
            });
    }

    pub(crate) fn embed_disk_shader_with_mode(
        &self,
        ui: &mut egui::Ui,
        size: Vec2,
        mode: i32,
    ) -> egui::Response {
        let elapsed = if self.gaming_mode.visual_throttle().background_shaders_paused {
            0.0
        } else {
            self.start_instant.elapsed().as_secs_f32()
        };
        let pass = if mode == 3 {
            ShaderPassKind::VectorTunnel {
                time_sec: elapsed,
                viewport: [size.x.max(1.0), size.y.max(1.0)],
                edr_headroom: self.edr_headroom,
            }
        } else {
            let progress = if self.disk_scanning {
                self.disk_scan_progress.clamp(0.02, 1.0)
            } else {
                1.0
            };
            let uniforms = GpuDiskUniforms {
                viewport: [size.x.max(1.0), size.y.max(1.0)],
                time: elapsed,
                progress,
                completion: self.disk_scan_completion,
                blob_count: (self.disk_blobs.len().min(16)) as i32,
                mode,
                water_level: self.disk_water_level,
                patterned: i32::from(self.disk_patterned),
                flat: i32::from(self.gaming_mode.active),
                _pad0: [0.0, 0.0],
                ground: [0.04, 0.06, 0.09, 1.0],
                empty: [0.08, 0.10, 0.14, 1.0],
            };
            ShaderPassKind::DiskSpace {
                blobs: self.disk_blobs.clone(),
                uniforms,
            }
        };
        embed_wgsl_pass(ui, self.target_format, size, pass)
    }
}

pub(crate) fn empty_disk_report(root: &Path) -> DiskScanReport {
    let categories = DiskCategory::ALL
        .iter()
        .map(|&cat| CategoryTotal {
            category: cat,
            bytes: 0,
            file_count: 0,
            share_fraction: 1.0 / 7.0,
        })
        .collect();
    DiskScanReport {
        root_path: CompactString::from(root.to_string_lossy().as_ref()),
        total_bytes: 0,
        total_files: 0,
        categories,
        root_node: DiskNode {
            name: CompactString::from(root.file_name().and_then(|s| s.to_str()).unwrap_or("root")),
            full_path: CompactString::from(root.to_string_lossy().as_ref()),
            is_dir: true,
            size: 0,
            file_count: 0,
            folder_count: 0,
            category: DiskCategory::Other,
            children: Vec::new(),
        },
        top_directories: Vec::new(),
        largest_files: Vec::new(),
    }
}

#[cfg(test)]
mod disk_space_wave4_tests {
    use super::*;

    #[test]
    fn disk_subtab_strip_round_trips_spec_order() {
        assert_eq!(DiskSubTab::default(), DiskSubTab::Treemap);
        assert_eq!(
            DISK_SUBTAB_LABELS,
            ["Treemap", "3D View", "Duplicates", "Snapshots", "Volumes"]
        );
        for (idx, tab) in [
            DiskSubTab::Treemap,
            DiskSubTab::Visualizer,
            DiskSubTab::Duplicates,
            DiskSubTab::Snapshots,
            DiskSubTab::Volumes,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(disk_subtab_to_index(tab), idx);
            assert_eq!(disk_subtab_from_index(idx), tab);
        }
    }

    #[test]
    fn nested_treemap_handles_hierarchy_and_zero_bounds() {
        let tree = vec![DiskNode {
            name: CompactString::from("Applications"),
            full_path: CompactString::from("/Applications"),
            is_dir: true,
            size: 1000,
            file_count: 2,
            folder_count: 1,
            category: DiskCategory::Code,
            children: vec![
                DiskNode {
                    name: CompactString::from("AppA.app"),
                    full_path: CompactString::from("/Applications/AppA.app"),
                    is_dir: true,
                    size: 600,
                    file_count: 1,
                    folder_count: 0,
                    category: DiskCategory::Code,
                    children: Vec::new(),
                },
                DiskNode {
                    name: CompactString::from("AppB.app"),
                    full_path: CompactString::from("/Applications/AppB.app"),
                    is_dir: false,
                    size: 400,
                    file_count: 1,
                    folder_count: 0,
                    category: DiskCategory::Media,
                    children: Vec::new(),
                },
            ],
        }];

        let mut zero_out = Vec::new();
        compute_nested_treemap_rects(
            &tree,
            RectBounds {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            0,
            2,
            &mut zero_out,
        );
        assert!(zero_out.is_empty());

        let mut out = Vec::new();
        compute_nested_treemap_rects(
            &tree,
            RectBounds {
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 240.0,
            },
            0,
            2,
            &mut out,
        );
        assert!(
            out.iter()
                .any(|t| t.depth == 0 && t.full_path == "/Applications")
        );
        assert!(
            out.iter()
                .any(|t| t.depth == 1 && t.full_path == "/Applications/AppA.app")
        );
        for t in &out {
            assert!(
                t.x.is_finite() && t.y.is_finite() && t.width.is_finite() && t.height.is_finite()
            );
        }
    }
}
