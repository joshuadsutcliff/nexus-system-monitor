#![forbid(unsafe_code)]

use crate::faces::{ColumnDisplayStyle, TableColumnConfig, default_app_columns};
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_CAPTION};
use crate::views::platform_cache::{AppSortColumn, PlatformDataCache};
use crate::widgets::banners::open_macos_privacy_pane;
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_card_header, hig_columns_2_equal_idx, hig_gray, hig_green,
    hig_status_pill, hig_view_header,
};
use crate::widgets::columns::draw_configure_columns_panel;
use crate::widgets::format::format_bytes;
use crate::widgets::meters::draw_inline_hbar_w;
use crate::widgets::sparklines::draw_inline_sparkline_w;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use nexus_collectors_macos::system_ops::{resolve_related_files, uninstall_app_to_trash};
use nexus_core::HostPlatform;
use std::path::PathBuf;

pub fn draw_installed_apps_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    accent: Color32,
) -> bool {
    let mut cols_dirty = false;
    cache.poll_async_workers();
    if cache.installed_apps.is_empty() && !cache.apps_loading {
        cache.trigger_apps_refresh();
    }

    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "Installed Applications & Storage Footprint",
        match plat {
            HostPlatform::MacOs => {
                "Inspect application bundle sizes, live processor and memory usage, and associated Library support files."
            }
            HostPlatform::Windows => {
                "Inspect installed Windows applications, estimated package sizes, and live processor and memory usage."
            }
            HostPlatform::Linux => {
                "Inspect installed desktop applications, package sizes, and live processor and memory usage."
            }
        },
        accent,
    );

    let total_apps = cache.installed_apps.len();
    let running_apps = cache
        .installed_apps
        .iter()
        .filter(|app| {
            cache
                .app_live_usage
                .get(&app.path)
                .is_some_and(|u| u.cpu_percent > 0.0 || u.memory_bytes > 0)
        })
        .count();
    let measured_count = cache
        .installed_apps
        .iter()
        .filter(|a| a.size_bytes.is_some())
        .count();
    let combined_bytes: u64 = cache
        .installed_apps
        .iter()
        .filter_map(|a| a.size_bytes)
        .sum();
    let footprint_val = if measured_count == 0 && cache.apps_loading {
        "Measuring...".to_string()
    } else {
        format_bytes(combined_bytes)
    };

    let q = cache.apps_filter.trim().to_ascii_lowercase();
    let mut sorted_apps: Vec<usize> = cache
        .installed_apps
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            q.is_empty()
                || a.name.to_ascii_lowercase().contains(&q)
                || a.bundle_id.to_ascii_lowercase().contains(&q)
        })
        .map(|(idx, _)| idx)
        .collect();
    let sort_col = cache.apps_sort_column;
    let sort_desc = cache.apps_sort_descending;
    sorted_apps.sort_by(|&ia, &ib| {
        let a = &cache.installed_apps[ia];
        let b = &cache.installed_apps[ib];
        let ua = cache.app_live_usage.get(&a.path);
        let ub = cache.app_live_usage.get(&b.path);
        let ord = match sort_col {
            AppSortColumn::Name => a
                .name
                .as_str()
                .to_ascii_lowercase()
                .cmp(&b.name.as_str().to_ascii_lowercase()),
            AppSortColumn::Version => a
                .version
                .as_str()
                .to_ascii_lowercase()
                .cmp(&b.version.as_str().to_ascii_lowercase()),
            AppSortColumn::Size => a.size_bytes.unwrap_or(0).cmp(&b.size_bytes.unwrap_or(0)),
            AppSortColumn::Cpu => ua
                .map_or(0.0, |u| u.cpu_percent)
                .partial_cmp(&ub.map_or(0.0, |u| u.cpu_percent))
                .unwrap_or(std::cmp::Ordering::Equal),
            AppSortColumn::Memory => ua
                .map_or(0, |u| u.memory_bytes)
                .cmp(&ub.map_or(0, |u| u.memory_bytes)),
            AppSortColumn::BundleId => a
                .bundle_id
                .as_str()
                .to_ascii_lowercase()
                .cmp(&b.bundle_id.as_str().to_ascii_lowercase()),
        };
        let directed = if sort_desc { ord.reverse() } else { ord };
        directed.then_with(|| ia.cmp(&ib))
    });
    let filtered_count = sorted_apps.len();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.apps_filter)
                    .hint_text("App name or identifier...")
                    .desired_width(220.0),
            );
            if ui.button("Rescan").clicked() {
                cache.trigger_apps_refresh();
            }
            if ui
                .selectable_label(cache.app_columns_open, "Configure Columns...")
                .clicked()
            {
                cache.app_columns_open = !cache.app_columns_open;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if cache.apps_loading {
                    hig_status_pill(ui, "Scanning...", hig_blue(ui));
                } else {
                    hig_status_pill(
                        ui,
                        &format!("{filtered_count} of {total_apps} apps · {running_apps} running · {footprint_val}"),
                        if filtered_count == 0 {
                            hig_gray(ui)
                        } else {
                            accent
                        },
                    );
                }
            });
        });
        if cache.app_columns_open {
            ui.add_space(SPACE_XS);
            if draw_configure_columns_panel(
                ui,
                "apps_cols",
                &mut cache.app_columns,
                default_app_columns,
                accent,
            ) {
                cols_dirty = true;
            }
        }
    });
    if !cache.app_uninstall_status.is_empty() {
        ui.add_space(SPACE_XS);
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(&cache.app_uninstall_status).color(accent));
        });
    }
    ui.add_space(SPACE_SM);

    let mut inspect_idx: Option<usize> = None;
    let max_app_bytes = cache
        .installed_apps
        .iter()
        .filter_map(|a| a.size_bytes)
        .max()
        .unwrap_or(1)
        .max(1) as f64;
    let visible_cols: Vec<TableColumnConfig> = cache
        .app_columns
        .iter()
        .filter(|c| c.style != ColumnDisplayStyle::Hidden)
        .cloned()
        .collect();
    let table_h = (ui.available_height() - 96.0).clamp(240.0, 480.0);

    hig_columns_2_equal_idx(ui, "installed_apps_split", |col_ui, col_idx| {
        if col_idx == 0 {
            hig_card(col_ui, |ui| {
                ui.set_min_width(ui.available_width());
                let apps_card_sub = match plat {
                    HostPlatform::MacOs => {
                        "Click any app to inspect its bundle footprint and ~/Library support files."
                    }
                    HostPlatform::Windows => {
                        "Click any application to inspect its installation path, registry size, and AppData support files."
                    }
                    HostPlatform::Linux => {
                        "Click any application to inspect its package path, footprint, and XDG config/cache files."
                    }
                };
                hig_card_header(ui, "Applications", apps_card_sub, accent);
                if cache.installed_apps.is_empty() && cache.apps_loading {
                    ui.label(
                        RichText::new("Scanning installed applications...")
                            .color(ui.visuals().weak_text_color()),
                    );
                } else if sorted_apps.is_empty() {
                    ui.label(
                        RichText::new("No applications match the current filter.")
                            .color(ui.visuals().weak_text_color()),
                    );
                } else {
                    let slim_app_list = visible_cols.len() <= 2;
                    let name_col_w = if slim_app_list {
                        (ui.available_width() - 160.0).clamp(180.0, 320.0)
                    } else {
                        166.0
                    };
                    let size_bar_w = if slim_app_list { 64.0 } else { 32.0 };
                    egui::ScrollArea::both()
                        .id_salt("apps_list_scroll")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .max_height(table_h)
                        .show(ui, |ui| {
                            egui::Grid::new("apps_grid")
                                .num_columns(visible_cols.len().max(1))
                                .striped(true)
                                .spacing([7.0, 5.0])
                                .show(ui, |ui| {
                                    let cur_sort_col = cache.apps_sort_column;
                                    let cur_sort_desc = cache.apps_sort_descending;
                                    for c in &visible_cols {
                                        if let Some(sc) = AppSortColumn::from_column_id(c.id.as_str())
                                        {
                                            let is_active = cur_sort_col == sc;
                                            let hdr_color = if is_active {
                                                accent
                                            } else {
                                                ui.visuals().strong_text_color()
                                            };
                                            let inner = ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = SPACE_XS;
                                                if is_active {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        Vec2::new(SPACE_SM, SPACE_XS + 2.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    let pts = if cur_sort_desc {
                                                        vec![
                                                            r.left_top(),
                                                            r.right_top(),
                                                            r.center_bottom(),
                                                        ]
                                                    } else {
                                                        vec![
                                                            r.left_bottom(),
                                                            r.right_bottom(),
                                                            r.center_top(),
                                                        ]
                                                    };
                                                    ui.painter().add(egui::Shape::convex_polygon(
                                                        pts,
                                                        hdr_color,
                                                        Stroke::NONE,
                                                    ));
                                                }
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(c.label.as_str())
                                                            .strong()
                                                            .color(hdr_color),
                                                    )
                                                    .selectable(false),
                                                );
                                            });
                                            let resp = ui
                                                .interact(
                                                    inner.response.rect,
                                                    ui.scope_id().with(("app_hdr", c.id.as_str())),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(
                                                    "Click to sort column (toggles high-to-low / low-to-high)",
                                                );
                                            if resp.clicked() {
                                                if cache.apps_sort_column == sc {
                                                    cache.apps_sort_descending =
                                                        !cache.apps_sort_descending;
                                                } else {
                                                    cache.apps_sort_column = sc;
                                                    cache.apps_sort_descending =
                                                        sc.default_descending();
                                                }
                                            }
                                        } else {
                                            ui.label(RichText::new(c.label.as_str()).strong());
                                        }
                                    }
                                    ui.end_row();
                                    for idx in sorted_apps.iter().copied().take(180) {
                                        let app = &cache.installed_apps[idx];
                                        let selected = cache.selected_app_idx == Some(idx);
                                        let usage = cache.app_live_usage.get(&app.path);
                                        let is_running = usage
                                            .is_some_and(|u| u.cpu_percent > 0.0 || u.memory_bytes > 0);
                                        for c in &visible_cols {
                                            match c.id.as_str() {
                                                "name" => {
                                                    ui.allocate_ui(
                                                        Vec2::new(name_col_w, 20.0),
                                                        |ui| {
                                                            ui.horizontal(|ui| {
                                                                let name_max_w = if is_running {
                                                                    (name_col_w - 64.0).max(102.0)
                                                                } else {
                                                                    (name_col_w - 4.0).max(162.0)
                                                                };
                                                                ui.allocate_ui(
                                                                    Vec2::new(name_max_w, 20.0),
                                                                    |ui| {
                                                                        let mut lbl = egui::Label::new(
                                                                            RichText::new(
                                                                                app.name.as_str(),
                                                                            )
                                                                            .color(if selected {
                                                                                accent
                                                                            } else {
                                                                                ui.visuals()
                                                                                    .text_color()
                                                                            }),
                                                                        )
                                                                        .truncate()
                                                                        .sense(egui::Sense::click());
                                                                        if selected {
                                                                            lbl = lbl.selectable(false);
                                                                        }
                                                                        let resp = ui
                                                                            .add(lbl)
                                                                            .on_hover_text(
                                                                                app.name.as_str(),
                                                                            );
                                                                        if resp.clicked() {
                                                                            inspect_idx = Some(idx);
                                                                        }
                                                                    },
                                                                );
                                                                if is_running {
                                                                    hig_status_pill(
                                                                        ui,
                                                                        "Running",
                                                                        hig_green(ui),
                                                                    );
                                                                }
                                                            });
                                                        },
                                                    );
                                                }
                                                "version" => {
                                                    ui.allocate_ui(
                                                        Vec2::new(50.0, 20.0),
                                                        |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    app.version.as_str(),
                                                                )
                                                                .truncate(),
                                                            )
                                                            .on_hover_text(app.version.as_str());
                                                        },
                                                    );
                                                }
                                                "size" => {
                                                    let sz_str = app
                                                        .size_bytes
                                                        .map(format_bytes)
                                                        .unwrap_or_else(|| {
                                                            if plat.is_macos() {
                                                                "Measuring...".to_string()
                                                            } else {
                                                                "Unknown".to_string()
                                                            }
                                                        });
                                                    if c.style == ColumnDisplayStyle::HorizontalBar {
                                                        let frac = (app.size_bytes.unwrap_or(0)
                                                            as f64
                                                            / max_app_bytes)
                                                            as f32;
                                                        draw_inline_hbar_w(
                                                            ui, size_bar_w, frac, &sz_str, accent,
                                                        );
                                                    } else {
                                                        ui.label(sz_str);
                                                    }
                                                }
                                                "cpu" => {
                                                    let cpu_pct =
                                                        usage.map_or(0.0, |u| u.cpu_percent);
                                                    let lbl = format!("{cpu_pct:.1}%");
                                                    match c.style {
                                                        ColumnDisplayStyle::LineChart => {
                                                            if let Some(u) = usage {
                                                                draw_inline_sparkline_w(
                                                                    ui,
                                                                    36.0,
                                                                    &u.cpu_history,
                                                                    false,
                                                                    &lbl,
                                                                    accent,
                                                                );
                                                            } else {
                                                                ui.label(lbl);
                                                            }
                                                        }
                                                        ColumnDisplayStyle::LineChartScaled100 => {
                                                            if let Some(u) = usage {
                                                                draw_inline_sparkline_w(
                                                                    ui,
                                                                    36.0,
                                                                    &u.cpu_history,
                                                                    true,
                                                                    &lbl,
                                                                    accent,
                                                                );
                                                            } else {
                                                                ui.label(lbl);
                                                            }
                                                        }
                                                        ColumnDisplayStyle::HorizontalBar => {
                                                            draw_inline_hbar_w(
                                                                ui,
                                                                32.0,
                                                                (cpu_pct / 100.0) as f32,
                                                                &lbl,
                                                                accent,
                                                            );
                                                        }
                                                        _ => {
                                                            ui.label(lbl);
                                                        }
                                                    }
                                                }
                                                "mem" => {
                                                    let mem_b =
                                                        usage.map_or(0, |u| u.memory_bytes);
                                                    let total_ram = cache.hardware.as_deref().map_or(
                                                        16_u64 * 1024 * 1024 * 1024,
                                                        |h| h.total_ram_bytes.max(1),
                                                    );
                                                    let lbl = format_bytes(mem_b);
                                                    if c.style == ColumnDisplayStyle::HorizontalBar {
                                                        let frac = (mem_b as f64
                                                            / total_ram as f64)
                                                            as f32;
                                                        draw_inline_hbar_w(
                                                            ui, 30.0, frac, &lbl, accent,
                                                        );
                                                    } else {
                                                        ui.label(lbl);
                                                    }
                                                }
                                                "bundle_id" => {
                                                    ui.allocate_ui(
                                                        Vec2::new(150.0, 20.0),
                                                        |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(
                                                                        app.bundle_id.as_str(),
                                                                    )
                                                                    .color(
                                                                        ui.visuals()
                                                                            .weak_text_color(),
                                                                    ),
                                                                )
                                                                .truncate(),
                                                            )
                                                            .on_hover_text(app.bundle_id.as_str());
                                                        },
                                                    );
                                                }
                                                "inspect" => {
                                                    if ui.small_button("Inspect").clicked() {
                                                        inspect_idx = Some(idx);
                                                    }
                                                }
                                                _ => {
                                                    ui.label("-");
                                                }
                                            }
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
        } else {
            hig_card(col_ui, |ui| {
                ui.set_min_width(ui.available_width());
                let (uninst_title, uninst_sub) = match plat {
                    HostPlatform::MacOs => (
                        "App Footprint & Safe Trash Uninstaller",
                        "Compare the .app bundle size against ~/Library caches and containers before moving items to Trash.",
                    ),
                    HostPlatform::Windows => (
                        "App Footprint & Uninstaller",
                        "Inspect the application install footprint and AppData support files before moving items to Recycle Bin.",
                    ),
                    HostPlatform::Linux => (
                        "App Footprint & Uninstaller",
                        "Inspect the application footprint and XDG config/cache files before moving items to Trash.",
                    ),
                };
                hig_card_header(ui, uninst_title, uninst_sub, accent);
                if let Some(idx) = cache.selected_app_idx
                    && let Some(app) = cache.installed_apps.get(idx).cloned()
                {
                    let bundle_bytes = app.size_bytes.unwrap_or(0);
                    let selected_related_bytes: u64 = cache
                        .selected_app_related
                        .iter()
                        .filter(|(_, checked)| *checked)
                        .map(|(r, _)| r.size_bytes)
                        .sum();
                    let total_footprint = bundle_bytes.saturating_add(selected_related_bytes);

                    ui.label(
                        RichText::new(format!("{} (v{})", app.name, app.version))
                            .font(FontId::proportional(14.0))
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!("{} · {}", app.bundle_id, app.path))
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(SPACE_XS);

                    // Visual stacked App vs Support bar
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(120.0), 14.0),
                        egui::Sense::hover(),
                    );
                    let painter = ui.painter_at(bar_rect);
                    let track = if ui.visuals().dark_mode {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 22)
                    } else {
                        Color32::from_rgba_unmultiplied(15, 23, 42, 18)
                    };
                    painter.rect_filled(bar_rect, CornerRadius::same(4), track);
                    let denom = (total_footprint.max(1)) as f64;
                    let bundle_w = ((bundle_bytes as f64 / denom) as f32) * bar_rect.width();
                    let lib_w = ((selected_related_bytes as f64 / denom) as f32) * bar_rect.width();
                    let bundle_col = hig_blue(ui);
                    let lib_col = hig_amber(ui);
                    if bundle_w > 0.5 {
                        painter.rect_filled(
                            Rect::from_min_size(
                                bar_rect.min,
                                Vec2::new(bundle_w, bar_rect.height()),
                            ),
                            CornerRadius::same(3),
                            bundle_col,
                        );
                    }
                    if lib_w > 0.5 {
                        painter.rect_filled(
                            Rect::from_min_size(
                                Pos2::new(bar_rect.min.x + bundle_w, bar_rect.min.y),
                                Vec2::new(lib_w, bar_rect.height()),
                            ),
                            CornerRadius::same(3),
                            lib_col,
                        );
                    }
                    ui.add_space(SPACE_XS);
                    let (bundle_lbl, support_lbl) = match plat {
                        HostPlatform::MacOs => ("* .app Bundle", "* ~/Library Support"),
                        HostPlatform::Windows => ("* Application Size", "* AppData Support"),
                        HostPlatform::Linux => ("* Package Size", "* XDG Config/Cache"),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            bundle_col,
                            format!("{bundle_lbl}: {}", format_bytes(bundle_bytes)),
                        );
                        ui.colored_label(
                            lib_col,
                            format!("{support_lbl}: {}", format_bytes(selected_related_bytes)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Total Reclaimable: {}",
                                format_bytes(total_footprint)
                            ))
                            .strong(),
                        );
                    });
                    ui.separator();

                    egui::ScrollArea::vertical()
                        .id_salt("app_related_scroll")
                        .auto_shrink([false, true])
                        .max_height((table_h - 170.0).clamp(120.0, 260.0))
                        .show(ui, |ui| {
                            if cache.selected_app_related.is_empty() {
                                if plat.is_macos() {
                                    ui.label("No matching ~/Library support, cache, or container items found.");
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("Sandboxed container sizes require Full Disk Access:")
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                        if ui.small_button("Open Full Disk Access").clicked() {
                                            open_macos_privacy_pane(
                                                "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                                            );
                                        }
                                    });
                                } else {
                                    ui.label("No matching user support or cache directories found.");
                                }
                            }
                            for (rel, checked) in &mut cache.selected_app_related {
                                ui.checkbox(
                                    checked,
                                    format!(
                                        "[{}] {} ({})",
                                        rel.category,
                                        rel.path,
                                        format_bytes(rel.size_bytes)
                                    ),
                                );
                            }
                        });
                    ui.separator();
                    let move_btn_label = format!(
                        "Move App + {} Selected Related to {}",
                        cache
                            .selected_app_related
                            .iter()
                            .filter(|(_, c)| *c)
                            .count(),
                        plat.trash_noun()
                    );
                    let move_btn_tip = match plat {
                        HostPlatform::MacOs => {
                            "Moves the .app bundle and checked ~/Library support items to ~/.Trash (recoverable via Finder)."
                        }
                        HostPlatform::Windows => {
                            "Moves the selected application files to the Recycle Bin (recoverable via File Explorer)."
                        }
                        HostPlatform::Linux => {
                            "Moves the selected application files to the user Trash folder."
                        }
                    };
                    if ui
                        .button(move_btn_label)
                        .on_hover_text(move_btn_tip)
                        .clicked()
                    {
                        let paths: Vec<PathBuf> = cache
                            .selected_app_related
                            .iter()
                            .filter(|(_, c)| *c)
                            .map(|(r, _)| PathBuf::from(r.path.as_str()))
                            .collect();
                        match uninstall_app_to_trash(&app, &paths) {
                            Ok(receipt) => {
                                cache.app_uninstall_status = format!(
                                    "Moved {} item(s) for '{}' to {} ({} failed)",
                                    receipt.trashed_paths.len(),
                                    receipt.app_name,
                                    plat.trash_noun(),
                                    receipt.failed_paths.len()
                                );
                                cache.selected_app_idx = None;
                                cache.selected_app_related.clear();
                                cache.trigger_apps_refresh();
                            }
                            Err(err) => {
                                cache.app_uninstall_status = err;
                            }
                        }
                    }
                    if plat.is_macos()
                        && (cache
                            .app_uninstall_status
                            .contains("Operation not permitted")
                            || cache.app_uninstall_status.contains("permission")
                            || cache.app_uninstall_status.contains("failed"))
                    {
                        ui.add_space(SPACE_XS);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new("macOS blocked moving this app:")
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .color(hig_amber(ui)),
                            );
                            if ui.small_button("Open App Management").clicked() {
                                open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles",
                                );
                            }
                        });
                    }
                } else {
                    hig_status_pill(ui, "No App Selected", hig_gray(ui));
                    ui.add_space(SPACE_XS);
                    let empty_hint = match plat {
                        HostPlatform::MacOs => {
                            "Select an application from the list on the left to inspect its bundle size, ~/Library footprint, and Trash uninstall options."
                        }
                        HostPlatform::Windows => {
                            "Select an application from the list on the left to inspect its installation size, AppData footprint, and Recycle Bin options."
                        }
                        HostPlatform::Linux => {
                            "Select an application from the list on the left to inspect its package footprint and Trash options."
                        }
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(empty_hint).color(ui.visuals().weak_text_color()),
                        )
                        .wrap(),
                    );
                }
                if plat.is_macos() {
                    ui.add_space(SPACE_SM);
                    egui::CollapsingHeader::new(
                        RichText::new("macOS Privacy Permissions")
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(ui.visuals().weak_text_color()),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("Full Disk Access")
                                .on_hover_text(
                                    "Grant Full Disk Access so Nexus can inspect ~/Library/Containers sizes",
                                )
                                .clicked()
                            {
                                open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                                );
                            }
                            if ui
                                .small_button("App Management")
                                .on_hover_text(
                                    "Grant App Management so Nexus can move protected app bundles to Trash",
                                )
                                .clicked()
                            {
                                open_macos_privacy_pane(
                                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles",
                                );
                            }
                        });
                    });
                }
            });
        }
    });

    if let Some(idx) = inspect_idx
        && let Some(app) = cache.installed_apps.get(idx)
    {
        cache.selected_app_idx = Some(idx);
        let rel = resolve_related_files(app);
        cache.selected_app_related = rel.into_iter().map(|r| (r, true)).collect();
    }
    cols_dirty
}
