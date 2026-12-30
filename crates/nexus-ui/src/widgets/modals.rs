#![forbid(unsafe_code)]

use crate::liquid::draw_hairline;
use crate::theme::ThemeEngine;
use crate::theme::spacing::{
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION, TEXT_TITLE,
};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_gray, hig_green, hig_red, hig_status_pill,
};
use egui::{Color32, FontId, RichText, Vec2};
use nexus_automation::{ActionError, ActionReceipt};
use nexus_core::{FileLockReport, ProcessKey};
use std::collections::HashMap;
use std::path::PathBuf;

/// UI actions emitted by `draw_file_lock_finder_modal` for the host shell to execute on worker threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileLockModalAction {
    PickFile,
    PickFolder,
    Recheck,
    Terminate { pid: u32, key: ProcessKey },
}

/// Pure UI and async-channel state for the File Lock Finder modal.
#[derive(Default)]
pub struct FileLockFinderState {
    pub open: bool,
    pub target_paths: Vec<PathBuf>,
    pub scanning: bool,
    pub report: Option<FileLockReport>,
    pub scan_rx: Option<std::sync::mpsc::Receiver<FileLockReport>>,
    pub picker_rx: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    pub terminate_rx: Option<std::sync::mpsc::Receiver<(u32, Result<ActionReceipt, ActionError>)>>,
    pub terminating_pid: Option<u32>,
    pub entry_feedback: HashMap<u32, (bool, String)>,
}

impl FileLockFinderState {
    pub fn open_dialog(&mut self) {
        self.open = true;
    }

    pub fn close_dialog(&mut self) {
        self.open = false;
    }

    pub fn begin_scan(&mut self, paths: Vec<PathBuf>) {
        self.open = true;
        self.target_paths = paths;
        self.scanning = !self.target_paths.is_empty();
        self.report = None;
        self.scan_rx = None;
        self.entry_feedback.clear();
        self.terminating_pid = None;
    }

    pub fn apply_report(&mut self, report: FileLockReport) {
        self.scanning = false;
        self.scan_rx = None;
        self.report = Some(report);
    }

    pub fn apply_terminate_result(&mut self, pid: u32, result: Result<ActionReceipt, ActionError>) {
        if self.terminating_pid == Some(pid) {
            self.terminating_pid = None;
        }
        let feedback = match result {
            Ok(receipt) => (
                true,
                format!(
                    "{} (PID {}): {} - {}. Click Recheck to confirm release.",
                    receipt.process_name, receipt.pid, receipt.action, receipt.detail
                ),
            ),
            Err(ActionError::Refused { pid, reason }) => {
                (false, format!("Refused (PID {pid}): {reason}"))
            }
            Err(err) => (false, crate::confirm::describe_error(&err)),
        };
        self.entry_feedback.insert(pid, feedback);
    }

    pub fn clear(&mut self) {
        self.target_paths.clear();
        self.scanning = false;
        self.report = None;
        self.scan_rx = None;
        self.terminating_pid = None;
        self.terminate_rx = None;
        self.entry_feedback.clear();
    }

