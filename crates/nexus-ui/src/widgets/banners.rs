#![forbid(unsafe_code)]

use crate::theme::spacing::TEXT_BODY;
use crate::widgets::cards::{hig_blue, hig_card, hig_green, hig_status_pill};
use egui::{Color32, CornerRadius, FontId, RichText, Stroke, Vec2};
use nexus_core::{HostPlatform, SystemSnapshot};
use std::path::Path;
use std::time::Duration;

/// Configuration for [`draw_slim_permission_banner`].
pub struct SlimBannerSpec<'a> {
    pub id_salt: &'a str,
    pub badge: &'a str,
    pub badge_color: Color32,
    pub message: &'a str,
    pub action_label: Option<&'a str>,
    pub copy_cmd: Option<&'a str>,
    pub accent: Color32,
}

/// Slim, dismissible 1-line permission or privilege banner shown only when access is missing.
/// Returns `true` if the action button was clicked.
pub fn draw_slim_permission_banner(
    ui: &mut egui::Ui,
    spec: SlimBannerSpec<'_>,
    dismissed: &mut bool,
) -> bool {
    if *dismissed {
        return false;
    }
    let SlimBannerSpec {
        id_salt,
        badge,
        badge_color,
        message,
        action_label,
        copy_cmd,
        accent,
    } = spec;
    let mut action_clicked = false;
    let frame_bg = if ui.visuals().dark_mode {
        Color32::from_rgba_unmultiplied(badge_color.r(), badge_color.g(), badge_color.b(), 18)
    } else {
        Color32::from_rgba_unmultiplied(badge_color.r(), badge_color.g(), badge_color.b(), 14)
    };
    let frame_stroke = Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(badge_color.r(), badge_color.g(), badge_color.b(), 80),
    );
    egui::Frame::new()
        .fill(frame_bg)
        .stroke(frame_stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                hig_status_pill(ui, badge, badge_color);
                ui.add(
                    egui::Label::new(
                        RichText::new(message)
                            .font(FontId::proportional(TEXT_BODY))
                            .color(ui.visuals().text_color()),
                    )
                    .truncate(),
                );
                if let Some(cmd) = copy_cmd {
                    let copy_id = ui.make_persistent_id(("slim_banner_copy", id_salt, cmd));
                    let now = ui.input(|i| i.time);
                    let copied = ui
                        .ctx()
                        .data(|d| d.get_temp::<f64>(copy_id))
                        .is_some_and(|t| (now - t) >= 0.0 && (now - t) < 1.5);
                    if copied {
                        ui.ctx().request_repaint_after(Duration::from_millis(250));
                    }
                    if ui
                        .small_button(
                            RichText::new(if copied { "Copied" } else { cmd })
                                .monospace()
                                .color(accent),
                        )
                        .on_hover_text(format!("Copy {cmd} to clipboard"))
                        .clicked()
                    {
                        ui.ctx().copy_text(cmd.to_string());
                        ui.ctx().data_mut(|d| d.insert_temp(copy_id, now));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        *dismissed = true;
                    }
                    if let Some(lbl) = action_label
                        && ui.small_button(RichText::new(lbl).strong()).clicked()
                    {
                        action_clicked = true;
                    }
                });
            });
        });
    action_clicked
}

/// Opens a system settings or privacy pane deep link on macOS, Linux, or Windows.
pub fn open_macos_privacy_pane(pane_url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(pane_url)
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(pane_url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", pane_url])
            .creation_flags(0x0800_0000)
            .spawn();
    }
}

/// Reveals the running application bundle or binary in Finder / File Explorer / file manager.
pub fn reveal_app_in_finder() {
    if let Ok(exe) = std::env::current_exe() {
        #[cfg(target_os = "macos")]
        {
            let target = exe
                .ancestors()
                .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
                .unwrap_or(exe.as_path());
            let _ = std::process::Command::new("/usr/bin/open")
                .args(["-R", &target.to_string_lossy()])
                .spawn();
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(parent) = exe.parent() {
                let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
            }
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", exe.display()))
                .creation_flags(0x0800_0000)
                .spawn();
        }
    }
}

