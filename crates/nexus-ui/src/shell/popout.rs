#![forbid(unsafe_code)]

use crate::desktop::{
    GuiApp, configure_bundled_fonts, load_winit_window_icon, save_color_image_png,
};
use crate::shell::quantize_opacity_floor;
use crate::theme::ResolvedPopoutView;
use crate::theme::spacing::{SPACE_SM, SPACE_XS, TEXT_CAPTION};
use crate::widgets::cards::stepped_control_fill;
use crate::widgets::format::{srgb_rgba_to_color32, sum_measured_metrics};
use compact_str::CompactString;
use egui::{Color32, CornerRadius, FontFamily, FontId, Rect, RichText, Stroke, Vec2, ViewportId};
use egui_wgpu::winit::Painter;
use nexus_core::PopoutMode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowLevel};

impl GuiApp {
    pub(crate) fn toggle_popout_mode(&mut self) {
        self.show_popout_overlay = !self.show_popout_overlay;
        self.app.theme.popout_mode = if self.show_popout_overlay {
            PopoutMode::TopMost
        } else {
            PopoutMode::Off
        };
        self.sync_window_level();
        self.mark_prefs_dirty();
    }

    pub(crate) fn sync_window_level(&self) {
        if let Some(w) = &self.window {
            w.set_window_level(WindowLevel::Normal);
        }
        if let Some(pop_win) = &self.popout_window {
            let level = match self.app.theme.popout_mode {
                PopoutMode::TopMost => WindowLevel::AlwaysOnTop,
                PopoutMode::Desktop => WindowLevel::AlwaysOnBottom,
                _ => WindowLevel::Normal,
            };
            pop_win.set_window_level(level);
        }
    }

    pub(crate) fn flush_popout_pos_if_dirty(&mut self) {
        if let Some(dirty_at) = self.popout_pos_dirty_at
            && dirty_at.elapsed() >= Duration::from_millis(400)
        {
            self.popout_pos_dirty_at = None;
            self.mark_prefs_dirty();
        }
    }

