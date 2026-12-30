#![forbid(unsafe_code)]

use crate::theme::spacing::{SPACE_MD, SPACE_SM};
use crate::views::platform_cache::{PlatformDataCache, UsersFilterMode};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_gray, hig_green, hig_status_pill, hig_view_header,
};
use egui::{Color32, RichText};
use nexus_core::{HostPlatform, UserSessionEntry};

pub fn draw_users_view(ui: &mut egui::Ui, cache: &mut PlatformDataCache, accent: Color32) {
    if cache.users.is_empty() {
        cache.refresh_users();
    }
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "User Sessions & Login Seats",
        match plat {
            HostPlatform::MacOs => {
                "Inspect active macOS console, graphical desktop, and terminal or SSH login sessions."
            }
            HostPlatform::Windows => {
                "Inspect active Windows desktop console and remote login sessions."
            }
            HostPlatform::Linux => {
                "Inspect active Linux console, graphical seat, and terminal or SSH login sessions."
            }
        },
        accent,
    );

    let total_sessions = cache.users.len();
    let console_count = cache.users.iter().filter(|u| u.tty == "console").count();
    let terminal_ssh_count = total_sessions.saturating_sub(console_count);
    let shown_count = cache
        .users
        .iter()
        .filter(|u| match cache.users_filter_mode {
            UsersFilterMode::All => true,
            UsersFilterMode::Console => u.tty == "console",
            UsersFilterMode::TerminalSsh => u.tty != "console",
        })
        .count();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (UsersFilterMode::All, format!("All ({total_sessions})")),
                (
                    UsersFilterMode::Console,
                    format!("Console ({console_count})"),
                ),
                (
                    UsersFilterMode::TerminalSsh,
                    format!("Terminal / SSH ({terminal_ssh_count})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.users_filter_mode == mode, label)
                    .clicked()
                {
                    cache.users_filter_mode = mode;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    cache.refresh_users();
                }
                hig_status_pill(
                    ui,
                    &format!("{shown_count} shown"),
                    if shown_count == 0 {
                        hig_gray(ui)
                    } else {
                        accent
                    },
                );
            });
        });
        ui.add_space(SPACE_SM);
        let filtered_users: Vec<&UserSessionEntry> = cache
            .users
            .iter()
            .filter(|u| match cache.users_filter_mode {
                UsersFilterMode::All => true,
                UsersFilterMode::Console => u.tty == "console",
                UsersFilterMode::TerminalSsh => u.tty != "console",
            })
            .collect();
        if filtered_users.is_empty() {
            ui.label(
                RichText::new("No active login sessions match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("users_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_MD).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("users_grid")
                        .num_columns(5)
                        .striped(true)
                        .spacing([18.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("User").strong());
                            ui.label(RichText::new("TTY / Seat").strong());
                            ui.label(RichText::new("Host").strong());
                            ui.label(RichText::new("Login Time").strong());
                            ui.label(RichText::new("Status").strong());
                            ui.end_row();
                            for u in filtered_users {
                                ui.label(RichText::new(u.username.as_str()).strong());
                                ui.label(u.tty.as_str());
                                ui.label(if u.host.is_empty() {
                                    "local"
                                } else {
                                    u.host.as_str()
                                });
                                ui.label(u.login_time.as_str());
                                let (badge_txt, badge_col) = if u.tty == "console" {
                                    ("Console", hig_blue(ui))
                                } else if !u.host.is_empty() && u.host != "local" && u.host != "-" {
                                    ("Remote / SSH", hig_amber(ui))
                                } else {
                                    (u.state.as_str(), hig_green(ui))
                                };
                                hig_status_pill(ui, badge_txt, badge_col);
                                ui.end_row();
                            }
                        });
                });
        }
    });
}
