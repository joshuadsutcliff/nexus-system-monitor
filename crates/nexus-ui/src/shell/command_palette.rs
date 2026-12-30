#![forbid(unsafe_code)]

use crate::desktop::GuiApp;
use crate::views::pages_editor::EditIntent;
use crate::views::{Destination, GuiView};
use egui::{Color32, RichText, Vec2};
use nexus_core::HostPlatform;

impl GuiApp {
    /// A command palette action. The edit toggle and the actions that leave the page go
    /// through the page editor's ConfirmLeave when a page edit is open.
    pub(crate) fn palette_action(&mut self, code: u8) {
        match code {
            2 => self.toggle_page_edit(),
            1 | 4 | 6 if self.page_editor.is_editing() => {
                self.leave_page_edit(EditIntent::PaletteAction(code));
            }
            _ => self.run_palette_action(code),
        }
    }

    pub(crate) fn run_palette_action(&mut self, code: u8) {
        match code {
            0 => self.toggle_gaming_mode(),
            1 => self.toggle_popout_mode(),
            2 => self.toggle_page_edit(),
            3 => {
                self.sleep_preventing = !self.sleep_preventing;
                self.mark_prefs_dirty();
            }
            4 => self.screensaver_active = true,
            5 => self.optimize_memory_dry_run(),
            6 => {
                self.active_view = GuiView::Dest(Destination::Benchmarks);
            }
            7 => self.file_lock_finder.open_dialog(),
            8 => self.welcome_tour.replay(),
            _ => {
                self.active_view = GuiView::Dest(Destination::Benchmarks);
            }
        }
    }

    pub(crate) fn draw_command_palette_modal(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let modal_id = egui::Id::unique("nexus_command_palette_modal");
        // Detect the first frame after opening: the modal was not shown on the previous frame.
        let frame_nr = ui.ctx().cumulative_frame_nr();
        let shown_key = modal_id.with("last_shown_frame");
        let just_opened = ui.ctx().data_mut(|d| {
            let prev = d.get_temp::<u64>(shown_key);
            d.insert_temp(shown_key, frame_nr);
            prev.is_none_or(|p| p.saturating_add(1) < frame_nr)
        });
        let modal = egui::Modal::new(modal_id)
            .backdrop_color(Color32::from_black_alpha(150))
            .area(
                egui::Modal::default_area(modal_id)
                    .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 72.0)),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new("Command Palette (Cmd+K / Ctrl+K)").strong());
                ui.add_space(4.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.command_palette_query)
                        .hint_text("Type a destination or action...")
                        .desired_width(ui.available_width()),
                );
                if just_opened {
                    resp.request_focus();
                }
                ui.separator();
                let q = self.command_palette_query.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(250.0)
                    .show(ui, |ui| {
                        for nav in GuiView::ALL_SIDEBAR
                            .into_iter()
                            .chain(std::iter::once(GuiView::Dest(Destination::Settings)))
                        {
                            let label = format!("Go to: {}", nav.title());
                            if (q.is_empty() || label.to_ascii_lowercase().contains(&q))
                                && ui
                                    .selectable_label(false, RichText::new(label).color(accent))
                                    .clicked()
                            {
                                self.command_palette_open = false;
                                if nav == GuiView::Dest(Destination::Summary) {
                                    // "Go to: Dashboard" opens the Dashboard page, through
                                    // ConfirmLeave when another page is in Edit.
                                    self.request_open_page(crate::pages::model::PageId(
                                        crate::pages::store::DASHBOARD_PAGE_ID.to_string(),
                                    ));
                                } else {
                                    self.active_view = nav;
                                }
                                self.platform_cache.ensure_loaded_sync_for_view(nav);
                            }
                        }
                        let sleep_lbl = match HostPlatform::current() {
                            HostPlatform::MacOs => "Action: Toggle Prevent Sleep (caffeinate -di)",
                            HostPlatform::Windows => {
                                "Action: Toggle Prevent Sleep (SetThreadExecutionState)"
                            }
                            HostPlatform::Linux => "Action: Toggle Prevent Sleep (systemd-inhibit)",
                        };
                        let actions: [(&str, u8); 9] = [
                            ("Action: Toggle Gaming Mode", 0),
                            ("Action: Toggle Popout Mini-Monitor Window", 1),
                            ("Action: Toggle Edit Dashboard Page", 2),
                            (sleep_lbl, 3),
                            ("Action: Launch F12 Tempest Tunnel Screensaver", 4),
                            ("Action: Optimize Memory (dry run)", 5),
                            ("Action: Run Benchmark", 6),
                            ("Action: File Lock Finder", 7),
                            ("Action: Replay Welcome Tour", 8),
                        ];
                        let mut palette_pick: Option<u8> = None;
                        for (lbl, code) in actions {
                            if (q.is_empty() || lbl.to_ascii_lowercase().contains(&q))
                                && ui.selectable_label(false, lbl).clicked()
                            {
                                palette_pick = Some(code);
                                self.command_palette_open = false;
                            }
                        }
                        if let Some(code) = palette_pick {
                            self.palette_action(code);
                        }
                    });
            });
        // Escape (top modal, no popup open) or a backdrop click closes the palette.
        if modal.should_close() {
            self.command_palette_open = false;
        }
    }
}
