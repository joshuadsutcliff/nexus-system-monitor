#![forbid(unsafe_code)]

use crate::style::{ResolvedStyleTokens, StyleSpec};
use crate::style_painters::format_slashed_zero_telemetry;
use crate::theme::spacing::{SPACE_MD, SPACE_SM, TEXT_BODY, TEXT_CAPTION, font_semibold};
use crate::views::platform_cache::{
    ConnectionProjection, ConnectionsFilterMode, PlatformDataCache,
};
use crate::views::{Destination, GuiView};
use crate::widgets::banners::{SlimBannerSpec, draw_slim_permission_banner};
use crate::widgets::cards::{hig_blue, hig_card, hig_view_header};
use crate::widgets::format::format_bytes;
use crate::widgets::kit::{
    KitButtonKind, StatusTone, kit_button, kit_segmented_selector, kit_status_pill,
};
use crate::widgets::motion::view_motion_key;
use egui::{Color32, FontId, Pos2, RichText, Sense, Shape, Stroke, Vec2};
use nexus_collectors_macos::system_ops::list_network_connections;
use nexus_core::{ConnectionProtocol, NetworkConnectionEntry, TcpState};
use std::collections::{HashMap, HashSet, VecDeque};

fn draw_filled_sparkline(
    ui: &mut egui::Ui,
    samples: Option<&VecDeque<f64>>,
    size: Vec2,
    color: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) || rect.width() < 8.0 || rect.height() < 6.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    let Some(hist) = samples.filter(|h| h.len() >= 2) else {
        painter.hline(
            rect.x_range(),
            rect.bottom() - 3.0,
            Stroke::new(
                1.5,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 140),
            ),
        );
        return;
    };
    let vals: Vec<f64> = hist
        .iter()
        .rev()
        .take(24)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let max_v = vals.iter().copied().fold(0.0_f64, f64::max).max(1.0);
    let n = (vals.len() - 1) as f32;
    let pts: Vec<Pos2> = vals
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let frac = (v / max_v).clamp(0.0, 1.0) as f32;
            Pos2::new(
                rect.left() + (i as f32 / n) * rect.width(),
                rect.bottom() - 2.0 - frac * (rect.height() - 4.0).max(2.0),
            )
        })
        .collect();
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 42);
    for w in pts.windows(2) {
        painter.add(Shape::convex_polygon(
            vec![
                w[0],
                w[1],
                Pos2::new(w[1].x, rect.bottom()),
                Pos2::new(w[0].x, rect.bottom()),
            ],
            fill,
            Stroke::NONE,
        ));
    }
    painter.add(Shape::line(pts, Stroke::new(1.6, color)));
}