    pub(crate) fn sync_popout_window(&mut self, event_loop: &ActiveEventLoop) {
        let want_popout = self.show_popout_overlay && self.app.theme.popout_mode != PopoutMode::Off;
        if want_popout {
            let resolved = self
                .app
                .theme
                .resolve_popout(self.popout_hovered, self.gaming_mode.active);
            let cols = (resolved.columns as usize).clamp(1, 2);
            let rows = resolved.quadrants.len().div_ceil(cols).max(1) as f32;
            let settings_h = if self.popout_settings_open { 92.0 } else { 0.0 };
            let w = resolved.width.max(324.0);
            let h = (64.0 + rows * 52.0 + settings_h)
                .max(resolved.height + settings_h)
                .max(180.0);
            let target_size = (w as u32, h as u32);
            let level = match self.app.theme.popout_mode {
                PopoutMode::TopMost => WindowLevel::AlwaysOnTop,
                PopoutMode::Desktop => WindowLevel::AlwaysOnBottom,
                _ => WindowLevel::Normal,
            };

            if let Some(pop_win) = &self.popout_window {
                if self.popout_last_skin_size != Some(target_size) {
                    let _ =
                        pop_win.request_inner_size(LogicalSize::new(f64::from(w), f64::from(h)));
                    self.popout_last_skin_size = Some(target_size);
                }
                pop_win.set_window_level(level);
                if let Some(main_win) = &self.window {
                    main_win.set_window_level(WindowLevel::Normal);
                }
                return;
            }

            let base_attrs = Window::default_attributes()
                .with_title(format!("Nexus Popout · {}", resolved.skin_name))
                .with_decorations(false)
                .with_resizable(false)
                .with_transparent(true)
                .with_inner_size(LogicalSize::new(f64::from(w), f64::from(h)))
                .with_window_level(level)
                .with_window_icon(load_winit_window_icon());
            let attrs = if let (Some(px), Some(py)) = (self.popout_pos_x, self.popout_pos_y) {
                base_attrs.with_position(winit::dpi::PhysicalPosition::new(px, py))
            } else {
                base_attrs.with_position(winit::dpi::LogicalPosition::new(960.0, 96.0))
            };

            let pop_win = Arc::new(
                event_loop
                    .create_window(attrs)
                    .expect("create popout window"),
            );
            self.popout_egui_ctx = egui::Context::default();
            configure_bundled_fonts(&self.popout_egui_ctx);

            let wgpu_cfg = if let Some(rs) = self.painter.render_state() {
                egui_wgpu::WgpuConfiguration {
                    wgpu_setup: egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting {
                        instance: rs.instance.clone(),
                        adapter: rs.adapter.clone(),
                        device: rs.device.clone(),
                        queue: rs.queue.clone(),
                    }),
                    ..Default::default()
                }
            } else {
                egui_wgpu::WgpuConfiguration::default()
            };

            let mut pop_painter = self.tokio_rt.block_on(Painter::new(
                self.popout_egui_ctx.clone(),
                wgpu_cfg.clone(),
                cfg!(target_os = "macos"),
                egui_wgpu::RendererOptions::default(),
            ));
            if self
                .tokio_rt
                .block_on(pop_painter.set_window(ViewportId::ROOT, Some(Arc::clone(&pop_win))))
                .is_err()
            {
                pop_painter = self.tokio_rt.block_on(Painter::new(
                    self.popout_egui_ctx.clone(),
                    wgpu_cfg,
                    false,
                    egui_wgpu::RendererOptions::default(),
                ));
                let _ = self
                    .tokio_rt
                    .block_on(pop_painter.set_window(ViewportId::ROOT, Some(Arc::clone(&pop_win))));
            }

            let pop_state = egui_winit::State::new(
                self.popout_egui_ctx.clone(),
                ViewportId::ROOT,
                event_loop,
                Some(pop_win.scale_factor() as f32),
                event_loop.system_theme(),
                pop_painter.max_texture_side(),
            );
            pop_win.request_redraw();
            self.popout_window = Some(pop_win);
            self.popout_egui_state = Some(pop_state);
            self.popout_painter = Some(pop_painter);
            self.popout_last_skin_size = Some(target_size);
            self.popout_frame_count = 0;
            if let Some(main_win) = &self.window {
                main_win.set_window_level(WindowLevel::Normal);
            }
        } else if self.popout_window.is_some() {
            self.popout_egui_state = None;
            self.popout_painter = None;
            self.popout_window = None;
            self.popout_last_skin_size = None;
            self.popout_hovered = false;
        }
    }

    pub(crate) fn draw_native_popout_window(
        &mut self,
        pop_win: &Arc<Window>,
        event_loop: &ActiveEventLoop,
    ) {
        if !self.window_visible {
            let now = Instant::now();
            let dt_s = now
                .duration_since(self.last_frame_instant)
                .as_secs_f64()
                .clamp(0.001, 0.25);
            self.last_frame_instant = now;
            self.app.step_meters(&self.snapshot, dt_s);
        }

        self.popout_frame_count += 1;
        if self.popout_screenshot_mode && !self.screenshot_saved && self.popout_frame_count >= 5 {
            let out_path = self.screenshot_out.clone();
            self.popout_egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |image: Arc<egui::ColorImage>| {
                        if let Some(path) = &out_path {
                            save_color_image_png(&image, path);
                        }
                    }),
                ));
        }

        let Some(mut raw_input) = self
            .popout_egui_state
            .as_mut()
            .map(|st| st.take_egui_input(pop_win))
        else {
            return;
        };

        let pop_ctx = self.popout_egui_ctx.clone();
        let mut pop_dirty = false;
        let mut full_output = pop_ctx.run_ui(raw_input.take(), |ui| {
            pop_dirty = self.draw_popout_window_contents(ui, pop_win);
        });

        if let Some(st) = self.popout_egui_state.as_mut() {
            st.handle_platform_output_with_event_loop(
                pop_win,
                event_loop,
                full_output.platform_output,
            );
        }

        let mut screenshot_callbacks = Vec::new();
        for (vp_id, vp_output) in full_output.viewport_output {
            if vp_id == ViewportId::ROOT {
                for cmd in vp_output.commands {
                    if let egui::ViewportCommand::Screenshot(cb) = cmd {
                        screenshot_callbacks.push(cb);
                    }
                }
            }
        }

        let primitives = self
            .popout_egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        if let Some(pop_painter) = self.popout_painter.as_mut() {
            let _ = pop_painter.paint_and_update_textures(
                ViewportId::ROOT,
                full_output.pixels_per_point,
                [0.0, 0.0, 0.0, 0.0],
                &primitives,
                &mut full_output.textures_delta,
                screenshot_callbacks,
                pop_win,
            );
            if self.popout_screenshot_mode
                && !self.screenshot_saved
                && self.popout_frame_count >= 5
                && let Some(rs) = pop_painter.render_state()
            {
                let _ = rs.device.poll(wgpu::PollType::wait_indefinitely());
                self.screenshot_saved = true;
            }
        }

        if pop_dirty {
            self.mark_prefs_dirty();
        }
        self.sync_popout_window(event_loop);
    }

    pub(crate) fn draw_popout_window_contents(
        &mut self,
        ui: &mut egui::Ui,
        pop_win: &Arc<Window>,
    ) -> bool {
        let mut dirty = false;
        let accent = self.active_accent_color32();
        let pop: ResolvedPopoutView = self
            .app
            .theme
            .resolve_popout(self.popout_hovered, self.gaming_mode.active);

        let alpha = pop.effective_opacity;
        let apply_alpha = |rgba: [f32; 4]| -> Color32 {
            srgb_rgba_to_color32([
                rgba[0],
                rgba[1],
                rgba[2],
                (rgba[3] * alpha).clamp(0.15, 1.0),
            ])
        };
        // The popout paints directly over the wallpaper, so it honors the luminance floor too.
        let opacity_floor = f32::from(quantize_opacity_floor(
            self.app.theme.luminance_analyzer.current_opacity_floor,
        )) / 255.0;
        let win_alpha = if alpha >= 0.70 {
            (pop.window_bg_rgba[3].max(0.95) * alpha.max(0.94)).clamp(0.88, 1.0)
        } else {
            (pop.window_bg_rgba[3] * alpha).clamp(0.35, 1.0)
        }
        .max(opacity_floor);
        let win_bg = srgb_rgba_to_color32([
            pop.window_bg_rgba[0],
            pop.window_bg_rgba[1],
            pop.window_bg_rgba[2],
            win_alpha,
        ]);
        let win_stroke = apply_alpha(pop.window_stroke_rgba);
        let tile_bg = apply_alpha(pop.tile_bg_rgba);
        let tile_stroke = apply_alpha(pop.tile_stroke_rgba);
        let title_ink = apply_alpha(pop.title_ink_rgba);
        let primary_ink = apply_alpha(pop.primary_ink_rgba);
        let secondary_ink = apply_alpha(pop.secondary_ink_rgba);

        let pop_is_dark =
            pop.window_bg_rgba[0] + pop.window_bg_rgba[1] + pop.window_bg_rgba[2] < 1.5;
        let pop_control_fill = stepped_control_fill(tile_bg, pop_is_dark);
        let mut visuals = if pop_is_dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = win_bg;
        visuals.window_fill = win_bg;
        visuals.extreme_bg_color = tile_bg;
        visuals.faint_bg_color = tile_bg;
        visuals.widgets.noninteractive.bg_fill = tile_bg;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, primary_ink);
        visuals.widgets.inactive.bg_fill = pop_control_fill;
        visuals.widgets.inactive.weak_bg_fill = pop_control_fill;
        visuals.slider_trailing_fill = true;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, primary_ink);
        visuals.widgets.hovered.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.widgets.active.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 110);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.selection.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 96);
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        ui.ctx().set_visuals(visuals);

        let net_mbps = sum_measured_metrics(
            self.snapshot
                .networks
                .iter()
                .flat_map(|n| [&n.rx_bytes_per_sec, &n.tx_bytes_per_sec]),
        )
        .map(|b| b * 8.0 / 1_000_000.0);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let bg_drag_resp = ui.interact(
                    ui.max_rect(),
                    ui.make_persistent_id("popout_bg_drag"),
                    egui::Sense::drag(),
                );
                let mut header_drag_resp: Option<egui::Response> = None;

                egui::Frame::new()
                    .fill(win_bg)
                    .stroke(Stroke::new(1.5, win_stroke))
                    .corner_radius(CornerRadius::same(pop.corner_radius.clamp(0.0, 20.0) as u8))
                    .inner_margin(egui::Margin::same(SPACE_SM as i8))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());

                        // Skin Header Bar + Close / Dock button
                        egui::Frame::new()
                            .fill(apply_alpha(pop.header_bg_rgba))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let hdr = ui.add(
                                        egui::Label::new(
                                            RichText::new(pop.skin_name.as_str())
                                                .font(FontId::new(
                                                    11.0,
                                                    FontFamily::Name("michroma".into()),
                                                ))
                                                .color(title_ink),
                                        )
                                        .sense(egui::Sense::drag()),
                                    );
                                    header_drag_resp = Some(hdr);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("Close / Dock")
                                                .on_hover_text(
                                                    "Close floating desktop mini-monitor",
                                                )
                                                .clicked()
                                            {
                                                self.show_popout_overlay = false;
                                                self.app.theme.popout_mode = PopoutMode::Off;
                                                dirty = true;
                                            }
                                            if ui
                                                .selectable_label(
                                                    self.popout_settings_open,
                                                    RichText::new("Options")
                                                        .font(FontId::proportional(TEXT_CAPTION)),
                                                )
                                                .on_hover_text(
                                                    "Show or hide popout skin, window level, and opacity options",
                                                )
                                                .clicked()
                                            {
                                                self.popout_settings_open =
                                                    !self.popout_settings_open;
                                            }
                                        },
                                    );
                                });
                            });

                        ui.add_space(SPACE_XS);

                        if self.popout_settings_open {
                            // Skin Selector Pills
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = SPACE_XS;
                                for (skin_id, short_lbl) in [
                                    ("com.nexus.console", "Console"),
                                    ("com.nexus.traces", "Traces"),
                                    ("winamp", "Winamp"),
                                    ("mediaPlayer", "WMP"),
                                    ("com.nexus.wintaskman", "Win2000"),
                                ] {
                                    let is_cur = self.app.theme.active_skin_id.as_str() == skin_id;
                                    if ui
                                        .selectable_label(
                                            is_cur,
                                            RichText::new(short_lbl)
                                                .font(FontId::proportional(TEXT_CAPTION)),
                                        )
                                        .clicked()
                                    {
                                        self.app.theme.active_skin_id = CompactString::from(skin_id);
                                        dirty = true;
                                    }
                                }
                            });

                            // Window Level Pills
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = SPACE_XS;
                                for (pm, lbl) in [
                                    (PopoutMode::TopMost, "TopMost"),
                                    (PopoutMode::Normal, "Normal"),
                                    (PopoutMode::Desktop, "Desktop"),
                                ] {
                                    if ui
                                        .selectable_label(
                                            self.app.theme.popout_mode == pm,
                                            RichText::new(lbl)
                                                .font(FontId::proportional(TEXT_CAPTION)),
                                        )
                                        .clicked()
                                    {
                                        self.app.theme.popout_mode = pm;
                                        dirty = true;
                                    }
                                }
                            });

                            // Opacity Slider + Hover=100%
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Opacity")
                                        .font(FontId::proportional(TEXT_CAPTION))
                                        .color(secondary_ink),
                                );
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.app.theme.popout_opacity,
                                            0.20..=1.0,
                                        )
                                        .show_value(false),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                }
                                if ui
                                    .checkbox(
                                        &mut self.app.theme.popout_opaque_on_hover,
                                        RichText::new("Hover=100%")
                                            .font(FontId::proportional(TEXT_CAPTION)),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                }
                            });

                            ui.add_space(SPACE_XS);
                        }

                        // .nexusskin Quadrants Grid with VFD digital readouts
                        let cols = (pop.columns as usize).clamp(1, 2);
                        egui::ScrollArea::vertical()
                            .id_salt("popout_quadrants_scroll")
                            .show(ui, |ui| {
                                ui.columns(cols, |columns| {
                                    for (idx, q) in pop.quadrants.iter().enumerate() {
                                        let col_ui = &mut columns[idx % cols];
                                        let (val_str, norm_opt) = match q.as_str() {
                                            "cpu" => (
                                                self.snapshot
                                                    .system
                                                    .cpu_percent
                                                    .format_with_unit(1, "%"),
                                                Some(self.app.cpu_meter.displayed_level),
                                            ),
                                            "memory" => (
                                                self.snapshot
                                                    .system
                                                    .mem_used_percent
                                                    .format_with_unit(1, "%"),
                                                Some(self.app.mem_meter.displayed_level),
                                            ),
                                            "gpu" => (
                                                self.snapshot
                                                    .system
                                                    .gpu_utilization_percent
                                                    .format_with_unit(1, "%"),
                                                Some(self.app.gpu_meter.displayed_level),
                                            ),
                                            "thermal" => {
                                                let m = &self
                                                    .snapshot
                                                    .hardware_telemetry
                                                    .thermals
                                                    .max_die_celsius;
                                                (m.format_with_unit(1, "C"), None)
                                            }
                                            "power" => {
                                                let m = &self
                                                    .snapshot
                                                    .hardware_telemetry
                                                    .soc_power
                                                    .package_watts;
                                                (m.format_with_unit(1, "W"), None)
                                            }
                                            "disk" => {
                                                let str_v =
                                                    self.snapshot.disks.first().map_or_else(
                                                        || "-".to_string(),
                                                        |d| {
                                                            d.root_used_percent
                                                                .format_with_unit(0, "%")
                                                        },
                                                    );
                                                (str_v, None)
                                            }
                                            "network" => {
                                                let str_v = net_mbps.map_or_else(
                                                    || "-".to_string(),
                                                    |m| {
                                                        if m < 1.0 {
                                                            format!("{:.0} Kbps", m * 1000.0)
                                                        } else {
                                                            format!("{m:.1} Mbps")
                                                        }
                                                    },
                                                );
                                                (str_v, None)
                                            }
                                            _ => ("-".to_string(), None),
                                        };
                                        let val_str = if val_str.eq_ignore_ascii_case("Unavailable")
                                        {
                                            "—".to_string()
                                        } else {
                                            val_str
                                        };
                                        let q_accent = pop
                                            .channel_colors
                                            .get(q)
                                            .and_then(|c| c.lit.as_deref().or(c.accent.as_deref()))
                                            .and_then(crate::theme::parse_hex_rgba)
                                            .map(apply_alpha)
                                            .unwrap_or(accent);
                                        egui::Frame::new()
                                            .fill(tile_bg)
                                            .stroke(Stroke::new(1.0, tile_stroke))
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(egui::Margin::symmetric(
                                                SPACE_SM as i8,
                                                SPACE_XS as i8,
                                            ))
                                            .show(col_ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(q.to_ascii_uppercase())
                                                                .font(FontId::new(
                                                                    9.0,
                                                                    FontFamily::Name(
                                                                        "michroma".into(),
                                                                    ),
                                                                ))
                                                                .color(primary_ink),
                                                        )
                                                        .truncate(),
                                                    );
                                                    let val_font_size = if val_str.len() > 6 {
                                                        11.0
                                                    } else {
                                                        12.5
                                                    };
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(val_str).font(
                                                                        FontId::new(
                                                                            val_font_size,
                                                                            FontFamily::Name(
                                                                                "led".into(),
                                                                            ),
                                                                        ),
                                                                    )
                                                                    .color(q_accent),
                                                                )
                                                                .wrap_mode(
                                                                    egui::TextWrapMode::Extend,
                                                                ),
                                                            );
                                                        },
                                                    );
                                                });
                                                if let Some(lvl) = norm_opt {
                                                    let (bar_r, _) = ui.allocate_exact_size(
                                                        Vec2::new(
                                                            ui.available_width().max(32.0),
                                                            5.0,
                                                        ),
                                                        egui::Sense::hover(),
                                                    );
                                                    let fill_w = bar_r.width()
                                                        * (lvl as f32).clamp(0.0, 1.0);
                                                    ui.painter().rect_filled(
                                                        bar_r,
                                                        CornerRadius::same(1),
                                                        apply_alpha(pop.ground_rgba),
                                                    );
                                                    ui.painter().rect_filled(
                                                        Rect::from_min_size(
                                                            bar_r.min,
                                                            Vec2::new(fill_w, 5.0),
                                                        ),
                                                        CornerRadius::same(1),
                                                        q_accent,
                                                    );
                                                }
                                            });
                                        col_ui.add_space(SPACE_XS);
                                    }
                                });
                            });
                    });

                let hdr_dragged = header_drag_resp
                    .is_some_and(|r| r.drag_started_by(egui::PointerButton::Primary));
                if hdr_dragged || bg_drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    let _ = pop_win.drag_window();
                }
            });

        dirty
    }
}

pub(crate) fn popout_skin_short_label(skin_id: &str) -> &'static str {
    match nexus_core::canonical_popout_skin_id(skin_id) {
        "com.nexus.console" => "Console",
        "com.nexus.traces" => "Traces",
        "winamp" => "Winamp",
        "mediaPlayer" => "Media Player",
        "com.nexus.wintaskman" => "Win2000",
        _ => "Console",
    }
}
