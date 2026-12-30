#![forbid(unsafe_code)]

use crate::theme::spacing::{SPACE_MD, SPACE_SM};
use crate::views::platform_cache::{PlatformDataCache, StartupFilterMode};
use crate::widgets::banners::open_macos_privacy_pane;
use crate::widgets::cards::{hig_card, hig_gray, hig_green, hig_status_pill, hig_view_header};
use egui::{Color32, FontId, RichText};
use nexus_collectors_macos::system_ops::set_startup_item_enabled;
use nexus_core::{HostPlatform, StartupItem, StartupItemType};

pub(crate) fn startup_scope_label(item: &StartupItem) -> &'static str {
    let plat = HostPlatform::current();
    match item.item_type {
        StartupItemType::LaunchAgent if plat.is_macos() => {
            if item.user_writable {
                "User LaunchAgent"
            } else {
                "Global LaunchAgent"
            }
        }
        StartupItemType::LaunchDaemon if plat.is_macos() => "System LaunchDaemon",
        other => other.as_str_for(plat),
    }
}

pub fn draw_startup_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    status_out: &mut String,
    accent: Color32,
) {
    if cache.startup_items.is_empty() {
        cache.refresh_startup_items();
    }
    let plat = HostPlatform::current();
    hig_view_header(
        ui,
        "Login Items & Startup Agents",
        match plat {
            HostPlatform::MacOs => {
                "Review LaunchAgents and LaunchDaemons configured to run automatically at login or system boot."
            }
            HostPlatform::Windows => {
                "Review Registry Run keys and Startup Folder tasks configured to launch automatically at user sign-in."
            }
            HostPlatform::Linux => {
                "Review XDG Autostart entries and user units configured to run automatically at login."
            }
        },
        accent,
    );

    let total = cache.startup_items.len();
    let enabled = cache.startup_items.iter().filter(|i| i.is_enabled).count();
    let user_writable = cache
        .startup_items
        .iter()
        .filter(|i| i.user_writable)
        .count();

    let query = cache.startup_filter.trim().to_ascii_lowercase();
    let mut toggle_req: Option<(StartupItem, bool)> = None;

    let filtered_indices: Vec<usize> = cache
        .startup_items
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            let matches_query = query.is_empty()
                || i.name.to_ascii_lowercase().contains(&query)
                || i.command.to_ascii_lowercase().contains(&query);
            let matches_mode = match cache.startup_filter_mode {
                StartupFilterMode::All => true,
                StartupFilterMode::Enabled => i.is_enabled,
                StartupFilterMode::UserManageable => i.user_writable,
            };
            matches_query && matches_mode
        })
        .map(|(idx, _)| idx)
        .take(80)
        .collect();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.startup_filter)
                    .hint_text("Filter by label or executable command...")
                    .desired_width(220.0),
            );
            ui.separator();
            for (mode, label) in [
                (StartupFilterMode::All, format!("All ({total})")),
                (StartupFilterMode::Enabled, format!("Enabled ({enabled})")),
                (
                    StartupFilterMode::UserManageable,
                    format!("User-Manageable ({user_writable})"),
                ),
            ] {
                if ui
                    .selectable_label(cache.startup_filter_mode == mode, label)
                    .clicked()
                {
                    cache.startup_filter_mode = mode;
                }
            }
            ui.separator();
            if ui
                .button(if plat.is_macos() {
                    "Rescan Plists"
                } else {
                    "Rescan Startup Items"
                })
                .clicked()
            {
                cache.refresh_startup_items();
            }
            if plat.is_macos()
                && ui
                    .small_button("Login Items...")
                    .on_hover_text(
                        "Open macOS System Settings › General › Login Items & Extensions to manage system-wide background items",
                    )
                    .clicked()
            {
                open_macos_privacy_pane(
                    "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                hig_status_pill(
                    ui,
                    &format!("{} shown", filtered_indices.len()),
                    if filtered_indices.is_empty() {
                        hig_gray(ui)
                    } else {
                        accent
                    },
                );
            });
        });
        ui.add_space(SPACE_SM);

        if filtered_indices.is_empty() {
            ui.label(
                RichText::new("No startup items match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("startup_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_MD).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("startup_grid")
                        .num_columns(6)
                        .striped(true)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Label").strong());
                            ui.label(RichText::new("Scope").strong());
                            ui.label(RichText::new("Status").strong());
                            ui.label(RichText::new("Executable / Command").strong());
                            ui.label(
                                RichText::new(if plat.is_macos() {
                                    "Plist Location"
                                } else {
                                    "Config Location"
                                })
                                .strong(),
                            );
                            ui.label(RichText::new("Action").strong());
                            ui.end_row();

                            for idx in filtered_indices {
                                let Some(item) = cache.startup_items.get(idx) else {
                                    continue;
                                };
                                ui.add(egui::Label::new(item.name.as_str()).truncate());
                                ui.label(
                                    RichText::new(startup_scope_label(item))
                                        .color(ui.visuals().weak_text_color()),
                                );
                                if item.is_enabled {
                                    hig_status_pill(ui, "Enabled", hig_green(ui));
                                } else {
                                    hig_status_pill(ui, "Disabled", hig_gray(ui));
                                }
                                ui.add_sized(
                                    [210.0, 18.0],
                                    egui::Label::new(item.command.as_str()).truncate(),
                                )
                                .on_hover_text(item.command.as_str());
                                ui.add_sized(
                                    [170.0, 18.0],
                                    egui::Label::new(
                                        RichText::new(item.location.as_str())
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(item.location.as_str());
                                if item.user_writable {
                                    let (label, tip) = if item.is_enabled {
                                        (
                                            "Disable (Dry)",
                                            "Simulate disabling this user LaunchAgent without modifying your plist.",
                                        )
                                    } else {
                                        (
                                            "Enable (Dry)",
                                            "Simulate enabling this user LaunchAgent without modifying your plist.",
                                        )
                                    };
                                    if ui.small_button(label).on_hover_text(tip).clicked() {
                                        toggle_req = Some((item.clone(), !item.is_enabled));
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("System Read-Only")
                                            .font(FontId::proportional(11.5))
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .on_hover_text(
                                        "Owned by macOS or root in /Library or /System/Library.",
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    });

    if let Some((item, en)) = toggle_req {
        let res = set_startup_item_enabled(&item, en, true);
        *status_out = format!("Startup toggle ({} to {en}): {res:?}", item.name);
    }
}