    /// Drains non-blocking worker channels for scan reports and process termination results.
    /// Returns a newly picked path if a file/folder picker just completed.
    pub fn poll_channels(&mut self) -> Option<PathBuf> {
        let mut picked_path = None;
        if let Some(rx) = &self.picker_rx {
            match rx.try_recv() {
                Ok(opt_path) => {
                    self.picker_rx = None;
                    picked_path = opt_path;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.picker_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.scan_rx {
            match rx.try_recv() {
                Ok(report) => self.apply_report(report),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.scanning = false;
                    self.scan_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.terminate_rx {
            match rx.try_recv() {
                Ok((pid, res)) => {
                    self.terminate_rx = None;
                    self.apply_terminate_result(pid, res);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.terminating_pid = None;
                    self.terminate_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        picked_path
    }
}

/// Draws the File Lock Finder modal window and returns any requested async actions.
pub fn draw_file_lock_finder_modal(
    ctx: &egui::Context,
    state: &mut FileLockFinderState,
    accent: Color32,
) -> Vec<FileLockModalAction> {
    let mut actions = Vec::new();
    if !state.open {
        return actions;
    }

    let mut close_clicked = false;
    let style = ctx.global_style();
    let solid = egui::Frame::window(&style).fill(style.visuals.panel_fill.to_opaque());
    let modal_id = egui::Id::unique("nexus_file_lock_finder_modal");
    let modal = egui::Modal::new(modal_id)
        .backdrop_color(Color32::from_black_alpha(150))
        .frame(solid)
        .area(egui::Modal::default_area(modal_id).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO))
        .show(ctx, |ui| {
            ui.set_width(680.0);
            ui.set_min_height(340.0);
            ui.set_max_height(480.0);
            ui.label(
                RichText::new("File Lock Finder")
                    .font(FontId::proportional(TEXT_BODY))
                    .strong(),
            );
            ui.add_space(SPACE_XS);
            let picker_open = state.picker_rx.is_some();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!picker_open, egui::Button::new("Pick File..."))
                    .clicked()
                {
                    actions.push(FileLockModalAction::PickFile);
                }
                if ui
                    .add_enabled(!picker_open, egui::Button::new("Pick Folder..."))
                    .clicked()
                {
                    actions.push(FileLockModalAction::PickFolder);
                }
                if ui
                    .add_enabled(
                        !state.target_paths.is_empty() && !state.scanning,
                        egui::Button::new("Recheck"),
                    )
                    .clicked()
                {
                    actions.push(FileLockModalAction::Recheck);
                }
                if ui
                    .add_enabled(
                        !state.target_paths.is_empty() || state.report.is_some(),
                        egui::Button::new("Clear"),
                    )
                    .clicked()
                {
                    state.clear();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                });
            });

            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new("Drop any file or folder onto the Nexus window to inspect locking processes.")
                    .font(FontId::proportional(TEXT_CAPTION))
                    .color(ui.visuals().weak_text_color()),
            );
            ui.separator();

            if !state.target_paths.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Target:").strong());
                    for p in state.target_paths.iter().take(4) {
                        hig_status_pill(ui, &p.display().to_string(), accent);
                    }
                    if state.target_paths.len() > 4 {
                        hig_status_pill(
                            ui,
                            &format!("+{} more", state.target_paths.len() - 4),
                            hig_gray(ui),
                        );
                    }
                });
                ui.add_space(SPACE_XS);
            }

            if state.scanning {
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Scanning for locking processes...")
                            .font(FontId::proportional(TEXT_BODY))
                            .strong(),
                    );
                });
                return;
            }

            let Some(report) = state.report.as_ref() else {
                ui.add_space(SPACE_SM);
                ui.label(
                    RichText::new("Select a file or folder above, or drop one onto the window.")
                        .color(ui.visuals().weak_text_color()),
                );
                return;
            };

            ui.horizontal_wrapped(|ui| {
                hig_status_pill(
                    ui,
                    &format!("Scanned files: {}", report.scanned_files),
                    hig_blue(ui),
                );
                hig_status_pill(
                    ui,
                    &format!("Locking processes: {}", report.entries.len()),
                    if report.entries.is_empty() {
                        hig_green(ui)
                    } else {
                        hig_amber(ui)
                    },
                );
                if report.truncated {
                    hig_status_pill(ui, "Truncated", hig_red(ui));
                }
            });

            if report.truncated {
                ui.add_space(SPACE_XS);
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, "Warning", hig_amber(ui));
                        ui.label("Scan results were truncated due to path limit or timeout; some locking processes may be omitted.");
                    });
                });
            }

            if let Some(note) = &report.privilege_note {
                ui.add_space(SPACE_XS);
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        hig_status_pill(ui, "Privilege Note", hig_blue(ui));
                        ui.label(note);
                    });
                });
            }

            if !report.warnings.is_empty() {
                ui.add_space(SPACE_XS);
                hig_card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    for w in &report.warnings {
                        ui.colored_label(
                            hig_amber(ui),
                            RichText::new(format!("Warning: {w}"))
                                .font(FontId::proportional(TEXT_CAPTION)),
                        );
                    }
                });
            }

            ui.add_space(SPACE_SM);
            if report.entries.is_empty() {
                ui.label(
                    RichText::new("No locking processes found.")
                        .font(FontId::proportional(TEXT_BODY))
                        .strong(),
                );
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("file_lock_entries_scroll")
                .max_height((ui.available_height() - 8.0).max(160.0))
                .show(ui, |ui| {
                    for entry in &report.entries {
                        hig_card(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&entry.process_name)
                                                .font(FontId::proportional(TEXT_BODY))
                                                .strong(),
                                        );
                                        hig_status_pill(
                                            ui,
                                            &format!("PID {}", entry.pid),
                                            hig_gray(ui),
                                        );
                                        let kind_label = match &entry.service_name {
                                            Some(svc) => format!("{} ({svc})", entry.app_type),
                                            None => entry.app_type.clone(),
                                        };
                                        hig_status_pill(ui, &kind_label, hig_blue(ui));
                                    });
                                    ui.label(
                                        RichText::new(&entry.matched_path)
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let can_end = entry.process_key.is_some()
                                            && state.terminating_pid != Some(entry.pid);
                                        let btn = ui.add_enabled(
                                            can_end,
                                            egui::Button::new("End Process"),
                                        );
                                        let btn = if entry.process_key.is_none() {
                                            btn.on_disabled_hover_text(
                                                "Process key unavailable (process may have exited or require elevation).",
                                            )
                                        } else {
                                            btn.on_hover_text(
                                                "Send Terminate (SIGTERM / TerminateProcess) via ActionCoordinator",
                                            )
                                        };
                                        if btn.clicked()
                                            && let Some(key) = entry.process_key
                                        {
                                            actions.push(FileLockModalAction::Terminate {
                                                pid: entry.pid,
                                                key,
                                            });
                                        }
                                    },
                                );
                            });
                            if let Some((ok, msg)) = state.entry_feedback.get(&entry.pid) {
                                ui.add_space(SPACE_XS);
                                let col = if *ok { hig_green(ui) } else { hig_red(ui) };
                                ui.colored_label(
                                    col,
                                    RichText::new(msg).font(FontId::proportional(TEXT_CAPTION)),
                                );
                            }
                        });
                        ui.add_space(SPACE_XS);
                    }
                });
        });

    // Close button, Escape (top modal, no popup open) or a backdrop click closes the dialog.
    if close_clicked || modal.should_close() {
        state.close_dialog();
    }
    actions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WelcomeTourState {
    pub open: bool,
    pub step: u8,
}