/// Renders an inset monospace terminal command snippet with a 1-click `"Copy"` button and 2-second `"Copied!"` feedback.
pub fn draw_hig_command_box(ui: &mut egui::Ui, command: &str, id_salt: &str) {
    let copy_id = ui.make_persistent_id(("nexus_hig_cmd_copy", id_salt, command));
    let now = ui.input(|i| i.time);
    let copied_recently = ui
        .ctx()
        .data(|d| d.get_temp::<f64>(copy_id))
        .is_some_and(|t| (now - t) >= 0.0 && (now - t) < 2.0);
    if copied_recently {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    let dark = ui.visuals().dark_mode;
    let box_bg = if dark {
        Color32::from_rgb(9, 13, 20)
    } else {
        Color32::from_rgb(238, 242, 248)
    };
    let box_border = if dark {
        Color32::from_rgba_unmultiplied(88, 166, 255, 96)
    } else {
        Color32::from_rgba_unmultiplied(0, 102, 214, 96)
    };
    let cmd_color = if dark {
        Color32::from_rgb(147, 197, 253)
    } else {
        Color32::from_rgb(15, 23, 42)
    };

    egui::Frame::new()
        .fill(box_bg)
        .stroke(Stroke::new(1.0, box_border))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("$")
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(hig_blue(ui)),
                );
                ui.label(
                    RichText::new(command)
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(cmd_color),
                );
                ui.add_space(6.0);
                let (btn_txt, btn_col) = if copied_recently {
                    ("Copied!", hig_green(ui))
                } else {
                    ("Copy", ui.visuals().strong_text_color())
                };
                let btn = egui::Button::new(
                    RichText::new(btn_txt)
                        .font(FontId::proportional(12.0))
                        .strong()
                        .color(btn_col),
                )
                .min_size(Vec2::new(64.0, 22.0));
                if ui
                    .add(btn)
                    .on_hover_text(format!("Copy {command} to clipboard"))
                    .clicked()
                {
                    ui.ctx().copy_text(command.to_string());
                    ui.ctx().data_mut(|d| d.insert_temp(copy_id, now));
                }
            });
        });
}

fn draw_numbered_step_row(ui: &mut egui::Ui, step_num: usize, step_text: &str) {
    ui.horizontal_top(|ui| {
        ui.label(
            RichText::new(format!("{step_num}."))
                .font(FontId::proportional(13.0))
                .strong()
                .color(hig_blue(ui)),
        );
        let mut job = egui::text::LayoutJob::default();
        let strong_fmt = egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: ui.visuals().strong_text_color(),
            ..Default::default()
        };
        let body_fmt = egui::TextFormat {
            font_id: FontId::proportional(13.0),
            color: ui.visuals().text_color(),
            ..Default::default()
        };
        if let Some((first_word, rest)) = step_text.split_once(' ') {
            job.append(first_word, 0.0, strong_fmt);
            job.append(&format!(" {rest}"), 0.0, body_fmt);
        } else {
            job.append(step_text, 0.0, body_fmt);
        }
        ui.add(egui::Label::new(job).wrap());
    });
}

pub struct HigGuidanceCard<'a> {
    pub badge_text: &'a str,
    pub badge_color: Color32,
    pub headline: &'a str,
    pub summary: &'a str,
    pub steps: &'a [&'a str],
    pub command_snippet: Option<&'a str>,
    pub primary_button: Option<(&'a str, &'a str)>,
    pub show_reveal_app_button: bool,
    pub extra_action_button: Option<&'a str>,
}

impl<'a> HigGuidanceCard<'a> {
    pub fn draw(&self, ui: &mut egui::Ui) -> bool {
        let mut extra_clicked = false;
        hig_card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                hig_status_pill(ui, self.badge_text, self.badge_color);
                ui.label(
                    RichText::new(self.headline)
                        .font(FontId::proportional(15.0))
                        .strong()
                        .color(ui.visuals().strong_text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(extra_lbl) = self.extra_action_button
                        && ui
                            .button(
                                RichText::new(extra_lbl)
                                    .font(FontId::proportional(12.5))
                                    .strong(),
                            )
                            .clicked()
                    {
                        extra_clicked = true;
                    }
                    if self.show_reveal_app_button
                        && ui
                            .button(
                                RichText::new(
                                    HostPlatform::current().reveal_in_file_manager_label(),
                                )
                                .font(FontId::proportional(12.5))
                                .strong(),
                            )
                            .on_hover_text("Show Nexus System Monitor in your file manager")
                            .clicked()
                    {
                        reveal_app_in_finder();
                    }
                    if let Some((btn_label, pane_url)) = self.primary_button
                        && ui
                            .button(
                                RichText::new(btn_label)
                                    .font(FontId::proportional(12.5))
                                    .strong(),
                            )
                            .on_hover_text(format!("Open macOS System Settings ({pane_url})"))
                            .clicked()
                    {
                        open_macos_privacy_pane(pane_url);
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(self.summary)
                    .font(FontId::proportional(13.0))
                    .color(ui.visuals().text_color()),
            );
            if !self.steps.is_empty() {
                ui.add_space(6.0);
                for (idx, step) in self.steps.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(2.0);
                    }
                    draw_numbered_step_row(ui, idx + 1, step);
                }
            }
            if let Some(cmd) = self.command_snippet {
                ui.add_space(6.0);
                draw_hig_command_box(ui, cmd, self.headline);
            }
        });
        extra_clicked
    }
}

