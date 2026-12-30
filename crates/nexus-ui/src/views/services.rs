#![forbid(unsafe_code)]

use crate::theme::spacing::{SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_CAPTION};
use crate::views::platform_cache::PlatformDataCache;
use crate::widgets::banners::{open_macos_privacy_pane, reveal_path_in_file_manager};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_gray, hig_green, hig_status_pill, hig_view_header,
};
use egui::{Color32, FontId, RichText};
use nexus_core::{HostPlatform, ServiceEntry, ServiceStartType, ServiceState};
use std::path::Path;

fn service_scope_label(svc: &ServiceEntry) -> &str {
    if !svc.user_account.is_empty() {
        return svc.user_account.as_str();
    }
    if svc.name.starts_with("com.apple.") {
        if HostPlatform::current().is_macos() {
            "Apple System"
        } else {
            "OS System"
        }
    } else if svc.binary_path.starts_with("/Library/") {
        "System Daemon"
    } else if svc.name.starts_with("application.") || svc.binary_path.contains("/Users/") {
        "User App / Agent"
    } else {
        "User Session"
    }
}

pub fn draw_services_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    status_out: &mut String,
    accent: Color32,
) {
    if cache.services.is_empty() {
        cache.refresh_services();
    }
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        match plat {
            HostPlatform::MacOs => "Background Services & Launch Daemons",
            HostPlatform::Windows => "Background Services & Windows SCM",
            HostPlatform::Linux => "Background Services & systemd Units",
        },
        match plat {
            HostPlatform::MacOs => {
                "Inspect active macOS launchd daemons and agents, and filter by runtime state. Read-only."
            }
            HostPlatform::Windows => {
                "Inspect registered Windows Service Control Manager (SCM) services, and filter by runtime state. Read-only."
            }
            HostPlatform::Linux => {
                "Inspect registered Linux systemd service units, and filter by runtime state. Read-only."
            }
        },
        accent,
    );

    let total_services = cache.services.len();
    let running_count = cache
        .services
        .iter()
        .filter(|s| s.state == ServiceState::Running)
        .count();
    let stopped_count = total_services.saturating_sub(running_count);

    let query = cache.service_filter.trim().to_ascii_lowercase();
    let mut chosen: Option<ServiceRowAction> = None;

    let visible: Vec<ServiceEntry> = cache
        .services
        .iter()
        .filter(|s| {
            (query.is_empty()
                || s.name.to_ascii_lowercase().contains(&query)
                || s.binary_path.to_ascii_lowercase().contains(&query))
                && cache.service_state_filter.is_none_or(|st| s.state == st)
        })
        .take(80)
        .cloned()
        .collect();
    let order: Vec<String> = visible.iter().map(|s| s.name.to_string()).collect();
    cache.service_selection.prune(&order);

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.service_filter)
                    .hint_text("Filter by service label or binary path...")
                    .desired_width(220.0),
            );
            ui.separator();
            for (filter_opt, label) in [
                (None, format!("All ({total_services})")),
                (
                    Some(ServiceState::Running),
                    format!("Running ({running_count})"),
                ),
                (
                    Some(ServiceState::Stopped),
                    format!("Stopped / On-Demand ({stopped_count})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.service_state_filter == filter_opt, label)
                    .clicked()
                {
                    cache.service_state_filter = filter_opt;
                }
            }
            ui.separator();
            if ui.button("Refresh").clicked() {
                cache.refresh_services();
            }
            if plat.is_macos()
                && ui
                    .small_button("Login Items...")
                    .on_hover_text(
                        "Open macOS System Settings › General › Login Items & Extensions",
                    )
                    .clicked()
            {
                open_macos_privacy_pane(
                    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                );
            }
        });
        ui.add_space(SPACE_SM);

        // Selection toolbar: read-only actions on the selected service.
        let selected_name = cache.service_selection.primary().cloned();
        let selected_svc = selected_name
            .as_ref()
            .and_then(|n| visible.iter().find(|s| s.name.as_str() == n.as_str()));
        ui.horizontal_wrapped(|ui| {
            let has_sel = selected_svc.is_some();
            let has_path = selected_svc.is_some_and(|s| !s.binary_path.is_empty());
            ui.label(
                RichText::new(if has_sel {
                    "1 selected"
                } else {
                    "No selection"
                })
                .font(FontId::proportional(TEXT_CAPTION))
                .color(ui.visuals().weak_text_color()),
            );
            for act in ServiceRowAction::ALL {
                let enabled = if act == ServiceRowAction::CopyName {
                    has_sel
                } else {
                    has_path
                };
                if ui
                    .add_enabled(enabled, egui::Button::new(act.label()))
                    .clicked()
                {
                    chosen = Some(act);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                hig_status_pill(
                    ui,
                    &format!("{} shown", visible.len()),
                    if visible.is_empty() {
                        hig_gray(ui)
                    } else {
                        accent
                    },
                );
            });
        });
        ui.add_space(SPACE_SM);

        if visible.is_empty() {
            ui.label(
                RichText::new("No services match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("services_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_LG).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("services_table")
                        .num_columns(5)
                        .striped(true)
                        .spacing([SPACE_MD, SPACE_XS])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Service Label").strong());
                            ui.label(RichText::new("Status").strong());
                            ui.label(RichText::new("Startup").strong());
                            ui.label(RichText::new("PID").strong());
                            ui.label(RichText::new("Scope").strong());
                            ui.end_row();

                            let mods = ui.input(|i| crate::selection::ClickMods {
                                range: i.modifiers.shift,
                                toggle: i.modifiers.command,
                            });
                            for svc in &visible {
                                let is_sel =
                                    cache.service_selection.contains(&svc.name.to_string());
                                let lbl_resp = ui.add(
                                    egui::Button::selectable(is_sel, svc.name.as_str())
                                        .frame_when_inactive(false),
                                );
                                let lbl_resp = if svc.binary_path.is_empty() {
                                    lbl_resp
                                } else {
                                    lbl_resp.on_hover_text(format!("Binary: {}", svc.binary_path))
                                };
                                if lbl_resp.clicked() {
                                    cache.service_selection.click(
                                        &svc.name.to_string(),
                                        mods,
                                        &order,
                                    );
                                }
                                if lbl_resp.secondary_clicked() {
                                    cache
                                        .service_selection
                                        .context_target(&svc.name.to_string(), &order);
                                }
                                lbl_resp.context_menu(|ui| {
                                    for act in ServiceRowAction::ALL {
                                        let enabled = act == ServiceRowAction::CopyName
                                            || !svc.binary_path.is_empty();
                                        if ui
                                            .add_enabled(enabled, egui::Button::new(act.label()))
                                            .clicked()
                                        {
                                            chosen = Some(act);
                                            ui.close();
                                        }
                                    }
                                });
                                let (badge_txt, badge_col) = match svc.state {
                                    ServiceState::Running => ("Running", hig_green(ui)),
                                    ServiceState::Stopped => match svc.start_type {
                                        ServiceStartType::Automatic
                                        | ServiceStartType::AutomaticDelayed
                                        | ServiceStartType::Manual => ("Loaded", hig_blue(ui)),
                                        _ => ("Stopped", hig_gray(ui)),
                                    },
                                    ServiceState::Paused
                                    | ServiceState::StartPending
                                    | ServiceState::StopPending => {
                                        (svc.state.as_str(), hig_amber(ui))
                                    }
                                    ServiceState::Unknown => ("Unknown", hig_gray(ui)),
                                };
                                hig_status_pill(ui, badge_txt, badge_col);
                                ui.label(svc.start_type.as_str());
                                ui.label(
                                    svc.pid.map_or_else(|| "—".to_string(), |p| p.to_string()),
                                );
                                ui.label(
                                    RichText::new(service_scope_label(svc))
                                        .color(ui.visuals().weak_text_color()),
                                );
                                ui.end_row();
                            }
                        });
                });
        }
    });

    if let Some(act) = chosen
        && let Some(name) = cache.service_selection.primary().cloned()
        && let Some(svc) = cache.services.iter().find(|s| s.name.as_str() == name)
    {
        match act {
            ServiceRowAction::CopyName => {
                ui.ctx().copy_text(svc.name.to_string());
                *status_out = format!("Copied service name {}", svc.name);
            }
            ServiceRowAction::CopyPath => {
                ui.ctx().copy_text(svc.binary_path.to_string());
                *status_out = format!("Copied binary path of {}", svc.name);
            }
            ServiceRowAction::Reveal => {
                reveal_path_in_file_manager(Path::new(svc.binary_path.as_str()));
                *status_out = format!("Revealed binary of {}", svc.name);
            }
        }
    }
}

/// Read-only actions for the Services selection toolbar and context menu.
/// Services stay read-only (plan decision 8): no start, stop or restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceRowAction {
    CopyName,
    CopyPath,
    Reveal,
}

impl ServiceRowAction {
    pub const ALL: [Self; 3] = [Self::CopyName, Self::CopyPath, Self::Reveal];

    pub fn label(self) -> &'static str {
        match self {
            Self::CopyName => "Copy Name",
            Self::CopyPath => "Copy Binary Path",
            Self::Reveal => "Reveal Binary",
        }
    }
}
