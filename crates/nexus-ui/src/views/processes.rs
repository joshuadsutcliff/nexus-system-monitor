#![forbid(unsafe_code)]

use crate::confirm::ProcAction;
use crate::desktop::{GuiApp, UserEvent};
use crate::faces::{ColumnDisplayStyle, TableColumnConfig, default_process_columns};
use crate::theme::spacing::{
    ROW_HEIGHT, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION,
};
use crate::views::{Destination, GuiView};
use crate::views::{ProcessGroupingMode, ProcessTableRowView};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_gray, hig_green, hig_purple, hig_red, hig_status_pill,
    hig_view_header,
};
use crate::widgets::columns::draw_configure_columns_panel;
use crate::widgets::format::{measured_opt, measured_zero, metric_mib, srgb_rgba_to_color32};
use crate::widgets::kit::{KitButtonKind, kit_button, kit_segmented_selector};
use crate::widgets::meters::draw_inline_hbar;
use crate::widgets::motion::view_motion_key;
use crate::widgets::sparklines::draw_inline_sparkline;
use compact_str::CompactString;
use egui::{Color32, CornerRadius, FontId, Key, Pos2, RichText, Stroke, Vec2};
use nexus_automation::{ActionCoordinator, ActionError, ActionRequest, ProcessAction};
use nexus_core::{MetricReading, ProcessKey};
use std::sync::{Arc, Mutex};

