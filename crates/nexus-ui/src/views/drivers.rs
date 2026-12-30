#![forbid(unsafe_code)]

use crate::theme::spacing::{SPACE_MD, SPACE_SM, SPACE_XS};
use crate::views::platform_cache::{DriversFilterMode, PlatformDataCache};
use crate::widgets::banners::{
    SlimBannerSpec, draw_slim_permission_banner, open_macos_privacy_pane,
};
use crate::widgets::cards::{
    hig_amber, hig_blue, hig_card, hig_gray, hig_green, hig_status_pill, hig_view_header,
};
use crate::widgets::format::format_bytes;
use egui::{Color32, RichText};
use nexus_collectors_macos::system_ops::driver_unload_refusal;
use nexus_core::{DriverKind, DriverScope, DriverState, HostPlatform};

pub fn draw_drivers_view(ui: &mut egui::Ui, cache: &mut PlatformDataCache, accent: Color32) {
    cache.poll_async_workers();
    if cache.drivers.is_empty() && !cache.drivers_loading {
        cache.trigger_drivers_refresh();
    }
    let plat = HostPlatform::current();

    hig_view_header(
        ui,
        match plat {
            HostPlatform::MacOs => "Kernel & DriverKit Extensions",
            HostPlatform::Windows => "Kernel Drivers & System Modules",
            HostPlatform::Linux => "Loaded Kernel Modules",
        },
        match plat {
            HostPlatform::MacOs => {
                "Inspect loaded macOS kernel extensions (.kext) and user-space DriverKit system extensions (.dext)."
            }
            HostPlatform::Windows => {
                "Inspect installed Windows kernel drivers (.sys) and system driver packages."
            }
            HostPlatform::Linux => {
                "Inspect loaded Linux kernel modules (/proc/modules and /sys/module)."
            }
        },
        accent,
    );

    let total_ext = cache.drivers.len();
    let system_count = cache
        .drivers
        .iter()
        .filter(|d| d.scope == DriverScope::AppleSystem)
        .count();
    let third_party_or_dext = cache
        .drivers
        .iter()
        .filter(|d| d.scope == DriverScope::ThirdParty || d.kind == DriverKind::SystemExtension)
        .count();

    if !cache.driver_refusal_status.is_empty() {
        if draw_slim_permission_banner(
            ui,
            SlimBannerSpec {
                id_salt: "drivers_refusal",
                badge: if plat.is_macos() {
                    "SIP / DriverKit"
                } else {
                    "Driver Policy"
                },
                badge_color: hig_amber(ui),
                message: &cache.driver_refusal_status,
                action_label: if plat.is_macos() {
                    Some("Open Login Items")
                } else {
                    None
                },
                copy_cmd: None,
                accent,
            },
            &mut cache.banner_dismissed_drivers,
        ) {
            open_macos_privacy_pane(
                "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
            );
        }
        if !cache.banner_dismissed_drivers {
            ui.add_space(SPACE_XS);
        }
    }

    let q = cache.drivers_filter.trim().to_ascii_lowercase();
    let mut check_refusal_idx: Option<usize> = None;
    let filtered_indices: Vec<usize> = cache
        .drivers
        .iter()
        .enumerate()
        .filter(|(_, d)| {
            let matches_q = q.is_empty()
                || d.name.to_ascii_lowercase().contains(&q)
                || d.state.as_str().to_ascii_lowercase().contains(&q);
            let matches_mode = match cache.drivers_filter_mode {
                DriversFilterMode::All => true,
                DriversFilterMode::System => d.scope == DriverScope::AppleSystem,
                DriversFilterMode::ThirdParty => {
                    d.scope == DriverScope::ThirdParty || d.kind == DriverKind::SystemExtension
                }
            };
            matches_q && matches_mode
        })
        .map(|(idx, _)| idx)
        .take(200)
        .collect();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Search:").strong());
            ui.add(
                egui::TextEdit::singleline(&mut cache.drivers_filter)
                    .hint_text("Bundle ID or driver state...")
                    .desired_width(210.0),
            );
            ui.separator();
            for (mode, label) in [
                (DriversFilterMode::All, format!("All ({total_ext})")),
                (
                    DriversFilterMode::System,
                    if plat.is_macos() {
                        format!("SIP / Apple ({system_count})")
                    } else {
                        format!("System ({system_count})")
                    },
                ),
                (
                    DriversFilterMode::ThirdParty,
                    if plat.is_macos() {
                        format!("Third-Party / DriverKit ({third_party_or_dext})")
                    } else {
                        format!("Third-Party ({third_party_or_dext})")
                    },
                ),
            ] {
                if ui
                    .selectable_label(cache.drivers_filter_mode == mode, label)
                    .clicked()
                {
                    cache.drivers_filter_mode = mode;
                }
            }
            ui.separator();
            if ui.button("Refresh").clicked() {
                cache.trigger_drivers_refresh();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if cache.drivers_loading {
                    hig_status_pill(ui, "Scanning...", hig_blue(ui));
                } else {
                    hig_status_pill(
                        ui,
                        &format!("{} of {} drivers", filtered_indices.len(), total_ext),
                        if filtered_indices.is_empty() {
                            hig_gray(ui)
                        } else {
                            accent
                        },
                    );
                }
            });
        });
        ui.add_space(SPACE_SM);

        if cache.drivers.is_empty() && cache.drivers_loading {
            ui.label(
                RichText::new("Scanning loaded kernel extensions and drivers...")
                    .color(ui.visuals().weak_text_color()),
            );
        } else if filtered_indices.is_empty() {
            ui.label(
                RichText::new("No drivers match the current filter.")
                    .color(ui.visuals().weak_text_color()),
            );
        } else {
            egui::ScrollArea::both()
                .id_salt("drivers_scroll")
                .auto_shrink([false, false])
                .max_height((ui.available_height() - SPACE_MD).max(200.0))
                .show(ui, |ui| {
                    egui::Grid::new("drivers_grid")
                        .num_columns(7)
                        .striped(true)
                        .spacing([12.0, 5.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Classification").strong());
                            ui.label(RichText::new("Protection / State").strong());
                            ui.label(RichText::new("Bundle / Driver ID").strong());
                            ui.label(RichText::new("Version").strong());
                            ui.label(RichText::new("Deps").strong());
                            ui.label(RichText::new("Size / Location").strong());
                            ui.label(RichText::new("Unload Check").strong());
                            ui.end_row();
                            for idx in filtered_indices {
                                let d = &cache.drivers[idx];
                                let (origin_label, origin_col) = match (d.scope, d.kind, plat) {
                                    (
                                        DriverScope::AppleSystem,
                                        DriverKind::KernelExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Apple System Kext", hig_blue(ui)),
                                    (
                                        DriverScope::AppleSystem,
                                        DriverKind::SystemExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Apple DriverKit", hig_blue(ui)),
                                    (
                                        DriverScope::ThirdParty,
                                        DriverKind::SystemExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Third-Party DriverKit", hig_amber(ui)),
                                    (
                                        DriverScope::ThirdParty,
                                        DriverKind::KernelExtension,
                                        HostPlatform::MacOs,
                                    ) => ("Third-Party Kext", hig_amber(ui)),
                                    (_, _, HostPlatform::Windows) => {
                                        ("Windows Kernel Driver (.sys)", hig_blue(ui))
                                    }
                                    (_, _, HostPlatform::Linux) => {
                                        ("Linux Kernel Module", hig_blue(ui))
                                    }
                                };
                                hig_status_pill(ui, origin_label, origin_col);

                                let (state_label, state_col) = if d.scope == DriverScope::AppleSystem
                                {
                                    (
                                        if plat.is_macos() {
                                            "SIP Protected"
                                        } else {
                                            "OS Protected"
                                        },
                                        hig_blue(ui),
                                    )
                                } else if d.state == DriverState::Loaded
                                    || d.state == DriverState::ActivatedEnabled
                                {
                                    (d.state.as_str(), hig_green(ui))
                                } else {
                                    (d.state.as_str(), hig_gray(ui))
                                };
                                hig_status_pill(ui, state_label, state_col);

                                ui.add_sized(
                                    [220.0, 20.0],
                                    egui::Label::new(d.name.as_str()).truncate(),
                                )
                                .on_hover_text(d.name.as_str());
                                ui.label(d.version.as_str());
                                ui.label(if d.dependencies.is_empty() {
                                    "-".to_string()
                                } else {
                                    format!("{}", d.dependencies.len())
                                });
                                let loc_str = if d.kind == DriverKind::KernelExtension && d.loaded {
                                    format!("{} ({})", format_bytes(d.size_bytes), d.address)
                                } else {
                                    d.bundle_path
                                        .as_deref()
                                        .unwrap_or(d.address.as_str())
                                        .to_string()
                                };
                                ui.add_sized([180.0, 20.0], egui::Label::new(&loc_str).truncate())
                                    .on_hover_text(loc_str);
                                if ui
                                    .small_button("Inspect Unload")
                                    .on_hover_text("Explain whether SIP, DriverKit ownership, or dependency links block unloading.")
                                    .clicked()
                                {
                                    check_refusal_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });
                });
        }
    });

    if let Some(idx) = check_refusal_idx
        && let Some(d) = cache.drivers.get(idx)
    {
        cache.banner_dismissed_drivers = false;
        cache.driver_refusal_status = driver_unload_refusal(d).unwrap_or_else(|| {
            format!(
                "Eligible for privileged kextunload -b {} (third-party loaded kext with 0 dependencies).",
                d.name
            )
        });
    }
}