impl WelcomeTourState {
    pub const STEP_COUNT: u8 = 4;

    pub fn new(open: bool) -> Self {
        Self { open, step: 0 }
    }

    pub fn replay(&mut self) {
        self.open = true;
        self.step = 0;
    }

    /// Advances to the next step; closes and returns `true` when finishing the final step.
    pub fn advance(&mut self) -> bool {
        if self.step + 1 < Self::STEP_COUNT {
            self.step += 1;
            false
        } else {
            self.open = false;
            true
        }
    }

    pub fn prev(&mut self) {
        self.step = self.step.saturating_sub(1);
    }

    pub fn dismiss(&mut self) {
        self.open = false;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WelcomeTourOutcome {
    pub prefs_dirty: bool,
    pub completed_or_skipped: bool,
}

/// Renders the 4-step first-launch Welcome & Feature Intro modal.
pub fn draw_welcome_tour_modal(
    ctx: &egui::Context,
    state: &mut WelcomeTourState,
    theme: &mut ThemeEngine,
    accent: Color32,
) -> WelcomeTourOutcome {
    let mut outcome = WelcomeTourOutcome::default();
    if !state.open {
        return outcome;
    }

    let step = state.step.min(WelcomeTourState::STEP_COUNT - 1);
    state.step = step;

    let style = ctx.global_style();
    let frame = egui::Frame::window(&style)
        .fill(style.visuals.window_fill().to_opaque())
        .inner_margin(egui::Margin::same(20));

    let modal_resp = egui::Modal::new(egui::Id::unique("nexus_welcome_tour_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(540.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Welcome to Nexus System Monitor")
                        .font(FontId::proportional(TEXT_TITLE))
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    hig_status_pill(
                        ui,
                        &format!("Step {} of {}", step + 1, WelcomeTourState::STEP_COUNT),
                        accent,
                    );
                });
            });
            ui.add_space(SPACE_XS);

            // Step progress indicator
            ui.horizontal(|ui| {
                let titles = [
                    "Honest Telemetry",
                    "Themes & NexusGlass",
                    "Everyday Tools",
                    "Power-User Opt-Ins",
                ];
                for (idx, lbl) in titles.iter().enumerate() {
                    let active = idx as u8 == step;
                    let col = if active {
                        accent
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    if ui
                        .selectable_label(active, RichText::new(*lbl).font(FontId::proportional(TEXT_CAPTION)).color(col))
                        .clicked()
                    {
                        state.step = idx as u8;
                    }
                }
            });

            ui.add_space(SPACE_SM);
            draw_hairline(ui);
            ui.add_space(SPACE_SM);

            match step {
                0 => {
                    ui.label(
                        RichText::new("1. Honest Telemetry")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Every metric in Nexus carries a live ValueState badge (Measured, Unavailable, or Permission-Gated). Zero fake zeroes, zero placeholder curves.",
                    );
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new("• CPU & Apple Silicon / x86 package telemetry from native OS collectors\n• GPU utilization, unified or discrete VRAM, and thermal states\n• Memory composition, swap pressure, and NVMe/SSD SMART health")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
                1 => {
                    ui.label(
                        RichText::new("2. Themes & Opt-In NexusGlass")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Nexus starts in crisp Standard visuals so text and charts stay sharp on every display. You can opt in to NexusGlass frosted refraction and edge bevels at any time.",
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        let glass_on = theme.effective_nexusglass_enabled();
                        let btn_label = if glass_on {
                            "NexusGlass: Active (Switch to Standard)"
                        } else {
                            "Try NexusGlass"
                        };
                        if ui
                            .add_enabled(
                                !theme.os_reduced_transparency,
                                egui::Button::new(btn_label),
                            )
                            .clicked()
                        {
                            theme.nexusglass_enabled = !theme.nexusglass_enabled;
                            outcome.prefs_dirty = true;
                        }
                        if theme.os_reduced_transparency {
                            hig_status_pill(ui, "OS Reduce Transparency Active", hig_amber(ui));
                        } else if glass_on {
                            hig_status_pill(ui, "NexusGlass On", hig_green(ui));
                        } else {
                            hig_status_pill(ui, "Standard Visuals", hig_gray(ui));
                        }
                    });
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new(
                            "Tip: Enabling Freeze Behind in Settings > Appearance holds the last backdrop frame so screenshots capture Nexus with live glass active.",
                        )
                        .font(FontId::proportional(TEXT_CAPTION))
                        .color(ui.visuals().weak_text_color()),
                    );
                }
                2 => {
                    ui.label(
                        RichText::new("3. Everyday Tools")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Inspect and manage running work without leaving one native window:",
                    );
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new("• Processes + EcoQoS: inspect process trees, adjust priority, and apply Efficiency Mode\n• File Lock Finder: drag and drop any file or folder onto Nexus to see which process holds a lock\n• Disk Space Treemap & 3D Visualizer: spot large directories and duplicate files\n• Health Trends: click or drag across the SQLite history chart to time-travel to any spike")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
                _ => {
                    ui.label(
                        RichText::new("4. Power-User Opt-Ins")
                            .font(FontId::proportional(TEXT_SECTION))
                            .strong(),
                    );
                    ui.add_space(SPACE_XS);
                    ui.label(
                        "Advanced integrations stay off by default until you turn them on in Settings:",
                    );
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new("• Settings > Sensors: HWiNFO64 shared memory and LibreHardwareMonitor HTTP bridge\n• Settings > Automation: opt-in live process rules and Quiet Hours\n• Settings > AI Access: read-only local stdio MCP server (`nexus --mcp`) with privacy redaction\n• Popout HUD & Cmd+K Command Palette: jump to any page or action from anywhere")
                            .color(ui.visuals().weak_text_color()),
                    );
                }
            }

            ui.add_space(SPACE_MD);
            draw_hairline(ui);
            ui.add_space(SPACE_SM);

            ui.horizontal(|ui| {
                if ui.button("Skip").clicked() {
                    state.dismiss();
                    outcome.completed_or_skipped = true;
                    outcome.prefs_dirty = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let is_last = step + 1 >= WelcomeTourState::STEP_COUNT;
                    let next_label = if is_last { "Finish" } else { "Next →" };
                    if ui.button(RichText::new(next_label).strong()).clicked() && state.advance() {
                        outcome.completed_or_skipped = true;
                        outcome.prefs_dirty = true;
                    }
                    if step > 0 && ui.button("← Back").clicked() {
                        state.prev();
                    }
                });
            });
        });

    if modal_resp.should_close() {
        state.dismiss();
        outcome.completed_or_skipped = true;
        outcome.prefs_dirty = true;
    }

    outcome
}