impl GuiApp {
    pub(crate) fn draw_processes_view(&mut self, ui: &mut egui::Ui, accent: Color32) -> bool {
        let mut cols_dirty = false;
        let total_procs = self.snapshot.processes.len();
        let user_procs = self
            .snapshot
            .processes
            .iter()
            .filter(|p| p.key.uid.is_some_and(|u| u >= 500))
            .count();
        let daemon_procs = total_procs.saturating_sub(user_procs);
        let cpu_leader = self
            .snapshot
            .processes
            .iter()
            .max_by(|a, b| {
                measured_zero(&a.cpu_percent)
                    .partial_cmp(&measured_zero(&b.cpu_percent))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|p| format!("{} ({})", p.name, p.cpu_percent.format_with_unit(1, "%")))
            .unwrap_or_else(|| "None".to_string());
        let mem_leader = self
            .snapshot
            .processes
            .iter()
            .max_by(|a, b| {
                measured_zero(&a.phys_footprint_bytes)
                    .partial_cmp(&measured_zero(&b.phys_footprint_bytes))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|p| {
                format!(
                    "{} ({:.0} MiB)",
                    p.name,
                    metric_mib(&p.phys_footprint_bytes)
                )
            })
            .unwrap_or_else(|| "None".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                hig_view_header(
                    ui,
                    "Processes & Applications",
                    "Inspect running applications and system daemons, resource impact, and PID-reuse-safe process controls.",
                    accent,
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                if ui
                    .selectable_label(self.file_lock_finder.open, "File Locks...")
                    .on_hover_text(
                        "Inspect processes holding locks on a file or folder.",
                    )
                    .clicked()
                {
                    self.file_lock_finder.open_dialog();
                }
                if ui
                    .selectable_label(self.app.process_table.inspector_open, "Inspector")
                    .on_hover_text(
                        "Show the non-blocking right-hand Process Inspector.",
                    )
                    .clicked()
                {
                    self.app.process_table.inspector_open =
                        !self.app.process_table.inspector_open;
                }
                hig_status_pill(
                    ui,
                    &format!("Mem: {}", shorten_leader(&mem_leader)),
                    hig_purple(ui),
                );
                hig_status_pill(
                    ui,
                    &format!("CPU: {}", shorten_leader(&cpu_leader)),
                    hig_amber(ui),
                );
                hig_status_pill(ui, &format!("Daemons: {daemon_procs}"), hig_gray(ui));
                hig_status_pill(ui, &format!("User: {user_procs}"), hig_blue(ui));
                hig_status_pill(ui, &format!("Total: {total_procs}"), accent);
            });
        });

        if daemon_procs == 0 && total_procs > 0 && !self.elevation_notice_dismissed {
            hig_card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    hig_status_pill(ui, "User-Session Scope", hig_blue(ui));
                    let msg = if cfg!(target_os = "macos") {
                        "Showing user apps; run elevated to inspect UID 0 system daemons:"
                    } else if cfg!(target_os = "linux") {
                        "Showing user processes; run elevated for root /proc details:"
                    } else {
                        "Showing user session apps; run as administrator for SYSTEM services."
                    };
                    ui.label(
                        RichText::new(msg)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().text_color()),
                    );
                    if cfg!(any(target_os = "macos", target_os = "linux")) {
                        let cmd = "sudo nexus-monitor";
                        let copy_id = ui.make_persistent_id("proc_elev_copy_ts");
                        let now = ui.input(|i| i.time);
                        let copied = ui
                            .ctx()
                            .data(|d| d.get_temp::<f64>(copy_id))
                            .is_some_and(|t| now - t < 1.5);
                        if ui
                            .small_button(
                                RichText::new(if copied { "Copied" } else { cmd })
                                    .monospace()
                                    .color(accent),
                            )
                            .on_hover_text("Copy sudo nexus-monitor to clipboard")
                            .clicked()
                        {
                            ui.ctx().copy_text(cmd.to_string());
                            ui.ctx().data_mut(|d| d.insert_temp(copy_id, now));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            self.elevation_notice_dismissed = true;
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let style_spec = self.style_spec;
            let style_tokens = self.style_tokens;
            let reduced_motion = crate::theme::os_prefers_reduced_motion();
            let view_key = view_motion_key(GuiView::Dest(Destination::Processes));
            let toolbar_w = ui.available_width();
            let search_w = (toolbar_w - 580.0).clamp(140.0, 260.0);
            let mut draw_single_row =
                |ui: &mut egui::Ui,
                 table: &mut crate::views::ProcessTableState,
                 columns_open: &mut bool| {
                    ui.add(
                        egui::TextEdit::singleline(&mut table.search_query)
                            .hint_text("Filter by name or PID...")
                            .desired_width(search_w),
                    );

                    let mut grp_idx = match table.grouping_mode.unwrap_or(ProcessGroupingMode::Flat)
                    {
                        ProcessGroupingMode::Flat => 0,
                        ProcessGroupingMode::ParentChildHierarchy => 1,
                        ProcessGroupingMode::CoalitionAppGroup => 2,
                    };
                    if kit_segmented_selector(
                        ui,
                        "proc_grouping_seg",
                        view_key,
                        &["List", "Tree", "App Group"],
                        &mut grp_idx,
                        style_spec,
                        &style_tokens,
                        reduced_motion,
                    ) {
                        match grp_idx {
                            0 => table.set_tree(false),
                            1 => table.set_tree(true),
                            _ => table.grouping_mode = Some(ProcessGroupingMode::CoalitionAppGroup),
                        }
                        cols_dirty = true;
                    }

                    let mut flt_idx = match table.show_filter {
                        crate::table_header::ShowFilter::All => 0,
                        crate::table_header::ShowFilter::Active => 1,
                        crate::table_header::ShowFilter::HighImpact => 2,
                    };
                    if kit_segmented_selector(
                        ui,
                        "proc_filter_seg",
                        view_key,
                        &["All", "Active", "High Impact"],
                        &mut flt_idx,
                        style_spec,
                        &style_tokens,
                        reduced_motion,
                    ) {
                        table.show_filter = match flt_idx {
                            1 => crate::table_header::ShowFilter::Active,
                            2 => crate::table_header::ShowFilter::HighImpact,
                            _ => crate::table_header::ShowFilter::All,
                        };
                        cols_dirty = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let role = if *columns_open {
                            KitButtonKind::Primary
                        } else {
                            KitButtonKind::Secondary
                        };
                        if kit_button(ui, "Columns", role, 0.0, style_spec, &style_tokens).clicked()
                        {
                            *columns_open = !*columns_open;
                        }
                    });
                };

            if toolbar_w >= 760.0 {
                ui.horizontal(|ui| {
                    draw_single_row(
                        ui,
                        &mut self.app.process_table,
                        &mut self.platform_cache.process_columns_open,
                    );
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    draw_single_row(
                        ui,
                        &mut self.app.process_table,
                        &mut self.platform_cache.process_columns_open,
                    );
                });
            }

            if self.platform_cache.process_columns_open {
                ui.add_space(6.0);
                if draw_configure_columns_panel(
                    ui,
                    "proc_cols",
                    &mut self.platform_cache.process_columns,
                    default_process_columns,
                    accent,
                ) {
                    cols_dirty = true;
                }
            }
            if self.platform_cache.column_catalog_open
                && crate::desktop_views::draw_column_catalog_window(
                    ui.ctx(),
                    &mut self.platform_cache.column_catalog_open,
                    &mut self.platform_cache.process_columns,
                )
            {
                cols_dirty = true;
            }
            ui.add_space(SPACE_SM);

            if self.scroll_to_selected_pid
                && let Some(pid) = self.selected_pid
            {
                self.app
                    .process_table
                    .ensure_pid_visible_in_tree(&self.snapshot, pid);
            }
            let rows = self.app.process_table.build_rows(&self.snapshot);
            let visible_cols: Vec<TableColumnConfig> = self
                .platform_cache
                .process_columns
                .iter()
                // "actions" was the old per-row button column; saved prefs may still list it.
                .filter(|c| c.style != ColumnDisplayStyle::Hidden && c.id.as_str() != "actions")
                .cloned()
                .collect();
            let target_pid = self
                .selected_pid
                .or_else(|| self.app.process_table.selected_key.map(|k| k.pid));
            let visible_limit = process_visible_limit(&rows, target_pid, 60);
            let row_order: Vec<ProcessKey> = rows
                .iter()
                .take(visible_limit)
                .map(|r| r.snapshot.key)
                .collect();
            self.app.process_table.selection.prune(&row_order);
            if self.app.process_table.selection.is_empty()
                && let Some(pid) = target_pid
                && let Some(&k) = row_order.iter().find(|k| k.pid == pid)
            {
                self.app.process_table.selection.click(
                    &k,
                    crate::selection::ClickMods::default(),
                    &row_order,
                );
                self.app.process_table.selected_key = Some(k);
            }
            let mut chosen_action: Option<ProcessRowAction> = None;
            let mut toggle_node: Option<ProcessKey> = None;
            let n_sel = self.app.process_table.selection.len();
            if n_sel > 0 {
                let style_spec = self.style_spec;
                let style_tokens = self.style_tokens;
                let reduced_motion = crate::theme::os_prefers_reduced_motion();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{n_sel} selected"))
                            .font(FontId::proportional(TEXT_CAPTION))
                            .color(ui.visuals().weak_text_color()),
                    );
                    if let Some(a) =
                        process_action_bar(ui, true, style_spec, &style_tokens, reduced_motion)
                    {
                        chosen_action = Some(a);
                    }
                });
                ui.add_space(SPACE_SM);
            }
            let total_mem_mib = match self.snapshot.system.mem_total_bytes.reading {
                MetricReading::Measured { value, .. } if value > 0.0 => value / (1024.0 * 1024.0),
                _ => 16_384.0,
            };
            let click_mods = ui.input(|i| crate::selection::ClickMods {
                range: i.modifiers.shift,
                toggle: i.modifiers.command,
            });

            let avail_w = ui.available_width();
            let col_gap = 9.0_f32;
            let other_cols_est: f32 = visible_cols
                .iter()
                .filter(|c| c.id.as_str() != "name")
                .map(|c| match c.id.as_str() {
                    "impact" => 96.0,
                    "cpu" => match c.style {
                        ColumnDisplayStyle::LineChart
                        | ColumnDisplayStyle::LineChartScaled100
                        | ColumnDisplayStyle::HorizontalBar => 152.0,
                        _ => 124.0,
                    },
                    "mem" => match c.style {
                        ColumnDisplayStyle::LineChart
                        | ColumnDisplayStyle::LineChartScaled100
                        | ColumnDisplayStyle::HorizontalBar => 162.0,
                        _ => 132.0,
                    },
                    "group" => 148.0,
                    "pid" | "ppid" => 64.0,
                    "resident" | "disk_read" | "disk_write" => 88.0,
                    "cpu_history" => 86.0,
                    _ => 96.0,
                })
                .sum::<f32>()
                + col_gap * (visible_cols.len().saturating_sub(1) as f32);
            let name_col_min_w = (avail_w - other_cols_est - 36.0).max(180.0);

            egui::ScrollArea::both()
                .id_salt("processes_table_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - 12.0).max(220.0))
                .show(ui, |ui| {
                    let style_spec = self.style_spec;
                    let style_tokens = self.style_tokens;
                    let reduced_motion = crate::theme::os_prefers_reduced_motion();
                    egui::Grid::new("processes_table_grid")
                        .num_columns(visible_cols.len().max(1) + 1)
                        .striped(true)
                        .min_row_height(self.app.theme.density.row_height().max(24.0))
                        .spacing([9.0, 5.0])
                        .show(ui, |ui| {
                            let cur_sort_col = self.app.process_table.sort_column;
                            let cur_sort_desc = self.app.process_table.sort_descending;
                            let mut header_sort: Option<(crate::views::ProcessSortColumn, bool)> =
                                None;
                            let mut header_hide: Option<CompactString> = None;
                            let mut open_catalog = false;
                            let can_hide_cols = crate::table_header::visible_count(
                                &self.platform_cache.process_columns,
                            ) > 1;
                            for col in &visible_cols {
                                let sc = crate::views::ProcessSortColumn::from_column_id(
                                    col.id.as_str(),
                                );
                                let is_active = sc == Some(cur_sort_col);
                                let hdr_txt = crate::table_header::header_text(
                                    col.label.as_str(),
                                    sc,
                                    Some((cur_sort_col, cur_sort_desc)),
                                );
                                let hdr_color = if is_active {
                                    accent
                                } else {
                                    ui.visuals().strong_text_color()
                                };
                                let inner = ui.horizontal(|ui| {
                                    if col.id.as_str() == "name" {
                                        ui.set_min_width(name_col_min_w);
                                    }
                                    ui.spacing_mut().item_spacing.x = SPACE_XS;
                                    if is_active {
                                        let (r, _) = ui.allocate_exact_size(
                                            Vec2::new(SPACE_SM, SPACE_XS + 2.0),
                                            egui::Sense::hover(),
                                        );
                                        let pts = if cur_sort_desc {
                                            vec![r.left_top(), r.right_top(), r.center_bottom()]
                                        } else {
                                            vec![r.left_bottom(), r.right_bottom(), r.center_top()]
                                        };
                                        ui.painter().add(egui::Shape::convex_polygon(
                                            pts,
                                            hdr_color,
                                            Stroke::NONE,
                                        ));
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(hdr_txt).strong().color(hdr_color),
                                        )
                                        .selectable(false),
                                    );
                                });
                                let resp = ui
                                    .interact(
                                        inner.response.rect,
                                        ui.scope_id().with(("proc_hdr", col.id.as_str())),
                                        egui::Sense::click(),
                                    )
                                    .on_hover_text(
                                        "Click to sort. Right-click for column options.",
                                    );
                                if resp.clicked()
                                    && let Some(sc) = sc
                                {
                                    self.app.process_table.toggle_sort(sc);
                                }
                                resp.context_menu(|ui| {
                                    if let Some(sc) = sc {
                                        let (asc_label, desc_label) = if matches!(
                                            sc,
                                            crate::views::ProcessSortColumn::Name
                                                | crate::views::ProcessSortColumn::Group
                                        ) {
                                            ("Sort A to Z", "Sort Z to A")
                                        } else {
                                            ("Sort low to high", "Sort high to low")
                                        };
                                        if ui
                                            .selectable_label(
                                                is_active && !cur_sort_desc,
                                                asc_label,
                                            )
                                            .clicked()
                                        {
                                            header_sort = Some((sc, false));
                                            ui.close();
                                        }
                                        if ui
                                            .selectable_label(
                                                is_active && cur_sort_desc,
                                                desc_label,
                                            )
                                            .clicked()
                                        {
                                            header_sort = Some((sc, true));
                                            ui.close();
                                        }
                                        ui.separator();
                                    }
                                    if ui
                                        .add_enabled(
                                            can_hide_cols,
                                            egui::Button::new("Hide column"),
                                        )
                                        .clicked()
                                    {
                                        header_hide = Some(col.id.clone());
                                        ui.close();
                                    }
                                    if ui.button("Columns...").clicked() {
                                        open_catalog = true;
                                        ui.close();
                                    }
                                });
                            }
                            if let Some((sc, desc)) = header_sort {
                                self.app.process_table.set_sort(sc, desc);
                            }
                            if let Some(id) = header_hide
                                && crate::table_header::set_column_visible(
                                    &mut self.platform_cache.process_columns,
                                    id.as_str(),
                                    false,
                                )
                            {
                                cols_dirty = true;
                            }
                            if open_catalog {
                                self.platform_cache.column_catalog_open = true;
                            }
                            ui.label(
                                RichText::new("Actions")
                                    .font(FontId::proportional(TEXT_CAPTION))
                                    .strong()
                                    .color(ui.visuals().strong_text_color()),
                            );
                            ui.end_row();

                            for row in rows.iter().take(visible_limit) {
                                let is_sel =
                                    self.app.process_table.selection.contains(&row.snapshot.key)
                                        || self.selected_pid == Some(row.snapshot.key.pid);
                                let name_color = if row.exited_wash.is_some() {
                                    hig_red(ui)
                                } else if row.rank_glow_rgba.is_some() {
                                    hig_green(ui)
                                } else {
                                    ui.visuals().text_color()
                                };
                                let spark = self
                                    .platform_cache
                                    .process_sparklines
                                    .get(&row.snapshot.key);
                                let cpu_pct =
                                    measured_opt(&row.snapshot.cpu_percent).unwrap_or(0.0);
                                let mem_mib = metric_mib(&row.snapshot.phys_footprint_bytes);
                                // A closed tree node shows its own numbers plus its children.
                                let is_agg = row.agg_cpu_percent.is_some();
                                let cpu_disp = row.agg_cpu_percent.unwrap_or(cpu_pct);
                                let mem_disp =
                                    row.agg_mem_bytes.map_or(mem_mib, |b| b / (1024.0 * 1024.0));

                                for col in &visible_cols {
                                    match col.id.as_str() {
                                        "pid" => {
                                            ui.label(row.snapshot.key.pid.to_string());
                                        }
                                        "token" => {
                                            ui.label(
                                                row.snapshot.key.creation_token_us.to_string(),
                                            );
                                        }
                                        "name" => {
                                            let key = row.snapshot.key;
                                            let tree_mode = self.app.process_table.is_tree();
                                            let resp = ui
                                                .horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = SPACE_XS;
                                                    if tree_mode {
                                                        ui.add_space(row.depth as f32 * SPACE_MD);
                                                        if row.tree_child_count > 0 {
                                                            let (r, d) = ui.allocate_exact_size(
                                                                Vec2::splat(SPACE_MD),
                                                                egui::Sense::click(),
                                                            );
                                                            let col = if d.hovered() {
                                                                ui.visuals().strong_text_color()
                                                            } else {
                                                                ui.visuals().weak_text_color()
                                                            };
                                                            let c = r.center();
                                                            let h = SPACE_XS;
                                                            let pts = if row.tree_collapsed {
                                                                vec![
                                                                    Pos2::new(
                                                                        c.x - h * 0.5,
                                                                        c.y - h,
                                                                    ),
                                                                    Pos2::new(
                                                                        c.x - h * 0.5,
                                                                        c.y + h,
                                                                    ),
                                                                    Pos2::new(c.x + h * 0.75, c.y),
                                                                ]
                                                            } else {
                                                                vec![
                                                                    Pos2::new(
                                                                        c.x - h,
                                                                        c.y - h * 0.5,
                                                                    ),
                                                                    Pos2::new(
                                                                        c.x + h,
                                                                        c.y - h * 0.5,
                                                                    ),
                                                                    Pos2::new(c.x, c.y + h * 0.75),
                                                                ]
                                                            };
                                                            ui.painter().add(
                                                                egui::Shape::convex_polygon(
                                                                    pts,
                                                                    col,
                                                                    Stroke::NONE,
                                                                ),
                                                            );
                                                            if d.on_hover_text(
                                                                if row.tree_collapsed {
                                                                    "Expand"
                                                                } else {
                                                                    "Collapse"
                                                                },
                                                            )
                                                            .clicked()
                                                            {
                                                                toggle_node = Some(key);
                                                            }
                                                        } else {
                                                            ui.add_space(SPACE_MD);
                                                        }
                                                    }
                                                    let label = if row.tree_collapsed {
                                                        format!(
                                                            "{}  ({} children)",
                                                            row.snapshot.name, row.tree_child_count
                                                        )
                                                    } else {
                                                        row.snapshot.name.to_string()
                                                    };
                                                    ui.selectable_label(
                                                        is_sel,
                                                        RichText::new(label).color(name_color),
                                                    )
                                                })
                                                .inner;
                                            if self.scroll_to_selected_pid
                                                && self.selected_pid == Some(key.pid)
                                            {
                                                resp.scroll_to_me(Some(egui::Align::Center));
                                                ui.ctx().request_repaint();
                                                self.scroll_to_selected_pid = false;
                                            }
                                            if resp.clicked() {
                                                self.app
                                                    .process_table
                                                    .selection
                                                    .click(&key, click_mods, &row_order);
                                                self.app.process_table.selected_key = self
                                                    .app
                                                    .process_table
                                                    .selection
                                                    .primary()
                                                    .copied();
                                                self.selected_pid = self
                                                    .app
                                                    .process_table
                                                    .selected_key
                                                    .map(|k| k.pid);
                                                self.page_drawer = None;
                                                // Inspect is the primary action: a plain
                                                // click (no range/toggle modifier) opens it.
                                                if !click_mods.range && !click_mods.toggle {
                                                    self.app.process_table.inspector_open = true;
                                                }
                                            }
                                            if resp.double_clicked() {
                                                self.app.process_table.inspector_open = true;
                                            }
                                            if resp.secondary_clicked() {
                                                self.app
                                                    .process_table
                                                    .selection
                                                    .context_target(&key, &row_order);
                                                self.app.process_table.selected_key = self
                                                    .app
                                                    .process_table
                                                    .selection
                                                    .primary()
                                                    .copied();
                                                self.selected_pid = self
                                                    .app
                                                    .process_table
                                                    .selected_key
                                                    .map(|k| k.pid);
                                            }
                                            resp.context_menu(|ui| {
                                                if let Some(a) = process_action_buttons(ui, true) {
                                                    chosen_action = Some(a);
                                                    ui.close();
                                                }
                                            });
                                        }
                                        "impact" => {
                                            if row.exited_wash.is_some() {
                                                hig_status_pill(ui, "Exited", hig_red(ui));
                                            } else if cpu_pct >= 35.0 {
                                                hig_status_pill(ui, "High CPU", hig_red(ui));
                                            } else if mem_mib >= 1536.0 {
                                                hig_status_pill(ui, "High Memory", hig_purple(ui));
                                            } else if cpu_pct >= 10.0 || mem_mib >= 512.0 {
                                                hig_status_pill(ui, "Moderate", hig_blue(ui));
                                            } else {
                                                hig_status_pill(ui, "Light", hig_green(ui));
                                            }
                                        }
                                        "group" => {
                                            ui.allocate_ui(Vec2::new(144.0, ROW_HEIGHT), |ui| {
                                                ui.add(
                                                    egui::Label::new(row.group_name.as_str())
                                                        .truncate(),
                                                )
                                                .on_hover_text(row.group_name.as_str());
                                            });
                                        }
                                        "ppid" => {
                                            ui.label(
                                                RichText::new(row.snapshot.ppid.to_string())
                                                    .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "resident" => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1} MiB",
                                                    metric_mib(&row.snapshot.resident_bytes)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "cpu_history" => {
                                            if let Some(sp) = spark {
                                                crate::desktop_views::draw_history_line(
                                                    ui,
                                                    &sp.cpu,
                                                    Vec2::new(ROW_HEIGHT * 2.5, SPACE_LG),
                                                    false,
                                                );
                                            } else {
                                                ui.label("-");
                                            }
                                        }
                                        "disk_read" => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1} MiB",
                                                    metric_mib(&row.snapshot.disk_read_bytes)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "disk_write" => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{:.1} MiB",
                                                    metric_mib(&row.snapshot.disk_write_bytes)
                                                ))
                                                .font(FontId::monospace(TEXT_BODY)),
                                            );
                                        }
                                        "mem" => {
                                            let label = format!("{mem_disp:.1} MiB");
                                            let mem_bg = srgb_rgba_to_color32(row.mem_heat_rgba);
                                            egui::Frame::new()
                                                .fill(mem_bg)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(4, 2))
                                                .show(ui, |ui| match col.style {
                                                    ColumnDisplayStyle::LineChart
                                                    | ColumnDisplayStyle::LineChartScaled100
                                                        if !is_agg =>
                                                    {
                                                        if let Some(sp) = spark {
                                                            draw_inline_sparkline(
                                                                ui,
                                                                &sp.mem_mib,
                                                                false,
                                                                &label,
                                                                accent,
                                                            );
                                                        } else {
                                                            ui.label(label);
                                                        }
                                                    }
                                                    ColumnDisplayStyle::HorizontalBar => {
                                                        let frac = (mem_disp / total_mem_mib)
                                                            .clamp(0.0, 1.0)
                                                            as f32;
                                                        draw_inline_hbar(ui, frac, &label, accent);
                                                    }
                                                    _ => {
                                                        ui.label(label);
                                                    }
                                                });
                                        }
                                        "cpu" => {
                                            let label = if is_agg {
                                                format!("{cpu_disp:.1}%")
                                            } else {
                                                row.snapshot.cpu_percent.format_with_unit(1, "%")
                                            };
                                            let cpu_bg = srgb_rgba_to_color32(row.cpu_heat_rgba);
                                            egui::Frame::new()
                                                .fill(cpu_bg)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(4, 2))
                                                .show(ui, |ui| match col.style {
                                                    ColumnDisplayStyle::LineChart if !is_agg => {
                                                        if let Some(sp) = spark {
                                                            draw_inline_sparkline(
                                                                ui, &sp.cpu, false, &label, accent,
                                                            );
                                                        } else {
                                                            ui.label(label);
                                                        }
                                                    }
                                                    ColumnDisplayStyle::LineChartScaled100
                                                        if !is_agg =>
                                                    {
                                                        if let Some(sp) = spark {
                                                            draw_inline_sparkline(
                                                                ui, &sp.cpu, true, &label, accent,
                                                            );
                                                        } else {
                                                            ui.label(label);
                                                        }
                                                    }
                                                    ColumnDisplayStyle::HorizontalBar => {
                                                        draw_inline_hbar(
                                                            ui,
                                                            (cpu_disp / 100.0) as f32,
                                                            &label,
                                                            accent,
                                                        );
                                                    }
                                                    _ => {
                                                        ui.label(label);
                                                    }
                                                });
                                        }
                                        _ => {
                                            ui.label("-");
                                        }
                                    }
                                }
                                // Max 3 inline icon actions per row (Inspect, Suspend, Overflow '...').
                                let row_key = row.snapshot.key;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if ui
                                        .add(egui::Button::new("i").min_size(Vec2::splat(24.0)))
                                        .on_hover_text("Inspect process")
                                        .clicked()
                                    {
                                        self.app.process_table.selection.click(
                                            &row_key,
                                            crate::selection::ClickMods::default(),
                                            &row_order,
                                        );
                                        self.app.process_table.selected_key = Some(row_key);
                                        self.selected_pid = Some(row_key.pid);
                                        self.app.process_table.inspector_open = true;
                                    }
                                    if ui
                                        .add(egui::Button::new("‖").min_size(Vec2::splat(24.0)))
                                        .on_hover_text("Suspend process")
                                        .clicked()
                                    {
                                        self.app.process_table.selection.click(
                                            &row_key,
                                            crate::selection::ClickMods::default(),
                                            &row_order,
                                        );
                                        chosen_action = Some(ProcessRowAction::Suspend);
                                    }
                                    egui::containers::menu::MenuButton::from_button(
                                        egui::Button::new("…").min_size(Vec2::splat(24.0)),
                                    )
                                    .ui(ui, |ui| {
                                        if ui.button("Resume").clicked() {
                                            self.app.process_table.selection.click(
                                                &row_key,
                                                crate::selection::ClickMods::default(),
                                                &row_order,
                                            );
                                            chosen_action = Some(ProcessRowAction::Resume);
                                            ui.close();
                                        }
                                        if ui.button("Set Priority...").clicked() {
                                            self.app.process_table.selection.click(
                                                &row_key,
                                                crate::selection::ClickMods::default(),
                                                &row_order,
                                            );
                                            chosen_action = Some(ProcessRowAction::Priority);
                                            ui.close();
                                        }
                                        ui.separator();
                                        let (_, quit_ok) =
                                            crate::style_painters::hold_to_confirm_button(
                                                ui,
                                                "Hold to Quit",
                                                crate::style_painters::DEFAULT_HOLD_SECS,
                                                style_spec,
                                                &style_tokens,
                                                reduced_motion,
                                            );
                                        if quit_ok {
                                            self.app.process_table.selection.click(
                                                &row_key,
                                                crate::selection::ClickMods::default(),
                                                &row_order,
                                            );
                                            chosen_action = Some(ProcessRowAction::Quit);
                                            ui.close();
                                        }
                                        let (_, fquit_ok) =
                                            crate::style_painters::hold_to_confirm_button(
                                                ui,
                                                "Hold to Force Quit",
                                                crate::style_painters::DEFAULT_HOLD_SECS,
                                                style_spec,
                                                &style_tokens,
                                                reduced_motion,
                                            );
                                        if fquit_ok {
                                            self.app.process_table.selection.click(
                                                &row_key,
                                                crate::selection::ClickMods::default(),
                                                &row_order,
                                            );
                                            chosen_action = Some(ProcessRowAction::ForceQuit);
                                            ui.close();
                                        }
                                    });
                                });
                                ui.end_row();
                            }
                        });
                    if rows.is_empty() {
                        ui.add_space(SPACE_SM);
                        ui.label(
                            RichText::new("No processes match the current filter.")
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    self.scroll_to_selected_pid = false;
                });

            if let Some(k) = toggle_node {
                self.app.process_table.toggle_tree_node(&k);
            }
            let mut from_keys = false;
            if chosen_action.is_none() {
                chosen_action = self.handle_process_keys(ui.ctx(), &row_order);
                from_keys = chosen_action.is_some();
            }
            if let Some(action) = chosen_action {
                let keys = self.app.process_table.selection.in_order(&row_order);
                let origin = if from_keys {
                    crate::confirm::ActionOrigin::Keyboard
                } else {
                    crate::confirm::ActionOrigin::Pointer
                };
                self.apply_process_row_action(action, &keys, &rows, ui.ctx(), origin);
            }
        });
        cols_dirty
    }

    /// Keyboard for the Processes table. Quit and Force Quit only return an action, so the
    /// refusal rules and the confirm dialog always run. Ignored while any dialog or text
    /// field has the keyboard.
    pub(crate) fn handle_process_keys(
        &mut self,
        ctx: &egui::Context,
        row_order: &[ProcessKey],
    ) -> Option<ProcessRowAction> {
        use crate::process_keys::{KeyId, KeyMods, ProcKeyCmd, map_key, step_index};
        if self.pending_confirm.is_some()
            || self.priority_dialog.is_some()
            || self.affinity_dialog.is_some()
            || self.command_palette_open
            || self.welcome_tour.open
            || ctx.egui_wants_keyboard_input()
        {
            return None;
        }
        let mut cmds = Vec::new();
        ctx.input(|i| {
            let mods = KeyMods {
                shift: i.modifiers.shift,
                command: i.modifiers.command,
            };
            for (k, id) in [
                (Key::Delete, KeyId::Delete),
                (Key::Backspace, KeyId::Backspace),
                (Key::Enter, KeyId::Enter),
                (Key::ArrowUp, KeyId::Up),
                (Key::ArrowDown, KeyId::Down),
                (Key::A, KeyId::A),
                (Key::Escape, KeyId::Escape),
            ] {
                if i.key_pressed(k)
                    && let Some(c) = map_key(id, mods, cfg!(target_os = "macos"))
                {
                    cmds.push(c);
                }
            }
        });
        let mut out = None;
        for cmd in cmds {
            let sel = &mut self.app.process_table.selection;
            match cmd {
                ProcKeyCmd::Quit if !sel.is_empty() => out = Some(ProcessRowAction::Quit),
                ProcKeyCmd::ForceQuit if !sel.is_empty() => {
                    out = Some(ProcessRowAction::ForceQuit);
                }
                ProcKeyCmd::Inspect if !sel.is_empty() => out = Some(ProcessRowAction::Inspect),
                ProcKeyCmd::MoveUp | ProcKeyCmd::MoveDown => {
                    let cur = sel
                        .primary()
                        .and_then(|p| row_order.iter().position(|k| k == p));
                    let delta = if cmd == ProcKeyCmd::MoveUp { -1 } else { 1 };
                    if let Some(idx) = step_index(row_order.len(), cur, delta) {
                        let key = row_order[idx];
                        sel.click(&key, crate::selection::ClickMods::default(), row_order);
                    }
                }
                ProcKeyCmd::SelectAll => sel.select_all(row_order),
                ProcKeyCmd::ClearSelection => sel.clear(),
                _ => {}
            }
            self.app.process_table.selected_key =
                self.app.process_table.selection.primary().copied();
            self.selected_pid = self.app.process_table.selected_key.map(|k| k.pid);
        }
        out
    }

    pub(crate) fn targets_for(
        keys: &[ProcessKey],
        rows: &[crate::views::ProcessTableRowView],
    ) -> Vec<(ProcessKey, String)> {
        keys.iter()
            .map(|k| {
                let name = rows
                    .iter()
                    .find(|r| r.snapshot.key == *k)
                    .map_or_else(|| "process".to_string(), |r| r.snapshot.name.to_string());
                (*k, name)
            })
            .collect()
    }

    /// Send Signal menu pick: always goes through the refusal rules and the confirm dialog.
    pub(crate) fn request_signal(&mut self, targets: Vec<(ProcessKey, String)>, index: usize) {
        let sigs = nexus_automation::common_signals();
        let Some(sig) = sigs.get(index).filter(|s| s.supported) else {
            self.action_status = "That signal is not supported on this platform.".to_string();
            return;
        };
        if cfg!(windows) {
            // Windows maps only TERM and KILL, through taskkill.
            let action = if sig.name == "KILL" {
                ProcAction::ForceQuit
            } else {
                ProcAction::Quit
            };
            self.request_process_action_origin(
                targets,
                action,
                ActionArgs::default(),
                crate::confirm::ActionOrigin::SendSignal,
            );
            return;
        }
        let args = ActionArgs {
            signal: Some((sig.number, sig.name)),
            ..ActionArgs::default()
        };
        self.request_process_action_origin(
            targets,
            ProcAction::Signal,
            args,
            crate::confirm::ActionOrigin::SendSignal,
        );
    }

    /// Draws the Set Priority and Set Affinity dialogs. OK hands over to the confirm dialog.
    pub(crate) fn draw_process_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(mut d) = self.priority_dialog.take() {
            let mut ok = false;
            let mut cancel = false;
            let modal =
                egui::Modal::new(egui::Id::unique("priority_dialog_modal")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Set Priority");
                    ui.add_space(SPACE_SM);
                    ui.label(match d.targets.as_slice() {
                        [(k, n)] => format!("{n}  (PID {})", k.pid),
                        t => format!("{} processes", t.len()),
                    });
                    ui.add_space(SPACE_SM);
                    ui.add(
                        egui::Slider::new(
                            &mut d.nice,
                            crate::confirm::NICE_MIN..=crate::confirm::NICE_MAX,
                        )
                        .text("Nice value"),
                    );
                    ui.label("Lower runs first. 0 is normal. 19 runs only when the CPU is idle.");
                    if crate::confirm::nice_needs_privileges(d.nice) {
                        ui.label("A value below 0 needs administrator rights.");
                    }
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        if ui.button("Continue").clicked() {
                            ok = true;
                        }
                    });
                });
            if modal.should_close() {
                cancel = true;
            }
            if ok {
                match crate::confirm::validate_nice(d.nice) {
                    Ok(n) => {
                        self.request_process_action(d.targets, ProcAction::SetPriority, Some(n))
                    }
                    Err(msg) => self.action_status = msg,
                }
            } else if !cancel {
                self.priority_dialog = Some(d);
            }
        }
        if let Some(mut d) = self.affinity_dialog.take() {
            if let Some(slot) = &d.loading {
                let done = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(current) = done {
                    if let Some(c) = current {
                        for (i, on) in d.cpus.iter_mut().enumerate() {
                            *on = c.contains(&i);
                        }
                    }
                    d.loading = None;
                }
            }
            let reading = d.loading.is_some();
            let mut ok = false;
            let mut cancel = false;
            let modal =
                egui::Modal::new(egui::Id::unique("affinity_dialog_modal")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Set Affinity");
                    ui.add_space(SPACE_SM);
                    ui.label(match d.targets.as_slice() {
                        [(k, n)] => format!("{n}  (PID {})", k.pid),
                        t => format!("{} processes", t.len()),
                    });
                    ui.add_space(SPACE_SM);
                    if reading {
                        ui.label("Reading\u{2026}");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("All").clicked() {
                            d.cpus.iter_mut().for_each(|c| *c = true);
                        }
                        if ui.button("None").clicked() {
                            d.cpus.iter_mut().for_each(|c| *c = false);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (i, on) in d.cpus.iter_mut().enumerate() {
                            ui.checkbox(on, format!("CPU {i}"));
                        }
                    });
                    let picked: Vec<usize> = d
                        .cpus
                        .iter()
                        .enumerate()
                        .filter_map(|(i, on)| on.then_some(i))
                        .collect();
                    if picked.is_empty() {
                        ui.label("Choose at least one CPU.");
                    }
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        if ui
                            .add_enabled(
                                !picked.is_empty() && !reading,
                                egui::Button::new("Continue"),
                            )
                            .clicked()
                        {
                            ok = true;
                        }
                    });
                });
            if modal.should_close() {
                cancel = true;
            }
            if ok {
                let cpus: Vec<usize> = d
                    .cpus
                    .iter()
                    .enumerate()
                    .filter_map(|(i, on)| on.then_some(i))
                    .collect();
                let args = ActionArgs {
                    cpus: Some(cpus),
                    ..ActionArgs::default()
                };
                self.request_process_action_with(d.targets, ProcAction::SetAffinity, args);
            } else if !cancel {
                self.affinity_dialog = Some(d);
            }
        }
    }

    /// Applies a toolbar or context-menu action to the selected processes.
    /// Process actions run for real after a confirm dialog (step 4c).
    pub(crate) fn apply_process_row_action(
        &mut self,
        action: ProcessRowAction,
        keys: &[ProcessKey],
        rows: &[crate::views::ProcessTableRowView],
        ctx: &egui::Context,
        origin: crate::confirm::ActionOrigin,
    ) {
        match action {
            ProcessRowAction::Inspect => {
                if let Some(k) = keys.first().copied() {
                    self.app.process_table.selected_key = Some(k);
                    self.app.process_table.inspector_open = true;
                    self.page_drawer = None;
                }
            }
            ProcessRowAction::Quit
            | ProcessRowAction::ForceQuit
            | ProcessRowAction::Suspend
            | ProcessRowAction::Resume => {
                let proc_action = match action {
                    ProcessRowAction::Quit => ProcAction::Quit,
                    ProcessRowAction::ForceQuit => ProcAction::ForceQuit,
                    ProcessRowAction::Suspend => ProcAction::Suspend,
                    _ => ProcAction::Resume,
                };
                let targets = Self::targets_for(keys, rows);
                let args = ActionArgs::default();
                self.request_process_action_origin(targets, proc_action, args, origin);
            }
            ProcessRowAction::Priority
            | ProcessRowAction::Affinity
            | ProcessRowAction::Signal(_) => {
                let targets = Self::targets_for(keys, rows);
                match action {
                    ProcessRowAction::Priority => {
                        self.priority_dialog = Some(PriorityDialog { targets, nice: 0 });
                    }
                    ProcessRowAction::Affinity => {
                        let total = std::thread::available_parallelism().map_or(1, usize::from);
                        let slot: AffinitySlot = Arc::new(Mutex::new(None));
                        if let Some((k, _)) = targets.first() {
                            let pid = k.pid;
                            let slot = Arc::clone(&slot);
                            let ctx = ctx.clone();
                            std::thread::spawn(move || {
                                let cur = nexus_automation::read_affinity(pid);
                                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(cur);
                                ctx.request_repaint();
                            });
                        }
                        self.affinity_dialog = Some(AffinityDialog {
                            targets,
                            cpus: vec![true; total],
                            loading: Some(slot),
                        });
                    }
                    ProcessRowAction::Signal(i) => self.request_signal(targets, i),
                    _ => {}
                }
            }
            ProcessRowAction::EfficiencyMode(enabled) => {
                let targets = Self::targets_for(keys, rows);
                if targets.is_empty() {
                    return;
                }
                let (tx, rx) = std::sync::mpsc::channel();
                self.eco_qos_rx = Some(rx);
                let ctx = ctx.clone();
                let proxy = self.event_proxy.clone();
                self.action_status = format!(
                    "{} Efficiency Mode (EcoQoS) for {} process(es)...",
                    if enabled { "Enabling" } else { "Disabling" },
                    targets.len()
                );
                std::thread::Builder::new()
                    .name("nexus-ecoqos-action".to_string())
                    .spawn(move || {
                        let coord = ActionCoordinator::new();
                        let mut parts = Vec::new();
                        for (key, name) in targets {
                            match coord.execute_action(
                                &key,
                                ProcessAction::SetEfficiencyMode(enabled),
                                false,
                            ) {
                                Ok(receipt) => parts.push(format!(
                                    "{} (PID {}): {} ({})",
                                    receipt.process_name,
                                    receipt.pid,
                                    receipt.action,
                                    receipt.detail
                                )),
                                Err(ActionError::Refused { pid, reason }) => {
                                    parts.push(format!("Refused {name} (PID {pid}): {reason}"));
                                }
                                Err(err) => parts.push(format!(
                                    "EcoQoS failed for {name} (PID {}): {}",
                                    key.pid,
                                    crate::confirm::describe_error(&err)
                                )),
                            }
                        }
                        let _ = tx.send(parts.join(" · "));
                        ctx.request_repaint();
                        let _ = proxy.send_event(UserEvent::Wake);
                    })
                    .ok();
            }
            ProcessRowAction::Pin => {
                for r in rows.iter().filter(|r| keys.contains(&r.snapshot.key)) {
                    let _ = self.snapshot_db.pin_exited_process(&r.snapshot);
                    self.action_status = format!(
                        "Pinned PID {} (token={}) to SQLite SnapshotDatabase",
                        r.snapshot.key.pid, r.snapshot.key.creation_token_us
                    );
                }
            }
            ProcessRowAction::CopyPid => {
                let text = keys
                    .iter()
                    .map(|k| k.pid.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                ctx.copy_text(text);
                self.action_status = format!("Copied {} PID(s)", keys.len());
            }
            ProcessRowAction::CopyName => {
                let text = rows
                    .iter()
                    .filter(|r| keys.contains(&r.snapshot.key))
                    .map(|r| r.snapshot.name.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                ctx.copy_text(text);
                self.action_status = format!("Copied {} process name(s)", keys.len());
            }
        }
    }

    /// Entry point for every process action: applies the refusal rules, then either asks for
    /// confirmation or runs the action at once when its "Do not ask again" flag is set.
    pub(crate) fn request_process_action(
        &mut self,
        targets: Vec<(ProcessKey, String)>,
        action: ProcAction,
        priority: Option<i32>,
    ) {
        let args = ActionArgs {
            priority,
            ..ActionArgs::default()
        };
        self.request_process_action_with(targets, action, args);
    }

    /// Like `request_process_action`, with the signal or CPU list for the new 7b actions.
    pub(crate) fn request_process_action_with(
        &mut self,
        targets: Vec<(ProcessKey, String)>,
        action: ProcAction,
        args: ActionArgs,
    ) {
        self.request_process_action_origin(
            targets,
            action,
            args,
            crate::confirm::ActionOrigin::Pointer,
        );
    }

    /// The core entry point. `origin` decides whether skip flags may bypass the dialog.
    pub(crate) fn request_process_action_origin(
        &mut self,
        targets: Vec<(ProcessKey, String)>,
        action: ProcAction,
        args: ActionArgs,
        origin: crate::confirm::ActionOrigin,
    ) {
        let self_pid = std::process::id();
        let my_uid = crate::confirm::os_uid_of(self_pid);
        let mut allowed = Vec::new();
        let mut refused = Vec::new();
        for (key, name) in targets {
            let owner = crate::confirm::os_uid_of(u32::try_from(key.pid).unwrap_or(0));
            match crate::confirm::refusal(key.pid, &name, self_pid, owner, my_uid) {
                Some(msg) => refused.push(msg),
                None => allowed.push((key, name)),
            }
        }
        if allowed.is_empty() {
            if !refused.is_empty() {
                self.action_status = refused.join(" ");
            }
            return;
        }
        if crate::confirm::must_confirm(&self.confirm_skips, action, origin) {
            if !refused.is_empty() {
                self.action_status = refused.join(" ");
            }
            self.pending_confirm = Some(PendingConfirm {
                action,
                targets: allowed,
                args,
                dont_ask: false,
                focus_pending: true,
            });
        } else {
            self.execute_process_action(&allowed, action, &args, &refused);
        }
    }

    /// Runs the action for real (`dry_run = false`) on every target and reports the result.
    pub(crate) fn execute_process_action(
        &mut self,
        targets: &[(ProcessKey, String)],
        action: ProcAction,
        args: &ActionArgs,
        refused: &[String],
    ) {
        let mut done = 0usize;
        let mut failures = Vec::new();
        let label = args.label(action);
        for (key, name) in targets {
            let result = if action == ProcAction::SetAffinity {
                self.action_coord
                    .execute_affinity(key, args.cpus.as_deref().unwrap_or(&[]), false)
            } else {
                self.action_coord.execute(
                    key,
                    ActionRequest {
                        action_type: action.action_type(),
                        signal: args.signal.map(|(n, _)| n),
                        priority: args.priority,
                    },
                    false,
                )
            };
            match result {
                Ok(()) => done += 1,
                Err(e) => failures.push(format!(
                    "{} failed for {} (PID {}): {}.",
                    label,
                    name,
                    key.pid,
                    crate::confirm::describe_error(&e)
                )),
            }
        }
        let mut parts = Vec::new();
        if done > 0 {
            let who = match targets {
                [(k, n)] => format!("{n} (PID {})", k.pid),
                _ => format!("{done} processes"),
            };
            parts.push(format!("{label} sent to {who}."));
        }
        parts.extend(failures);
        parts.extend(refused.iter().cloned());
        self.action_status = parts.join(" ");
    }

    /// Draws the confirm dialog for a pending process action.
    pub(crate) fn draw_process_confirm(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.pending_confirm.take() else {
            return;
        };
        let mut run = false;
        let mut cancel = false;
        let style_spec = self.style_spec;
        let style_tokens = self.style_tokens;
        let reduced_motion = crate::theme::os_prefers_reduced_motion();
        // Ending a process needs a press-and-hold, not a single click.
        let destructive = matches!(
            p.action,
            ProcAction::Quit | ProcAction::ForceQuit | ProcAction::Signal
        );
        let modal = egui::Modal::new(egui::Id::unique("process_confirm_modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(format!("{}?", p.args.label(p.action)));
            ui.add_space(SPACE_SM);
            ui.label(p.args.effect(p.action));
            ui.add_space(SPACE_SM);
            egui::ScrollArea::vertical()
                .id_salt("process_confirm_targets")
                .max_height(220.0)
                .show(ui, |ui| {
                    for (key, name) in &p.targets {
                        ui.label(format!("{name}  (PID {})", key.pid));
                    }
                });
            if let Some(n) = p.args.priority {
                ui.label(format!("Nice value: {n:+}"));
                if crate::confirm::nice_needs_privileges(n) {
                    ui.label("A value below 0 needs administrator rights. The OS error is shown if it is refused.");
                }
            }
            if let Some(list) = p
                .args
                .cpus
                .as_deref()
                .and_then(nexus_automation::affinity_cpu_list)
            {
                ui.label(format!("Allowed CPUs: {list}"));
            }
            ui.add_space(SPACE_SM);
            if crate::confirm::can_skip(p.action) {
                ui.checkbox(&mut p.dont_ask, "Do not ask again for this action");
                ui.add_space(SPACE_SM);
            }
            ui.horizontal(|ui| {
                let cancel_btn = ui.button("Cancel");
                if p.focus_pending {
                    cancel_btn.request_focus();
                    p.focus_pending = false;
                }
                if cancel_btn.clicked() {
                    cancel = true;
                }
                if destructive {
                    let label = format!("Hold to {}", p.args.label(p.action));
                    let (resp, confirmed) = crate::style_painters::hold_to_confirm_button(
                        ui,
                        &label,
                        crate::style_painters::DEFAULT_HOLD_SECS,
                        style_spec,
                        &style_tokens,
                        reduced_motion,
                    );
                    resp.on_hover_text(
                        "Press and hold (pointer, Space or Enter) for about 0.7 s to confirm",
                    );
                    if confirmed {
                        run = true;
                    }
                } else if ui.button(p.args.label(p.action)).clicked() {
                    run = true;
                }
            });
        });
        if modal.should_close() {
            cancel = true;
        }
        if run {
            if p.dont_ask && crate::confirm::can_skip(p.action) {
                self.confirm_skips.set(p.action, true);
                self.mark_prefs_dirty();
            }
            let refused: Vec<String> = Vec::new();
            self.execute_process_action(&p.targets, p.action, &p.args, &refused);
        } else if !cancel {
            self.pending_confirm = Some(p);
        }
    }
}

/// A process action waiting for the user's confirm or cancel.
pub(crate) struct PendingConfirm {
    pub(crate) action: ProcAction,
    pub(crate) targets: Vec<(ProcessKey, String)>,
    pub(crate) args: ActionArgs,
    pub(crate) dont_ask: bool,
    pub(crate) focus_pending: bool,
}

/// Extra input for a process action: nice value, signal, or allowed CPUs.
#[derive(Debug, Clone, Default)]
pub(crate) struct ActionArgs {
    pub(crate) priority: Option<i32>,
    /// Signal number and short name, for `ProcAction::Signal`.
    pub(crate) signal: Option<(i32, &'static str)>,
    pub(crate) cpus: Option<Vec<usize>>,
}

impl ActionArgs {
    fn label(&self, action: ProcAction) -> String {
        match (action, self.signal) {
            (ProcAction::Signal, Some((_, name))) => format!("Send SIG{name}"),
            _ => action.label().to_string(),
        }
    }

    fn effect(&self, action: ProcAction) -> String {
        match (action, self.signal) {
            (ProcAction::Signal, Some((n, name))) => {
                format!(
                    "Sends SIG{name} (signal {n}) to the process. What happens depends on the program."
                )
            }
            _ => action.effect().to_string(),
        }
    }
}

/// Set Priority dialog: pick a nice value, then the confirm dialog follows.
pub(crate) struct PriorityDialog {
    pub(crate) targets: Vec<(ProcessKey, String)>,
    pub(crate) nice: i32,
}

/// Set Affinity dialog (Linux): one checkbox per CPU, then the confirm dialog follows.
pub(crate) struct AffinityDialog {
    pub(crate) targets: Vec<(ProcessKey, String)>,
    pub(crate) cpus: Vec<bool>,
    /// Filled by the worker thread that runs `taskset`. `None` once applied.
    pub(crate) loading: Option<AffinitySlot>,
}

/// Result of the background affinity read: `Some(Some(list))`, `Some(None)` when unknown.
type AffinitySlot = Arc<Mutex<Option<Option<Vec<usize>>>>>;

/// Keeps a "name (value)" leader chip short so it never wraps inside a narrow card.
pub(crate) fn shorten_leader(text: &str) -> String {
    const MAX_CHARS: usize = 28;
    match text.rsplit_once(" (") {
        Some((name, value)) if name.chars().count() > MAX_CHARS - 8 => {
            let head: String = name.chars().take(MAX_CHARS - 9).collect();
            format!("{head}… ({value}")
        }
        _ => text.to_string(),
    }
}

/// Actions offered by the Processes selection toolbar and context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProcessRowAction {
    Inspect,
    Quit,
    ForceQuit,
    Suspend,
    Resume,
    Priority,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Affinity,
    /// Index into `nexus_automation::common_signals()`.
    Signal(usize),
    EfficiencyMode(bool),
    Pin,
    CopyPid,
    CopyName,
}

impl ProcessRowAction {
    pub(crate) const ALL: &[Self] = &[
        Self::Inspect,
        Self::Quit,
        Self::ForceQuit,
        Self::Suspend,
        Self::Resume,
        Self::Priority,
        #[cfg(not(target_os = "macos"))]
        Self::Affinity,
        Self::Pin,
        Self::CopyPid,
        Self::CopyName,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Inspect",
            Self::Quit => "Quit",
            Self::ForceQuit => "Force Quit",
            Self::Suspend => "Suspend",
            Self::Resume => "Resume",
            Self::Priority => "Priority...",
            Self::Affinity => "Affinity...",
            Self::Signal(_) => "Send Signal",
            Self::EfficiencyMode(true) => "Enable Efficiency Mode (EcoQoS)",
            Self::EfficiencyMode(false) => "Disable Efficiency Mode (EcoQoS)",
            Self::Pin => "Pin",
            Self::CopyPid => "Copy PID",
            Self::CopyName => "Copy Name",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Inspect => "Open Process Inspector dossier",
            Self::Quit => "Ask the selected processes to quit (asks first)",
            Self::ForceQuit => "End the selected processes at once (asks first)",
            Self::Suspend => "Freeze the selected processes (asks first)",
            Self::Resume => "Continue the selected suspended processes (asks first)",
            Self::Priority => "Set the nice value of the selected processes (asks first)",
            Self::Affinity => "Choose which CPUs the selected processes may use (asks first)",
            Self::Signal(_) => "Send a signal to the selected processes (asks first)",
            Self::EfficiencyMode(_) => {
                "Toggle Efficiency Mode (EcoQoS / background throttling) on the selected processes"
            }
            Self::Pin => "Pin process record to SQLite SnapshotDatabase",
            Self::CopyPid => "Copy the selected PIDs",
            Self::CopyName => "Copy the selected process names",
        }
    }
}