/// Renders a guided Apple HIG permission & scope notice card with 1-click System Settings action buttons,
/// numbered step instructions, and an optional interactive copyable terminal command box.
#[allow(clippy::too_many_arguments)]
pub fn draw_permission_guidance_card(
    ui: &mut egui::Ui,
    badge_text: &str,
    badge_color: Color32,
    headline: &str,
    summary: &str,
    steps: &[&str],
    command_snippet: Option<&str>,
    primary_button: Option<(&str, &str)>,
    show_reveal_app_button: bool,
    extra_action_button: Option<&str>,
) -> bool {
    HigGuidanceCard {
        badge_text,
        badge_color,
        headline,
        summary,
        steps,
        command_snippet,
        primary_button,
        show_reveal_app_button,
        extra_action_button,
    }
    .draw(ui)
}

/// Maps a snapshot's interned provenance source id into a concise UI badge label.
pub fn provenance_badge_label(
    snap: &SystemSnapshot,
    source: nexus_core::SourceId,
    fallback: &str,
) -> &'static str {
    match snap.source_name(source) {
        "macos.cpu.host_processor_info" | "macos.cpu.sysctl" => "Mach + IOReport",
        "macos.memory.host_statistics64" | "macos.memory.sysctl" => "Mach vm_statistics64",
        "macos.disk.ioblockstoragedriver" | "macos.disk.statfs" => "IOKit BlockStorage",
        "macos.net.sysctl_iflist2" => "sysctl / if_data",
        "macos.gpu.ioaccelerator" => "IOReport GPU",
        "macos.power.ioreport.energy_model" | "macos.power.ioreg.power_telemetry" => {
            "IOReport Energy"
        }
        "macos.thermal.applesmc" => "AppleSMC",
        "macos.thermal.iopm" | "macos.thermal.darwin_notify" => "AppleSMC / IOPM",
        "windows.win32.system_times" => "Win32 GetSystemTimes",
        "windows.win32.global_memory_status" => "Win32 GlobalMemoryStatusEx",
        "windows.ioctl.disk_performance" | "windows.win32.disk_free_space" => {
            "Win32 IOCTL_DISK_PERFORMANCE"
        }
        "windows.iphlpapi.if_table2" => "Win32 GetIfTable2",
        "windows.nvml.gpu" => "NVML",
        "windows.d3dkmt.gpu" => "D3DKMT",
        "windows.win32.power_information" => "Win32 PowerInfo",
        "windows.wmi.thermal" => "WMI Thermal",
        "linux.proc.stat" | "linux.sysfs.cpufreq" => "procfs / cpufreq",
        "linux.proc.meminfo" | "linux.proc.pressure_memory" => "procfs / meminfo",
        "linux.proc.diskstats" | "linux.disk.statvfs" => "procfs / diskstats",
        "linux.proc.net_dev" => "procfs / net_dev",
        "linux.sysfs.drm" | "linux.nvidia-smi" => "DRM / NVML",
        "linux.sysfs.hwmon" | "linux.sysfs.thermal" => "sysfs hwmon",
        "linux.sysfs.power_supply" => "sysfs power_supply",
        _ => match fallback {
            "Mach + IOReport" => "Mach + IOReport",
            "Mach vm_statistics64" => "Mach vm_statistics64",
            "IOKit BlockStorage" => "IOKit BlockStorage",
            "sysctl / if_data" => "sysctl / if_data",
            "IOReport GPU" => "IOReport GPU",
            "IOReport ANE" => "IOReport ANE",
            "IOReport Energy" => "IOReport Energy",
            "AppleSMC" => "AppleSMC",
            _ => "System Collector",
        },
    }
}

/// Reveals a file in Finder / File Explorer / the file manager.
pub fn reveal_path_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("/usr/bin/open")
            .args(["-R", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let target = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .creation_flags(0x0800_0000)
            .spawn();
    }
}