#[cfg(test)]
mod modals_tests {
    use super::*;
    use nexus_automation::ActionError;
    use nexus_core::{FileLockReport, ProcessKey};
    #[test]
    fn file_lock_finder_state_transitions_open_report_and_clear() {
        let mut state = FileLockFinderState::default();
        assert!(!state.open);
        assert!(!state.scanning);
        assert!(state.report.is_none());

        let dropped = vec![PathBuf::from("/tmp/locked.db")];
        state.begin_scan(dropped.clone());
        assert!(state.open);
        assert!(state.scanning);
        assert_eq!(state.target_paths, dropped);
        assert!(state.report.is_none());

        let report = FileLockReport {
            target_paths: vec!["/tmp/locked.db".to_string()],
            entries: vec![nexus_core::FileLockEntry {
                pid: 4242,
                process_name: "sqlite3".to_string(),
                matched_path: "/tmp/locked.db".to_string(),
                app_type: "Process".to_string(),
                service_name: None,
                process_key: Some(ProcessKey {
                    pid: 4242,
                    creation_token_us: 99,
                    uid: Some(501),
                }),
            }],
            scanned_files: 1,
            truncated: true,
            privilege_note: Some("Run elevated for root locks.".to_string()),
            warnings: vec!["Sample warning".to_string()],
        };
        state.apply_report(report.clone());
        assert!(state.open);
        assert!(!state.scanning);
        assert_eq!(state.report.as_ref(), Some(&report));

        state.apply_terminate_result(
            4242,
            Err(ActionError::Refused {
                pid: 4242,
                reason: "protected".to_string(),
            }),
        );
        let (ok, msg) = state.entry_feedback.get(&4242).expect("feedback recorded");
        assert!(!ok);
        assert!(msg.contains("Refused"));

        state.clear();
        assert!(state.target_paths.is_empty());
        assert!(state.report.is_none());
        assert!(!state.scanning);
        assert!(state.entry_feedback.is_empty());

        state.close_dialog();
        assert!(!state.open);
    }

    #[test]
    fn welcome_tour_state_transitions_cover_steps_skip_finish_and_replay() {
        let mut tour = WelcomeTourState::new(true);
        assert!(tour.open);
        assert_eq!(tour.step, 0);

        assert!(!tour.advance());
        assert_eq!(tour.step, 1);
        assert!(tour.open);

        assert!(!tour.advance());
        assert_eq!(tour.step, 2);

        tour.prev();
        assert_eq!(tour.step, 1);

        assert!(!tour.advance());
        assert!(!tour.advance());
        assert_eq!(tour.step, 3);
        assert!(tour.open);

        // Advancing from final step (3) finishes and closes.
        assert!(tour.advance());
        assert!(!tour.open);

        // Replay resets to step 0 and reopens.
        tour.replay();
        assert!(tour.open);
        assert_eq!(tour.step, 0);

        // Skip / Esc dismisses immediately.
        tour.advance();
        tour.dismiss();
        assert!(!tour.open);
    }
}