impl ProcessRowAction {
    /// Why this action is off on this platform, or `None` when it is available.
    fn platform_reason(self) -> Option<&'static str> {
        match self {
            Self::Affinity if !nexus_automation::affinity_supported() => {
                Some(nexus_automation::affinity_unsupported_reason())
            }
            _ => None,
        }
    }
}

/// Draws the Send Signal submenu. Signals this platform cannot send are disabled with a reason.
pub(crate) fn signal_menu(ui: &mut egui::Ui, enabled: bool) -> Option<ProcessRowAction> {
    let mut out = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Send Signal", |ui| {
            for (i, sig) in nexus_automation::common_signals().iter().enumerate() {
                let text = format!("SIG{}  ({})", sig.name, sig.number);
                let r = ui.add_enabled(sig.supported, egui::Button::new(text));
                let r = if sig.supported {
                    r.on_hover_text("Asks first")
                } else {
                    r.on_disabled_hover_text(
                        "Windows cannot send this signal. Only Quit and Force Quit work there.",
                    )
                };
                if r.clicked() {
                    out = Some(ProcessRowAction::Signal(i));
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(ProcessRowAction::Signal(0).hint());
    });
    out
}

/// Draws the Efficiency Mode (EcoQoS) submenu for the Processes toolbar and context menu.
pub(crate) fn efficiency_mode_menu(ui: &mut egui::Ui, enabled: bool) -> Option<ProcessRowAction> {
    let mut out = None;
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Efficiency Mode (EcoQoS)", |ui| {
            if ui
                .button("Enable")
                .on_hover_text("Enable EcoQoS / background efficiency throttling")
                .clicked()
            {
                out = Some(ProcessRowAction::EfficiencyMode(true));
                ui.close();
            }
            if ui
                .button("Disable")
                .on_hover_text("Disable EcoQoS / restore normal scheduling")
                .clicked()
            {
                out = Some(ProcessRowAction::EfficiencyMode(false));
                ui.close();
            }
        })
        .response
        .on_hover_text(ProcessRowAction::EfficiencyMode(true).hint());
    });
    out
}

