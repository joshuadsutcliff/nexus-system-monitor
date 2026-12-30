#![forbid(unsafe_code)]

use crate::shell::ChromeAction;
use crate::shell::popout::popout_skin_short_label;
use crate::theme::spacing::SPACE_XS;
use crate::widgets::cards::{hig_amber, hig_blue, hig_green, hig_purple, hig_status_pill};
use compact_str::CompactString;
use egui::Color32;
use nexus_automation::{MemoryReclaimService, ProcessRule, RulesEngine, now_unix_ms};
use nexus_core::{DisplayMode, PopoutMode, SystemSnapshot, VfdTextColor};

/// Display, VFD, refresh rate and Gaming Mode card of the Popout & Display category.
/// Returns (prefs dirty, deferred actions).
pub(crate) fn draw_display_cadence_card(
    ui: &mut egui::Ui,
    theme: &mut crate::theme::ThemeEngine,
    last_tint_mode: &mut DisplayMode,
    rate_ms: u64,
    gaming_active: bool,
    accent: Color32,
) -> (bool, Vec<ChromeAction>) {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, draw_hairline, settings_group_card,
        settings_group_header, settings_item_row,
    };

    let mut dirty = false;
    let mut actions = Vec::new();
    let ctx = ui.ctx().clone();
    let mut reset = false;

    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Popout,
            "Display & Telemetry Cadence",
            "Configure display tint, VFD phosphor color, telemetry refresh cadence, and Gaming Mode.",
            accent,
            |ui| reset = crate::settings_views::card_reset_button(ui, accent),
        );
        let is_tint = !matches!(theme.display_mode, DisplayMode::Color | DisplayMode::Mono);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.display_mode");
        settings_item_row(
            ui,
            Some(SettingsIcon::Appearance),
            "Display Mode",
            Some("Use full-color palette, monochrome, or phosphor tint."),
            hl,
            scr,
            accent,
            |ui| {
                if ui
                    .selectable_label(theme.display_mode == DisplayMode::Color, "Color")
                    .on_hover_text("Use full-color Crystal Glass theme palette")
                    .clicked()
                {
                    theme.display_mode = DisplayMode::Color;
                    dirty = true;
                }
                if ui
                    .selectable_label(theme.display_mode == DisplayMode::Mono, "Mono")
                    .on_hover_text("Desaturate display to neutral monochrome")
                    .clicked()
                {
                    theme.display_mode = DisplayMode::Mono;
                    dirty = true;
                }
                if ui
                    .selectable_label(is_tint, "Tint")
                    .on_hover_text("Apply phosphor monochrome color tint")
                    .clicked()
                {
                    theme.display_mode = *last_tint_mode;
                    dirty = true;
                }
                if is_tint {
                    egui::ComboBox::from_id_salt("settings_tint_picker")
                        .selected_text(theme.display_mode.title())
                        .show_ui(ui, |ui| {
                            for tint in [
                                DisplayMode::Green,
                                DisplayMode::Amber,
                                DisplayMode::Blue,
                                DisplayMode::Red,
                                DisplayMode::Purple,
                            ] {
                                if ui
                                    .selectable_value(&mut theme.display_mode, tint, tint.title())
                                    .changed()
                                {
                                    *last_tint_mode = tint;
                                    dirty = true;
                                }
                            }
                        })
                        .response
                        .on_hover_text("Choose phosphor tint hue");
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.vfd_color");
        settings_item_row(
            ui,
            Some(SettingsIcon::Bloom),
            "VFD Color",
            Some("Set VFD instrument phosphor color."),
            hl,
            scr,
            accent,
            |ui| {
                for (vc, label) in [
                    (VfdTextColor::Automatic, "Auto"),
                    (VfdTextColor::Amber, "Amber"),
                    (VfdTextColor::Green, "Green"),
                    (VfdTextColor::Blue, "Cyan"),
                ] {
                    if ui
                        .selectable_label(theme.vfd_text_color == vc, label)
                        .on_hover_text("Set VFD instrument phosphor color")
                        .clicked()
                    {
                        theme.vfd_text_color = vc;
                        dirty = true;
                    }
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.refresh_rate");
        settings_item_row(
            ui,
            Some(SettingsIcon::Speed),
            "Refresh Rate",
            Some("Telemetry sampling cadence."),
            hl,
            scr,
            accent,
            |ui| {
                for (ms, label, tip) in [
                    (250u64, "4Hz", "Fast telemetry sampling (250 ms)"),
                    (500, "2Hz", "Normal telemetry sampling (500 ms)"),
                    (1000, "1Hz", "Low-overhead telemetry sampling (1000 ms)"),
                    (2000, "0.5Hz", "Eco telemetry sampling (2000 ms)"),
                ] {
                    if ui
                        .selectable_label(rate_ms == ms, label)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        actions.push(ChromeAction::SetRate(ms));
                    }
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.gaming_mode");
        settings_item_row(
            ui,
            Some(SettingsIcon::Speed),
            "Gaming Mode",
            Some("Pause background shaders and throttle background hogs for maximum frame rate."),
            hl,
            scr,
            accent,
            |ui| {
                let label = if gaming_active { "Turn off" } else { "Turn on" };
                if ui
                    .button(label)
                    .on_hover_text(
                        "Gaming Mode: pause background shaders and throttle background hogs for maximum frame rate",
                    )
                    .clicked()
                {
                    actions.push(ChromeAction::ToggleGaming);
                }
            },
        );
    });

    if reset {
        dirty |= crate::settings_views::reset_theme_card("pop.display", theme);
        let default_rate = crate::prefs::UserPreferences::default().update_interval_ms;
        if rate_ms != default_rate {
            actions.push(ChromeAction::SetRate(default_rate));
        }
        ui.ctx().request_repaint();
    }

    (dirty, actions)
}

/// Popout mini-monitor card of the Popout & Display category.
/// Returns (prefs dirty, deferred actions).
pub(crate) fn draw_popout_card(
    ui: &mut egui::Ui,
    theme: &mut crate::theme::ThemeEngine,
    popout_active: bool,
    accent: Color32,
) -> (bool, Vec<ChromeAction>) {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, draw_hairline, settings_group_card,
        settings_group_header, settings_item_row,
    };
    use crate::widgets::kit::{kit_slider, kit_toggle};

    let mut dirty = false;
    let mut actions = Vec::new();
    let (spec, tokens) = crate::widgets::cards::ui_style_of(ui.ctx()).unwrap_or_else(|| {
        let meta = theme.active_preset_metadata();
        (
            theme.ui_style.spec(),
            crate::style::resolve_surface_tokens(
                theme.ui_style,
                &meta,
                theme.display_mode,
                theme.display_saturation,
                crate::style::EnvFlags::default(),
            ),
        )
    });
    let reduced = crate::theme::os_prefers_reduced_motion();
    let ctx = ui.ctx().clone();
    let mut reset = false;

    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Popout,
            "Popout Mini-Monitor",
            "Configure the floating .nexusskin desktop mini-monitor window, skin, opacity, and placement.",
            accent,
            |ui| reset = crate::settings_views::card_reset_button(ui, accent),
        );
        let (hl, scr) = consume_row_highlight(&ctx, "pop.window");
        settings_item_row(
            ui,
            Some(SettingsIcon::Popout),
            "Popout Window",
            Some("Open or close the independent floating .nexusskin mini-monitor."),
            hl,
            scr,
            accent,
            |ui| {
                let toggle_lbl = if popout_active {
                    "Dock Popout (On Desktop)"
                } else {
                    "Launch Popout Window"
                };
                if ui
                    .button(toggle_lbl)
                    .on_hover_text(
                        "Open or close the independent floating .nexusskin desktop mini-monitor window",
                    )
                    .clicked()
                {
                    actions.push(ChromeAction::TogglePopout);
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.skin");
        settings_item_row(
            ui,
            Some(SettingsIcon::Appearance),
            "Popout Skin",
            Some("Choose .nexusskin faceplate style."),
            hl,
            scr,
            accent,
            |ui| {
                let cur_skin_label = popout_skin_short_label(theme.active_skin_id.as_str());
                egui::ComboBox::from_id_salt("settings_popout_skin_combo")
                    .selected_text(cur_skin_label)
                    .show_ui(ui, |ui| {
                        for (skin_id, skin_label) in [
                            ("com.nexus.console", "Console (Default)"),
                            ("com.nexus.traces", "Traces (Graphs)"),
                            ("winamp", "Winamp (Positional)"),
                            ("mediaPlayer", "Media Player"),
                            ("com.nexus.wintaskman", "Win2000 Task Manager"),
                        ] {
                            if ui
                                .selectable_label(
                                    theme.active_skin_id.as_str() == skin_id,
                                    skin_label,
                                )
                                .clicked()
                            {
                                theme.active_skin_id = CompactString::from(skin_id);
                                dirty = true;
                            }
                        }
                    });
            },
        );
        if popout_active {
            draw_hairline(ui);
            settings_item_row(
                ui,
                Some(SettingsIcon::Popout),
                "Window Level",
                Some("Stacking level of the floating mini-monitor window."),
                0.0,
                false,
                accent,
                |ui| {
                    for (pm, lbl) in [
                        (PopoutMode::TopMost, "TopMost"),
                        (PopoutMode::Normal, "Normal"),
                        (PopoutMode::Desktop, "Desktop"),
                    ] {
                        if ui.selectable_label(theme.popout_mode == pm, lbl).clicked() {
                            theme.popout_mode = pm;
                            dirty = true;
                        }
                    }
                },
            );
        }
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.opacity");
        settings_item_row(
            ui,
            Some(SettingsIcon::Sliders),
            "Popout Opacity",
            Some("Transparency of the floating mini-monitor."),
            hl,
            scr,
            accent,
            |ui| {
                if kit_slider(
                    ui,
                    &mut theme.popout_opacity,
                    0.20..=1.0,
                    "",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.hover_opaque");
        settings_item_row(
            ui,
            Some(SettingsIcon::Popout),
            "Full Opacity on Hover",
            Some("Restore 100% opacity when the pointer hovers the mini-monitor."),
            hl,
            scr,
            accent,
            |ui| {
                if kit_toggle(
                    ui,
                    &mut theme.popout_opaque_on_hover,
                    "Full Opacity on Hover",
                    spec,
                    &tokens,
                    reduced,
                )
                .changed()
                {
                    dirty = true;
                }
            },
        );
        draw_hairline(ui);
        let (hl, scr) = consume_row_highlight(&ctx, "pop.reset_pos");
        settings_item_row(
            ui,
            Some(SettingsIcon::Popout),
            "Default Placement",
            Some("Move the floating mini-monitor back to its default screen position."),
            hl,
            scr,
            accent,
            |ui| {
                if ui
                    .button("Reset Popout Position")
                    .on_hover_text(
                        "Move the floating desktop mini-monitor back to its default screen position",
                    )
                    .clicked()
                {
                    actions.push(ChromeAction::ResetPopoutPosition);
                }
            },
        );
    });

    if reset {
        dirty |= crate::settings_views::reset_theme_card("pop.popout", theme);
        ui.ctx().request_repaint();
    }

    (dirty, actions)
}

pub(crate) fn draw_watchdog_rules_card(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    rules_engine: &mut RulesEngine,
    mem_reclaim: &MemoryReclaimService,
    new_rule_pattern: &mut String,
    new_rule_cpu_threshold: &mut f64,
    accent: Color32,
) -> bool {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, draw_hairline, settings_group_card,
        settings_group_header, settings_item_row,
    };
    use crate::widgets::kit::kit_slider;
    let (spec, tokens) = crate::widgets::cards::ui_style_of(ui.ctx()).unwrap_or_else(|| {
        let style = crate::style::UiStyle::default();
        let meta = style.manifest().paired_preset.metadata();
        (
            style.spec(),
            crate::style::resolve_surface_tokens(
                style,
                &meta,
                nexus_core::DisplayMode::Color,
                1.0,
                crate::style::EnvFlags::default(),
            ),
        )
    });
    let reduced = crate::theme::os_prefers_reduced_motion();

    let mut rules_changed = false;
    let ctx = ui.ctx().clone();
    let (hl, scr) = consume_row_highlight(&ctx, "auto.watchdog");
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Shield,
            "Watchdog Rules",
            "Create persistent process patterns that automatically adjust priority or trigger alerts.",
            accent,
            |_| {},
        );
        settings_item_row(
            ui,
            Some(SettingsIcon::Search),
            "Process Pattern",
            Some("Glob pattern matching process names."),
            hl,
            scr,
            accent,
            |ui| {
                let w = (ui.available_width() - 8.0).clamp(120.0, 220.0);
                ui.add(
                    egui::TextEdit::singleline(new_rule_pattern)
                        .hint_text("e.g. mdworker, node, python")
                        .desired_width(w),
                );
            },
        );
        draw_hairline(ui);
        settings_item_row(
            ui,
            Some(SettingsIcon::Sliders),
            "CPU % Threshold",
            Some("Trigger rule when matching process exceeds this CPU share."),
            0.0,
            false,
            accent,
            |ui| {
                kit_slider(
                    ui,
                    new_rule_cpu_threshold,
                    0.5..=95.0,
                    "%",
                    spec,
                    &tokens,
                    reduced,
                );
            },
        );
        draw_hairline(ui);
        settings_item_row(
            ui,
            Some(SettingsIcon::Shield),
            "Save Watchdog Rule",
            Some("Persist pattern into automation rules."),
            0.0,
            false,
            accent,
            |ui| {
                let can_add = !new_rule_pattern.trim().is_empty();
                if ui
                    .add_enabled(can_add, egui::Button::new("Add Rule & Persist"))
                    .clicked()
                {
                    let id = format!("rule.{}", rules_engine.rules.len() + 1);
                    rules_engine.add_rule(ProcessRule {
                        id: CompactString::from(id),
                        process_pattern: CompactString::from(new_rule_pattern.trim()),
                        cpu_percent_threshold: Some(*new_rule_cpu_threshold),
                        target_priority: Some(10),
                        ..Default::default()
                    });
                    rules_changed = true;
                }
            },
        );
        ui.add_space(SPACE_XS);
        let events = rules_engine.evaluate_snapshot(snapshot, now_unix_ms());
        let reclaim_candidates = mem_reclaim.candidates(snapshot, 5);
        ui.horizontal_wrapped(|ui| {
            hig_status_pill(
                ui,
                &format!("Persisted Rules: {}", rules_engine.rules.len()),
                hig_blue(ui),
            );
            hig_status_pill(
                ui,
                &format!("Active Triggers: {}", events.len()),
                if events.is_empty() {
                    hig_green(ui)
                } else {
                    hig_amber(ui)
                },
            );
            hig_status_pill(
                ui,
                &format!("Memory Reclaim Candidates: {}", reclaim_candidates.len()),
                hig_purple(ui),
            );
        });
        if !events.is_empty() {
            ui.add_space(SPACE_XS);
            for ev in events.iter().take(8) {
                let target = ev
                    .target_priority
                    .map_or_else(|| "alert".to_string(), |n| format!("nice {n:+}"));
                ui.label(format!(
                    "• [{}] {} (PID {}) -> {}",
                    ev.rule_id, ev.process_name, ev.process_key.pid, target,
                ));
            }
        }
    });
    rules_changed
}

pub(crate) fn draw_confirmations_card(ui: &mut egui::Ui, skips_set: bool, accent: Color32) -> bool {
    use crate::liquid::{
        SettingsIcon, consume_row_highlight, settings_group_card, settings_group_header,
        settings_item_row,
    };

    let mut reset_clicked = false;
    let ctx = ui.ctx().clone();
    let (hl, scr) = consume_row_highlight(&ctx, "auto.confirmations");
    settings_group_card(ui, |ui| {
        settings_group_header(
            ui,
            SettingsIcon::Shield,
            "Safety & Confirmations",
            "Restore confirmation prompts for Quit, Force Quit, Suspend, Resume, and Set Priority.",
            accent,
            |_| {},
        );
        settings_item_row(
            ui,
            Some(SettingsIcon::Shield),
            "Process Action Confirmations",
            Some("Ask before terminating, suspending, or reprioritizing processes."),
            hl,
            scr,
            accent,
            |ui| {
                if ui
                    .add_enabled(skips_set, egui::Button::new("Reset Confirmations"))
                    .on_hover_text(
                        "Ask for confirmation again before Quit, Force Quit, Suspend, Resume and Set Priority",
                    )
                    .clicked()
                {
                    reset_clicked = true;
                }
            },
        );
    });
    reset_clicked
}