#[allow(clippy::too_many_arguments)]
pub fn draw_connections_view(
    ui: &mut egui::Ui,
    cache: &mut PlatformDataCache,
    accent: Color32,
    spec: &StyleSpec,
    tokens: &ResolvedStyleTokens,
    reduced_motion: bool,
) {
    if cache.connections.is_empty() {
        let conns = list_network_connections();
        cache.record_traffic(&conns);
        cache.connections = conns;
    }

    let total_sockets = cache.connections.len();
    let active_app_count = cache
        .connections
        .iter()
        .map(|c| c.process_name.as_str())
        .filter(|name| !name.is_empty())
        .collect::<HashSet<_>>()
        .len();
    let missing_pid_attribution = cache.connections.iter().any(|c| c.pid.is_none());
    let view_key = view_motion_key(GuiView::Dest(Destination::Connections));

    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            hig_view_header(
                ui,
                "Connections",
                "Live TCP and UDP sockets, owning processes, and traffic rates.",
                accent,
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            kit_status_pill(
                ui,
                &format!("{active_app_count} Apps"),
                StatusTone::Neutral,
                spec,
                tokens,
            );
            kit_status_pill(
                ui,
                &format!("{total_sockets} Sockets"),
                StatusTone::Accent,
                spec,
                tokens,
            );
        });
    });

    if missing_pid_attribution {
        let _ = draw_slim_permission_banner(
            ui,
            SlimBannerSpec {
                id_salt: "connections_priv",
                badge: "User-Session Scope",
                badge_color: hig_blue(ui),
                message: "Some root-daemon sockets lack PID attribution under standard privileges.",
                action_label: None,
                copy_cmd: if cfg!(any(target_os = "macos", target_os = "linux")) {
                    Some("sudo nexus-monitor")
                } else {
                    None
                },
                accent,
            },
            &mut cache.banner_dismissed_connections,
        );
        if !cache.banner_dismissed_connections {
            ui.add_space(4.0);
        }
    }

    let query = cache.connection_filter.trim().to_ascii_lowercase();

    hig_card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        // Single-row filter toolbar.
        let search_w = (ui.available_width() - 620.0).clamp(140.0, 240.0);
        let draw_toolbar = |ui: &mut egui::Ui, cache: &mut PlatformDataCache| {
            ui.add(
                egui::TextEdit::singleline(&mut cache.connection_filter)
                    .hint_text("Filter process, IP, or state...")
                    .desired_width(search_w),
            );
            let mut proj_idx = match cache.connection_projection {
                ConnectionProjection::AllSockets => 0,
                ConnectionProjection::ByProcess => 1,
                ConnectionProjection::ByRemoteHost => 2,
            };
            if kit_segmented_selector(
                ui,
                "conn_projection_seg",
                view_key,
                &["All Sockets", "By Process", "By Remote Host"],
                &mut proj_idx,
                spec,
                tokens,
                reduced_motion,
            ) {
                cache.connection_projection = match proj_idx {
                    1 => ConnectionProjection::ByProcess,
                    2 => ConnectionProjection::ByRemoteHost,
                    _ => ConnectionProjection::AllSockets,
                };
            }
            let mut mode_idx = match cache.connection_filter_mode {
                ConnectionsFilterMode::All => 0,
                ConnectionsFilterMode::Established => 1,
                ConnectionsFilterMode::Listening => 2,
            };
            if kit_segmented_selector(
                ui,
                "conn_mode_seg",
                view_key,
                &["All", "Established", "Listening"],
                &mut mode_idx,
                spec,
                tokens,
                reduced_motion,
            ) {
                cache.connection_filter_mode = match mode_idx {
                    1 => ConnectionsFilterMode::Established,
                    2 => ConnectionsFilterMode::Listening,
                    _ => ConnectionsFilterMode::All,
                };
            }
            if kit_button(ui, "Refresh", KitButtonKind::Secondary, 0.0, spec, tokens).clicked() {
                cache.refresh_connections();
            }
        };
        if ui.available_width() >= 760.0 {
            ui.horizontal(|ui| draw_toolbar(ui, cache));
        } else {
            ui.horizontal_wrapped(|ui| draw_toolbar(ui, cache));
        }
        ui.add_space(SPACE_SM);

        let filtered: Vec<&NetworkConnectionEntry> = cache
            .connections
            .iter()
            .filter(|c| {
                let matches_mode = match cache.connection_filter_mode {
                    ConnectionsFilterMode::All => true,
                    ConnectionsFilterMode::Established => c.state == TcpState::Established,
                    ConnectionsFilterMode::Listening => c.state == TcpState::Listen,
                };
                let matches_query = query.is_empty()
                    || c.process_name.to_ascii_lowercase().contains(&query)
                    || c.local_address.contains(&query)
                    || c.remote_address.contains(&query)
                    || c.state.as_str().to_ascii_lowercase().contains(&query);
                matches_mode && matches_query
            })
            .collect();

        if filtered.is_empty() {
            ui.label(
                RichText::new("No active network sockets match the current filter.")
                    .color(tokens.text_muted),
            );
        } else {
            match cache.connection_projection {
                ConnectionProjection::AllSockets => {
                    let avail_w = ui.available_width().max(640.0);
                    let col_gap = 10.0_f32;
                    let proto_w = 58.0_f32;
                    let state_w = 90.0_f32;
                    let spark_w = 94.0_f32;
                    let rate_w = 96.0_f32;
                    let fixed_w = proto_w + state_w + spark_w + rate_w + col_gap * 6.0 + 16.0;
                    let flex_w = (avail_w - fixed_w).max(240.0);
                    let proc_w = (flex_w * 0.28).clamp(96.0, 196.0);
                    let ep_w = (flex_w * 0.36).clamp(124.0, 236.0);
                    let draw_clipped_cell =
                        |ui: &mut egui::Ui,
                         width: f32,
                         display: &str,
                         full: &str,
                         rich: RichText| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(width, 20.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.set_max_width(width);
                                    let resp = ui.add(egui::Label::new(rich).truncate());
                                    if full != display || resp.hovered() {
                                        resp.on_hover_text(full);
                                    }
                                },
                            );
                        };
                    let middle_truncate = |s: &str, max_chars: usize| -> String {
                        let count = s.chars().count();
                        if count <= max_chars || max_chars < 9 {
                            return s.to_owned();
                        }
                        let tail = (max_chars / 3).max(5);
                        let head = max_chars.saturating_sub(tail + 1);
                        let prefix: String = s.chars().take(head).collect();
                        let suffix: String = s.chars().skip(count.saturating_sub(tail)).collect();
                        format!("{prefix}…{suffix}")
                    };
                    let ep_chars = ((ep_w / 7.8).floor() as usize).clamp(14, 34);

                    egui::ScrollArea::both()
                        .id_salt("connections_all_scroll")
                        .auto_shrink([false, false])
                        .max_height((ui.available_height() - SPACE_MD).max(200.0))
                        .show(ui, |ui| {
                            egui::Grid::new("connections_grid")
                                .num_columns(7)
                                .striped(true)
                                .spacing([col_gap, 6.0])
                                .show(ui, |ui| {
                                    for (hdr, w) in [
                                        ("Process", proc_w),
                                        ("Proto", proto_w),
                                        ("Local Endpoint", ep_w),
                                        ("Remote Endpoint", ep_w),
                                        ("State", state_w),
                                        ("Live Sparkline", spark_w),
                                        ("RX / TX", rate_w),
                                    ] {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(w, 18.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_max_width(w);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(hdr)
                                                            .font(font_semibold(TEXT_CAPTION))
                                                            .color(tokens.text_secondary),
                                                    )
                                                    .truncate(),
                                                );
                                            },
                                        );
                                    }
                                    ui.end_row();

                                    for c in filtered.into_iter().take(120) {
                                        draw_clipped_cell(
                                            ui,
                                            proc_w,
                                            c.process_name.as_str(),
                                            c.process_name.as_str(),
                                            RichText::new(c.process_name.as_str())
                                                .font(font_semibold(TEXT_BODY))
                                                .color(tokens.text_primary),
                                        );
                                        let proto_tone = if matches!(
                                            c.protocol,
                                            ConnectionProtocol::Udp4 | ConnectionProtocol::Udp6
                                        ) {
                                            StatusTone::Warning
                                        } else {
                                            StatusTone::Info
                                        };
                                        kit_status_pill(
                                            ui,
                                            c.protocol.as_str(),
                                            proto_tone,
                                            spec,
                                            tokens,
                                        );
                                        let local_full = format_slashed_zero_telemetry(&format!(
                                            "{}:{}",
                                            c.local_address, c.local_port
                                        ));
                                        let local_disp = middle_truncate(&local_full, ep_chars);
                                        draw_clipped_cell(
                                            ui,
                                            ep_w,
                                            &local_disp,
                                            &local_full,
                                            RichText::new(&local_disp)
                                                .font(FontId::monospace(TEXT_CAPTION))
                                                .color(tokens.text_primary),
                                        );
                                        let remote_full = format_slashed_zero_telemetry(&format!(
                                            "{}:{}",
                                            c.remote_address, c.remote_port
                                        ));
                                        let remote_disp = middle_truncate(&remote_full, ep_chars);
                                        draw_clipped_cell(
                                            ui,
                                            ep_w,
                                            &remote_disp,
                                            &remote_full,
                                            RichText::new(&remote_disp)
                                                .font(FontId::monospace(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        );
                                        let state_tone = match c.state {
                                            TcpState::Established => StatusTone::Healthy,
                                            TcpState::Listen => StatusTone::Info,
                                            TcpState::SynSent
                                            | TcpState::SynReceived
                                            | TcpState::CloseWait
                                            | TcpState::Closing
                                            | TcpState::FinWait1
                                            | TcpState::FinWait2
                                            | TcpState::LastAck => StatusTone::Warning,
                                            TcpState::TimeWait
                                            | TcpState::Closed
                                            | TcpState::Unknown => StatusTone::Neutral,
                                        };
                                        kit_status_pill(
                                            ui,
                                            c.state.as_str(),
                                            state_tone,
                                            spec,
                                            tokens,
                                        );
                                        let key = format!(
                                            "{}:{}:{}->{}:{}",
                                            c.protocol.as_str(),
                                            c.local_address,
                                            c.local_port,
                                            c.remote_address,
                                            c.remote_port
                                        );
                                        let hist = cache
                                            .connection_traffic
                                            .get(&key)
                                            .map(|r| &r.history_bps);
                                        draw_filled_sparkline(
                                            ui,
                                            hist,
                                            Vec2::new(spark_w, 20.0),
                                            accent,
                                        );
                                        let rx_tx = match (c.rx_bytes, c.tx_bytes) {
                                            (Some(r), Some(t)) => {
                                                format_slashed_zero_telemetry(&format!(
                                                    "{} / {}",
                                                    format_bytes(r),
                                                    format_bytes(t)
                                                ))
                                            }
                                            _ => "-".to_string(),
                                        };
                                        draw_clipped_cell(
                                            ui,
                                            rate_w,
                                            &rx_tx,
                                            &rx_tx,
                                            RichText::new(&rx_tx)
                                                .font(FontId::monospace(TEXT_CAPTION))
                                                .color(tokens.text_secondary),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                }
                ConnectionProjection::ByProcess | ConnectionProjection::ByRemoteHost => {
                    let by_proc = cache.connection_projection == ConnectionProjection::ByProcess;
                    let mut grouped: HashMap<String, (usize, u64, u64)> = HashMap::new();
                    for c in filtered {
                        let gkey = if by_proc {
                            format!(
                                "{} (PID {})",
                                c.process_name,
                                c.pid.map_or_else(|| "—".to_string(), |p| p.to_string())
                            )
                        } else {
                            c.remote_address.to_string()
                        };
                        let e = grouped.entry(gkey).or_insert((0, 0, 0));
                        e.0 += 1;
                        e.1 = e.1.saturating_add(c.rx_bytes.unwrap_or(0));
                        e.2 = e.2.saturating_add(c.tx_bytes.unwrap_or(0));
                    }
                    let mut rows: Vec<(String, usize, u64, u64)> = grouped
                        .into_iter()
                        .map(|(k, (cnt, rx, tx))| (k, cnt, rx, tx))
                        .collect();
                    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| (b.2 + b.3).cmp(&(a.2 + a.3))));

                    egui::ScrollArea::both()
                        .id_salt("connections_grouped_scroll")
                        .auto_shrink([false, false])
                        .max_height((ui.available_height() - SPACE_MD).max(200.0))
                        .show(ui, |ui| {
                            egui::Grid::new("connections_grouped_grid")
                                .num_columns(4)
                                .striped(true)
                                .spacing([14.0, 6.0])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(if by_proc {
                                            "Process"
                                        } else {
                                            "Remote Host"
                                        })
                                        .font(font_semibold(TEXT_CAPTION))
                                        .color(tokens.text_secondary),
                                    );
                                    ui.label(
                                        RichText::new("Sockets")
                                            .font(font_semibold(TEXT_CAPTION))
                                            .color(tokens.text_secondary),
                                    );
                                    ui.label(
                                        RichText::new("Total RX")
                                            .font(font_semibold(TEXT_CAPTION))
                                            .color(tokens.text_secondary),
                                    );
                                    ui.label(
                                        RichText::new("Total TX")
                                            .font(font_semibold(TEXT_CAPTION))
                                            .color(tokens.text_secondary),
                                    );
                                    ui.end_row();
                                    for (label, cnt, rx, tx) in rows.into_iter().take(120) {
                                        ui.label(
                                            RichText::new(label)
                                                .font(FontId::monospace(TEXT_BODY))
                                                .color(tokens.text_primary),
                                        );
                                        ui.label(
                                            RichText::new(cnt.to_string())
                                                .font(FontId::monospace(TEXT_BODY)),
                                        );
                                        ui.label(
                                            RichText::new(format_bytes(rx))
                                                .font(FontId::monospace(TEXT_BODY)),
                                        );
                                        ui.label(
                                            RichText::new(format_bytes(tx))
                                                .font(FontId::monospace(TEXT_BODY)),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                }
            }
        }
    });
}

#[cfg(test)]
mod connections_wave4_tests {
    use super::*;
    use crate::style::{EnvFlags, UiStyle, resolve_surface_tokens};
    use nexus_core::DisplayMode;

    #[test]
    fn connections_view_renders_all_projections_with_filled_sparklines() {
        let ctx = egui::Context::default();
        let style = UiStyle::NexusModern;
        let meta = style.manifest().paired_preset.metadata();
        let tokens =
            resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
        let mut cache = PlatformDataCache::new();
        let entry = NetworkConnectionEntry {
            protocol: ConnectionProtocol::Tcp4,
            local_address: "192.0.2.8".into(),
            local_port: 52104,
            remote_address: "142.250.72.14".into(),
            remote_port: 443,
            state: TcpState::Established,
            pid: Some(42),
            process_key: None,
            process_name: "Chrome".into(),
            rx_bytes: Some(1_024_000),
            tx_bytes: Some(256_000),
        };
        cache.connections = vec![entry.clone()];
        cache.record_traffic(&cache.connections.clone());
        cache.record_traffic(&[NetworkConnectionEntry {
            rx_bytes: Some(2_048_000),
            tx_bytes: Some(512_000),
            ..entry
        }]);
        for proj in [
            ConnectionProjection::AllSockets,
            ConnectionProjection::ByProcess,
            ConnectionProjection::ByRemoteHost,
        ] {
            cache.connection_projection = proj;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1180.0, 720.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    draw_connections_view(
                        ui,
                        &mut cache,
                        tokens.accent,
                        style.spec(),
                        &tokens,
                        true,
                    );
                },
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty(), "{proj:?} rendered empty");
        }
    }
}