/// Draws the action set once; used by both the toolbar and the context menu.
/// Returns the clicked action.
pub(crate) fn process_action_buttons(ui: &mut egui::Ui, enabled: bool) -> Option<ProcessRowAction> {
    let mut out = None;
    for &a in ProcessRowAction::ALL {
        let reason = a.platform_reason();
        let r = ui.add_enabled(enabled && reason.is_none(), egui::Button::new(a.label()));
        let r = match reason {
            Some(why) => r.on_disabled_hover_text(why),
            None => r.on_hover_text(a.hint()),
        };
        if r.clicked() {
            out = Some(a);
        }
    }
    if let Some(a) = efficiency_mode_menu(ui, enabled) {
        out = Some(a);
    }
    if let Some(a) = signal_menu(ui, enabled) {
        out = Some(a);
    }
    out
}

/// Inline actions on the dense Processes toolbar (at most three). `Inspect` is primary.
pub(crate) const PROCESS_BAR_INLINE: [ProcessRowAction; 3] = [
    ProcessRowAction::Inspect,
    ProcessRowAction::Suspend,
    ProcessRowAction::Resume,
];

/// Secondary actions in the "More actions" overflow menu.
pub(crate) const PROCESS_BAR_OVERFLOW: &[ProcessRowAction] = &[
    ProcessRowAction::Priority,
    #[cfg(not(target_os = "macos"))]
    ProcessRowAction::Affinity,
    ProcessRowAction::Pin,
    ProcessRowAction::CopyPid,
    ProcessRowAction::CopyName,
];

/// Destructive actions, last in the overflow menu. Each one opens the hold-to-confirm dialog.
pub(crate) const PROCESS_BAR_DESTRUCTIVE: [ProcessRowAction; 2] =
    [ProcessRowAction::Quit, ProcessRowAction::ForceQuit];

/// One dense toolbar button: hit target >= 24x24, tooltip, accessible name, and a 2.0 px
/// focus ring while it has keyboard focus.
pub(crate) fn process_bar_button(
    ui: &mut egui::Ui,
    action: ProcessRowAction,
    enabled: bool,
    primary: bool,
    spec: &crate::style::StyleSpec,
    tokens: &crate::style::ResolvedStyleTokens,
) -> egui::Response {
    let reason = action.platform_reason();
    let text = if primary {
        RichText::new(action.label())
            .strong()
            .color(tokens.text_accent)
    } else {
        RichText::new(action.label())
    };
    let mut button = egui::Button::new(text)
        .min_size(Vec2::splat(24.0))
        .corner_radius(CornerRadius::same(
            spec.geometry.control_radius.round().clamp(0.0, 255.0) as u8,
        ));
    if primary {
        button = button.stroke(Stroke::new(1.0, tokens.accent));
    }
    let resp = ui.add_enabled(enabled && reason.is_none(), button);
    let label = action.label();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, resp.enabled(), label));
    if resp.has_focus() {
        crate::style_painters::draw_focus_ring(
            ui.painter(),
            resp.rect,
            spec.geometry.control_radius,
            tokens,
        );
    }
    match reason {
        Some(why) => resp.on_disabled_hover_text(why),
        None => resp.on_hover_text(action.hint()),
    }
}

/// Dense Processes toolbar: Inspect (primary), Suspend, Resume inline; every other action
/// in a "More actions" overflow menu that fades in over `spec.motion.menu_ms` (~250 ms).
pub(crate) fn process_action_bar(
    ui: &mut egui::Ui,
    enabled: bool,
    spec: &crate::style::StyleSpec,
    tokens: &crate::style::ResolvedStyleTokens,
    reduced_motion: bool,
) -> Option<ProcessRowAction> {
    let mut out = None;
    for (i, &a) in PROCESS_BAR_INLINE.iter().enumerate() {
        if process_bar_button(ui, a, enabled, i == 0, spec, tokens).clicked() {
            out = Some(a);
        }
    }

    let anim_id = egui::Id::unique("nexus_process_more_actions_fade");
    let fade_secs = if reduced_motion {
        0.0
    } else {
        spec.motion.menu_ms / 1000.0
    };
    let more = egui::Button::new("More actions \u{25BE}")
        .min_size(Vec2::splat(24.0))
        .corner_radius(CornerRadius::same(
            spec.geometry.control_radius.round().clamp(0.0, 255.0) as u8,
        ));
    let (more_resp, menu) = ui
        .add_enabled_ui(enabled, |ui| {
            egui::containers::menu::MenuButton::from_button(more).ui(ui, |ui| {
                let t = ui.ctx().animate_bool_with_time(anim_id, true, fade_secs);
                ui.set_opacity(t);
                let mut picked = None;
                for &a in PROCESS_BAR_OVERFLOW {
                    let reason = a.platform_reason();
                    let r = ui.add_enabled(reason.is_none(), egui::Button::new(a.label()));
                    let r = match reason {
                        Some(why) => r.on_disabled_hover_text(why),
                        None => r.on_hover_text(a.hint()),
                    };
                    if r.clicked() {
                        picked = Some(a);
                    }
                }
                if let Some(a) = efficiency_mode_menu(ui, true) {
                    picked = Some(a);
                }
                if let Some(a) = signal_menu(ui, true) {
                    picked = Some(a);
                }
                ui.separator();
                for a in PROCESS_BAR_DESTRUCTIVE {
                    let r = ui
                        .button(RichText::new(a.label()).color(hig_red(ui)))
                        .on_hover_text(format!("{} (hold to confirm)", a.hint()));
                    if r.clicked() {
                        picked = Some(a);
                    }
                }
                if picked.is_some() {
                    ui.close();
                }
                picked
            })
        })
        .inner;
    if menu.is_none() {
        // Closed: reset so the next open fades in again.
        ui.ctx().animate_bool_with_time(anim_id, false, 0.0);
    }
    more_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, more_resp.enabled(), "More actions")
    });
    if more_resp.has_focus() {
        crate::style_painters::draw_focus_ring(
            ui.painter(),
            more_resp.rect,
            spec.geometry.control_radius,
            tokens,
        );
    }
    more_resp.on_hover_text("More actions: priority, copy, signals, quit and force quit");
    if let Some(a) = menu.and_then(|m| m.inner) {
        out = Some(a);
    }
    out
}

pub(crate) fn process_visible_limit(
    rows: &[ProcessTableRowView],
    selected_pid: Option<i32>,
    base_limit: usize,
) -> usize {
    let Some(pid) = selected_pid else {
        return base_limit;
    };
    rows.iter()
        .position(|r| r.snapshot.key.pid == pid)
        .map_or(base_limit, |idx| (idx + 10).max(base_limit))
}

/// The process a context-menu action targets: the key captured when the menu opened,
/// only if that process is still in the live set. `None` means it exited.
pub(crate) fn resolve_menu_target(
    captured: Option<ProcessKey>,
    mut live: impl Iterator<Item = ProcessKey>,
) -> Option<ProcessKey> {
    let k = captured?;
    live.any(|l| l == k).then_some(k)
}
