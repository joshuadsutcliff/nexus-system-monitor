#![forbid(unsafe_code)]

use crate::confirm::ProcAction;
use crate::desktop::GuiApp;
use crate::settings_views::{SettingsTab, SettingsViewCtx, draw_settings_view};
use crate::shaders::GpuNexusGlassUniforms;
#[cfg(target_os = "macos")]
use crate::shell::MACOS_TRAFFIC_LIGHT_INSET;
use crate::shell::archetypes::{
    ARCHETYPE_RAIL_W, ShellFrameRequest, UTILITY_STATUS_BAR_H, compute_shell_layout,
    paint_sidebar_archetype_chrome, render_settings_entry_button, render_shell_utility_bar,
    render_top_console_nav,
};
use crate::shell::gpu_passes::NexusGlassPaintCallback;
use crate::shell::slideover::{
    DEFAULT_SLIDEOVER_W, SlideoverConfig, SlideoverState, show_slideover_in_rect,
    slideover_effective_width, step_slideover_progress,
};
use crate::shell::{
    CachedThemeSignature, ChromeAction, SIDEBAR_RAIL_CONTENT_BELOW, SIDEBAR_RAIL_W,
    SIDEBAR_WIDTH_OMEGA, SidebarRowStyle, format_status_bar_text, glass_config_for_theme,
    metric_value, paint_sidebar_toggle_glyph, quantize_opacity_floor, resolve_theme_tokens,
    sidebar_nav_row, sidebar_section_title, sidebar_target_width, telemetry_pill, toolbar_height,
    toolbar_load_text, toolbar_temp_text,
};
use crate::style::ShellArchetype;
use crate::theme::spacing::{
    ROW_HEIGHT, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_CAPTION, TEXT_SECTION,
};
use crate::views::pages_editor::{EditIntent, PageMenuAction};
use crate::views::settings_cards::{
    draw_confirmations_card, draw_display_cadence_card, draw_popout_card, draw_watchdog_rules_card,
};
use crate::views::system_info::health_level_hig_color;
use crate::views::{
    Destination, GuiView, PerfSubTab, connections::draw_connections_view,
    drivers::draw_drivers_view, installed_apps::draw_installed_apps_view,
    power::draw_power_and_freq_view, services::draw_services_view, startup::draw_startup_view,
    system_info::draw_system_info_and_health_view, users::draw_users_view,
    wireless_radar::draw_wireless_radar_view,
};
use crate::widgets::cards::{hig_green, hig_red, hig_status_pill, stepped_control_fill};
use crate::widgets::format::srgb_rgba_to_color32;
use crate::widgets::modals::{
    FileLockModalAction, draw_file_lock_finder_modal, draw_welcome_tour_modal,
};
use egui::{Color32, CornerRadius, FontId, Key, Pos2, Rect, RichText, Stroke, Vec2};
use egui_wgpu::Callback;
use nexus_automation::PRIORITY_PRESET_VALUES;
use nexus_collectors_macos::system_ops::collect_storage_inspector;
use nexus_core::{DisplayMode, HealthLevel, PopoutMode};
use raw_window_handle::HasWindowHandle;
use std::sync::Arc;
use std::time::Instant;

impl GuiApp {
    pub(crate) fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let dt_s = now
            .duration_since(self.last_frame_instant)
            .as_secs_f64()
            .clamp(0.001, 0.25);
        self.last_frame_instant = now;

        self.platform_cache.poll_async_workers();
        self.poll_eco_qos_result();
        if !self.pending_dropped_paths.is_empty() {
            let dropped = std::mem::take(&mut self.pending_dropped_paths);
            self.start_file_lock_scan(dropped);
        }
        if let Some(picked) = self.file_lock_finder.poll_channels() {
            self.start_file_lock_scan(vec![picked]);
        }
        if self.platform_cache.app_live_usage.is_empty()
            && !self.platform_cache.installed_apps.is_empty()
        {
            self.platform_cache.update_app_live_usage(&self.snapshot);
        }
        self.app.theme.luminance_analyzer.step(dt_s);
        self.app.step_meters(&self.snapshot, dt_s);
        let mut accent = self.active_accent_color32();
        let mut prefs_dirty = false;

        let view_at_frame_start = self.active_view;
        let esc_was_free =
            !self.command_palette_open && !self.welcome_tour.open && !self.screensaver_active;

        // Global Keyboard Shortcuts: Cmd/Ctrl+K Command Palette, Cmd/Ctrl+, Settings, F12 Screensaver & Escape
        let mut open_settings_shortcut = false;
        ui.ctx().input(|inp| {
            if (inp.modifiers.command || inp.modifiers.ctrl) && inp.key_pressed(Key::K) {
                self.command_palette_open = !self.command_palette_open;
                self.command_palette_query.clear();
            }
            if (inp.modifiers.command || inp.modifiers.ctrl) && inp.key_pressed(Key::Comma) {
                open_settings_shortcut = true;
            }
            if inp.key_pressed(Key::F12) {
                self.screensaver_active = !self.screensaver_active;
                if self.screensaver_active {
                    self.screensaver_last_pointer_activity = Instant::now();
                }
            }
            if inp.key_pressed(Key::Escape) {
                if self.command_palette_open {
                    self.command_palette_open = false;
                } else if self.welcome_tour.open {
                    self.welcome_tour.dismiss();
                    self.welcome_seen = true;
                    prefs_dirty = true;
                } else if self.screensaver_active {
                    self.screensaver_active = false;
                }
            }
        });
        if open_settings_shortcut {
            self.open_settings_view();
        }

        // Fullscreen F12 VFD Vector Tunnel Screensaver with 5s honesty & 8s auto-fade HUD
        if self.screensaver_active {
            self.draw_screensaver_overlay(ui, accent);
            return;
        }

        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let win_resize_dir = {
            let vp_rect = ui.ctx().viewport_rect();
            let caption_rect = ui
                .ctx()
                .data(|d| d.get_temp::<Rect>(egui::Id::unique("nexus_win_caption_rect")));
            let (hover_pos, primary_pressed) = ui
                .ctx()
                .input(|i| (i.pointer.hover_pos(), i.pointer.primary_pressed()));
            let is_maximized = self.window.as_ref().is_some_and(|w| w.is_maximized());
            let dir = if !is_maximized {
                hover_pos.and_then(|pos| {
                    let border = if caption_rect.is_some_and(|r| r.contains(pos)) {
                        3.0
                    } else {
                        6.0
                    };
                    crate::frameless_chrome::border_resize_direction(pos, vp_rect, border)
                })
            } else {
                None
            };
            if primary_pressed
                && !ui.ctx().egui_is_using_pointer()
                && !ui.ctx().any_popup_open()
                && let (Some(d), Some(win)) = (dir, &self.window)
            {
                let _ = win.drag_resize_window(d);
            }
            dir
        };

        let active_meta = self.app.theme.active_preset_metadata();
        let active_dark =
            active_meta.is_dark || self.app.theme.display_mode.forces_dark_appearance();
        // Refresh live OS Reduced Transparency via the native platform probe.
        self.app.theme.os_reduced_transparency = crate::theme::os_prefers_reduced_transparency();
        // OS reduced transparency: `glass_active()` goes through
        // `effective_nexusglass_enabled()`, so the saved preference stays untouched.
        let glass_on = self.glass_active();
        let glass_cfg = glass_config_for_theme(&self.app.theme);
        if self.last_glass_applied != Some((glass_on, active_dark, glass_cfg))
            && let Some(window) = &self.window
        {
            #[cfg(target_os = "macos")]
            window.set_transparent(glass_on);
            if let Ok(handle) = window.window_handle() {
                self.app.theme.glass_backend = self.glass_controller.apply_config(
                    handle,
                    glass_on,
                    active_dark,
                    10.0,
                    &glass_cfg,
                );
            }
            self.last_glass_applied = Some((glass_on, active_dark, glass_cfg));
        }
        if let Some(window) = &self.window
            && let Ok(handle) = window.window_handle()
        {
            if glass_on {
                let prev_rev = self.latest_backdrop_frame.as_ref().map(|f| f.revision);
                self.latest_backdrop_frame = self.glass_controller.poll_backdrop_frame(
                    handle,
                    true,
                    self.app.theme.nexusglass_freeze_behind,
                    window.has_focus(),
                );
                self.app.theme.glass_backend = self.glass_controller.kind();
                let new_rev = self.latest_backdrop_frame.as_ref().map(|f| f.revision);
                if new_rev.is_some() && new_rev != prev_rev {
                    ui.ctx().request_repaint();
                }
            } else if self.latest_backdrop_frame.is_some() {
                let _ = self
                    .glass_controller
                    .poll_backdrop_frame(handle, false, false, false);
                self.latest_backdrop_frame = None;
                self.app.theme.glass_backend = self.glass_controller.kind();
            }
        }

        // Apply DisplayMode window background, Crystal-Glass adaptive surfaces & specular borders
        // Cached by theme signature so idle/live frames skip rebuilding egui::Visuals and styles.
        let glass_alpha = if glass_on {
            let (win_wash, _) =
                crate::theme::glass_washes(active_dark, self.app.theme.nexusglass_surface_wash);
            (win_wash * 255.0).round().clamp(0.0, 255.0) as u8
        } else {
            255
        };
        let opacity_floor_q =
            quantize_opacity_floor(self.app.theme.luminance_analyzer.current_opacity_floor);
        let os_reduced_motion = crate::theme::os_prefers_reduced_motion();
        let on_battery = crate::theme::os_on_battery_power();
        let mut theme_sig = CachedThemeSignature {
            display_mode: self.app.theme.display_mode,
            instrument_style: self.app.theme.effective_instrument_style(),
            glass_preset: self.app.theme.glass_preset,
            custom_preset: self.app.theme.custom_preset.clone(),
            nexusglass_enabled: glass_on,
            display_saturation_bits: self.app.theme.display_saturation.to_bits(),
            system_is_dark: self.app.theme.system_is_dark,
            density: self.app.theme.density,
            text_size_percent: self.app.theme.text_size_percent,
            glass_alpha,
            nexusglass_surface_wash: self.app.theme.nexusglass_surface_wash,
            accent,
            opacity_floor_q,
            ui_style: self.app.theme.ui_style,
            workspace_layout: self.app.theme.workspace_layout,
            instrument_style_override: self.app.theme.instrument_style_override,
            os_reduced_motion,
            os_reduced_transparency: self.app.theme.os_reduced_transparency,
            on_battery,
            window_focused: self.window_focused,
        };
        let (meta, win_bg) = if let Some((cached_sig, cached_meta, cached_win_bg)) =
            &self.cached_theme_state
            && *cached_sig == theme_sig
        {
            (cached_meta.clone(), *cached_win_bg)
        } else {
            // Tokens first: the accent (a signature field) derives from them.
            let (tokens, spec) = resolve_theme_tokens(
                &self.app.theme,
                opacity_floor_q,
                os_reduced_motion,
                on_battery,
                self.window_focused,
            );
            crate::liquid::set_focus_ring_color(&self.egui_ctx, tokens.focus_ring);
            crate::liquid::set_focus_ring_color(&self.popout_egui_ctx, tokens.focus_ring);
            crate::desktop_views::publish_ui_style(&self.egui_ctx, spec.style, tokens);
            crate::desktop_views::publish_ui_style(&self.popout_egui_ctx, spec.style, tokens);
            self.style_tokens = tokens;
            self.style_spec = spec;
            accent = self.active_accent_color32();
            theme_sig.accent = accent;
            let meta = self.app.theme.active_preset_metadata();
            let is_dark = meta.is_dark || self.app.theme.display_mode.forces_dark_appearance();
            let mut visuals = if is_dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let (win_wash, card_wash) =
                crate::theme::glass_washes(is_dark, self.app.theme.nexusglass_surface_wash);
            let (win_alpha, card_alpha) = if glass_on {
                let raw_win = (win_wash * 255.0).round().clamp(0.0, 255.0) as u8;
                let soft_washi = !is_dark
                    && spec.manifest.ambient_accent
                        == crate::style::AmbientChromeAccent::SakuraBlossomCorner;
                let win_min = if soft_washi { 238 } else { 0 };
                let card_alpha = if spec.surface.card_surface_policy
                    == crate::style::CardSurfacePolicy::OpaqueCards
                {
                    255
                } else {
                    let raw_card = (card_wash * 255.0).round().clamp(0.0, 255.0) as u8;
                    // Keep vibrancy on the sidebar/backdrop while keeping content cards calm and readable.
                    let min_card = if is_dark { 222 } else { 236 };
                    raw_card.max(min_card)
                };
                // Luminance floor: never let the window surface drop below the wallpaper floor.
                (raw_win.max(opacity_floor_q).max(win_min), card_alpha)
            } else {
                (255, 255)
            };
            let win_bg = if let Some(bg) = self.app.theme.display_mode.window_background_srgb() {
                let c = srgb_rgba_to_color32(bg);
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), win_alpha)
            } else {
                let t = tokens.shell_window_fill;
                Color32::from_rgba_unmultiplied(t.r(), t.g(), t.b(), win_alpha)
            };
            let surf_rgb = self
                .app
                .theme
                .apply_display_saturation(meta.surface_bg_srgb);
            let surf_col = Color32::from_rgba_unmultiplied(
                (surf_rgb[0] * 255.0).round().clamp(0.0, 255.0) as u8,
                (surf_rgb[1] * 255.0).round().clamp(0.0, 255.0) as u8,
                (surf_rgb[2] * 255.0).round().clamp(0.0, 255.0) as u8,
                card_alpha,
            );
            let control_fill = stepped_control_fill(surf_col, is_dark);
            let faint_alpha = if glass_on { card_alpha.max(28) } else { 215 };
            let faint_col = Color32::from_rgba_unmultiplied(
                surf_col.r(),
                surf_col.g(),
                surf_col.b(),
                faint_alpha,
            );
            let hover_col = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 42);
            let active_col =
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 72);
            visuals.panel_fill = win_bg;
            visuals.window_fill = if glass_on {
                Color32::from_rgba_unmultiplied(
                    win_bg.r(),
                    win_bg.g(),
                    win_bg.b(),
                    win_bg.a().max(225),
                )
            } else {
                win_bg
            };
            visuals.extreme_bg_color = surf_col;
            visuals.faint_bg_color = faint_col;
            visuals.code_bg_color = surf_col;
            visuals.widgets.noninteractive.bg_fill = surf_col;
            visuals.widgets.inactive.bg_fill = control_fill;
            visuals.widgets.inactive.weak_bg_fill = control_fill;
            visuals.slider_trailing_fill = true;
            visuals.widgets.hovered.bg_fill = hover_col;
            visuals.widgets.active.bg_fill = active_col;
            visuals.widgets.open.bg_fill = control_fill;
            visuals.selection.bg_fill =
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 64);
            visuals.selection.stroke = Stroke::new(1.0, accent);
            // Already saturation-adjusted and contrast-solved by the token resolver.
            visuals.hyperlink_color = self.style_tokens.text_accent;
            if meta.is_specular_enabled {
                let spec_alpha = (meta.specular_intensity.clamp(0.1, 1.0) * 24.0) as u8;
                let border_col = if is_dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, spec_alpha)
                } else {
                    Color32::from_rgba_unmultiplied(15, 23, 42, spec_alpha)
                };
                visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border_col);
            }
            if matches!(
                spec.geometry.border_mode,
                crate::style::BorderMode::RuleBottom | crate::style::BorderMode::AeroGlass
            ) {
                visuals.widgets.noninteractive.bg_stroke =
                    Stroke::new(spec.geometry.hairline_width.max(0.5), tokens.border);
            }
            let strong_fg = if is_dark {
                Color32::from_rgb(255, 255, 255)
            } else {
                Color32::from_rgb(9, 14, 26)
            };
            let primary_fg = tokens.shell_text_primary;
            let weak_fg = tokens.shell_text_secondary;
            visuals.override_text_color = None;
            visuals.weak_text_color = Some(weak_fg);
            visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, primary_fg);
            visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, primary_fg);
            visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, strong_fg);
            visuals.widgets.active.fg_stroke = Stroke::new(2.0, strong_fg);
            visuals.widgets.open.fg_stroke = Stroke::new(1.0, primary_fg);
            visuals.widgets.inactive.bg_stroke = Stroke::new(
                1.0,
                if is_dark {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 34)
                } else {
                    Color32::from_rgba_unmultiplied(15, 23, 42, 32)
                },
            );
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
            visuals.widgets.active.bg_stroke = Stroke::new(1.5, accent);
            let kde_scheme = self.app.theme.kde_scheme();
            crate::desktop_views::apply_kde_scheme_to_visuals(&mut visuals, kde_scheme.as_ref());
            crate::desktop_views::publish_kde_scheme(ui.ctx(), kde_scheme);
            ui.ctx().set_theme(if is_dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            let density = self.app.theme.density;
            // `os_reduced_motion` is a signature field, so this runs only when it changes
            // (or another theme input does), and covers both the dark and light styles.
            let animation_time = if os_reduced_motion {
                0.0
            } else {
                egui::Style::default().animation_time
            };
            ui.ctx().all_styles_mut(|style| {
                crate::theme::spacing::apply_to_style(style, density);
                style.animation_time = animation_time;
                style.spacing.scroll.dormant_handle_opacity = 0.45;
                style.spacing.scroll.dormant_background_opacity = 0.15;
                style.visuals = visuals.clone();
            });
            ui.set_style(ui.ctx().global_style());
            ui.ctx().set_zoom_factor(
                (f32::from(self.app.theme.text_size_percent) / 100.0)
                    * meta.font_size_multiplier.clamp(0.75, 2.0),
            );
            self.cached_theme_state = Some((theme_sig, meta.clone(), win_bg));
            (meta, win_bg)
        };

        let health_summary = self.health_report();

        if glass_on {
            let vp_rect = ui.ctx().viewport_rect();
            let scale = ui.ctx().pixels_per_point();
            let surf_rgb = self
                .app
                .theme
                .apply_display_saturation(meta.surface_bg_srgb);
            let mut uniforms = GpuNexusGlassUniforms::from_params(
                [vp_rect.width(), vp_rect.height()],
                scale,
                10.0,
                active_dark,
                self.latest_backdrop_frame.is_some(),
                self.app.theme.nexusglass_params(),
                surf_rgb,
            );
            if let Some(frame) = &self.latest_backdrop_frame {
                uniforms.uv_rect = frame.uv_rect;
            }
            ui.ctx()
                .layer_painter(egui::LayerId::background())
                .add(Callback::new_paint_callback(
                    vp_rect,
                    NexusGlassPaintCallback {
                        format: self.target_format,
                        uniforms,
                        backdrop: self.latest_backdrop_frame.clone(),
                    },
                ));
        }

        // Unified frameless top toolbar: sidebar toggle, view title, (Bento) telemetry pills,
        // health dot, command palette pill, quick actions, quick style & theme popover.
        // Always the luminance-floored window surface, never transparent over the wallpaper.
        let top_bar_fill = win_bg;
        let layout = crate::style::WorkspaceLayout::InstrumentConsole;
        let is_bento = false;
        let style_spec = self.style_spec;
        let style_tokens = self.style_tokens;
        let top_bar_margin = if cfg!(any(target_os = "windows", target_os = "linux")) {
            egui::Margin {
                left: SPACE_MD as i8,
                right: 4,
                top: 4,
                bottom: 4,
            }
        } else {
            egui::Margin::symmetric(SPACE_MD as i8, 4)
        };
        let active_title: String = if self.active_view == GuiView::Dest(Destination::Summary) {
            self.page_library
                .entries()
                .into_iter()
                .find(|e| e.id == self.active_page)
                .map_or_else(|| "Dashboard".to_string(), |e| e.title)
        } else if self.active_view == GuiView::Dest(Destination::Settings) {
            "Settings".to_string()
        } else {
            self.active_view.title().to_string()
        };
        let cpu_now = metric_value(&self.snapshot.system.cpu_percent);
        let mem_now = metric_value(&self.snapshot.system.mem_used_percent);
        let temp_now = metric_value(&self.snapshot.hardware_telemetry.thermals.max_die_celsius);
        let reduced_motion = os_reduced_motion;
        let mut appearance_outcome = crate::desktop_views::QuickAppearanceOutcome::default();
        let mut toolbar_page_action: Option<PageMenuAction> = None;
        egui::Panel::top("nexus_top_toolbar")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(top_bar_fill)
                    .inner_margin(top_bar_margin),
            )
            .exact_size(toolbar_height(layout))
            .resizable(false)
            .show(ui, |ui| {
                let toolbar_rect = ui.max_rect().expand2(Vec2::new(SPACE_MD, 4.0));
                crate::style_painters::paint_toolbar_chrome(
                    ui.painter(),
                    toolbar_rect,
                    style_spec,
                    &style_tokens,
                );
                let header_sp =
                    crate::style_painters::SurfacePainter::new(style_spec, &style_tokens);
                ui.painter()
                    .extend(header_sp.header_accent_shapes(toolbar_rect));
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                let top_drag_resp = ui.interact(
                    ui.max_rect().expand2(Vec2::new(SPACE_MD, 4.0)),
                    ui.scope_id().with("nexus_top_toolbar_drag"),
                    egui::Sense::click_and_drag(),
                );
                // macOS: the transparent titlebar overlays the toolbar, so the
                // background is a drag handle and the traffic lights need room.
                #[cfg(target_os = "macos")]
                let top_drag_resp = ui.interact(
                    ui.max_rect().expand2(Vec2::new(SPACE_MD, SPACE_SM)),
                    ui.scope_id().with("nexus_top_toolbar_drag"),
                    egui::Sense::click_and_drag(),
                );
                ui.horizontal_centered(|ui| {
                    #[cfg(target_os = "macos")]
                    ui.add_space(MACOS_TRAFFIC_LIGHT_INSET);
                    let header_fg = if style_spec.surface.luna_header_gradient {
                        style_tokens.classic_header_fg
                    } else {
                        style_tokens.text_primary
                    };
                    // Sidebar collapse (Instrument Console) / pin (Bento Studio) toggle.
                    // Hidden on TopConsoleNav, which has no left sidebar to collapse.
                    if style_spec.manifest.shell_archetype != ShellArchetype::TopConsoleNav {
                        let (toggle_rect, toggle_resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                        let toggle_tip = if is_bento {
                            if self.sidebar_pinned {
                                "Unpin sidebar"
                            } else {
                                "Pin sidebar open"
                            }
                        } else if self.sidebar_user_collapsed {
                            "Expand sidebar"
                        } else {
                            "Collapse sidebar to icons"
                        };
                        let toggle_resp = toggle_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(toggle_tip);
                        toggle_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, toggle_tip)
                        });
                        paint_sidebar_toggle_glyph(
                            ui,
                            toggle_rect,
                            &toggle_resp,
                            header_fg,
                            &style_tokens,
                        );
                        if toggle_resp.clicked() {
                            if is_bento {
                                self.sidebar_pinned = !self.sidebar_pinned;
                            } else {
                                self.sidebar_user_collapsed = !self.sidebar_user_collapsed;
                            }
                        }
                        ui.add_space(SPACE_XS);
                    }
                    let title_text = if is_bento {
                        format!("Nexus › {active_title}")
                    } else if style_spec.manifest.ambient_accent
                        == crate::style::AmbientChromeAccent::CyberChamferStrip
                    {
                        format!("NEXUS // {active_title}")
                    } else if style_spec.manifest.ambient_accent
                        == crate::style::AmbientChromeAccent::BrassRivets
                    {
                        format!("NEXUS · {active_title}")
                    } else {
                        active_title.clone()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(title_text)
                                .font(crate::theme::spacing::font_semibold(TEXT_SECTION))
                                .color(header_fg),
                        )
                        .selectable(false)
                        .truncate(),
                    );
                    if is_bento {
                        ui.add_space(SPACE_MD);
                        let load_text = toolbar_load_text(cpu_now, mem_now);
                        if telemetry_pill(ui, &load_text, &style_tokens, style_spec)
                            .on_hover_text("Open CPU and memory telemetry in Performance")
                            .clicked()
                        {
                            self.navigate_to_perf_subtab(PerfSubTab::Cpu);
                        }
                        if let Some(temp_text) = toolbar_temp_text(temp_now)
                            && telemetry_pill(ui, &temp_text, &style_tokens, style_spec)
                                .on_hover_text("Open Thermals in Performance")
                                .clicked()
                        {
                            self.navigate_to_perf_subtab(PerfSubTab::Thermals);
                        }
                    }
                    ui.add_space(SPACE_SM);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        #[cfg(any(target_os = "windows", target_os = "linux"))]
                        {
                            let is_maximized =
                                self.window.as_ref().is_some_and(|w| w.is_maximized());
                            let close_tip = if self.tray.is_some() && self.auto_exit_ms.is_none() {
                                "Close to tray"
                            } else {
                                "Close"
                            };
                            let (min_resp, max_resp, close_resp) =
                                crate::shell::archetypes::render_caption_controls(
                                    ui,
                                    is_maximized,
                                    active_dark,
                                    header_fg,
                                    close_tip,
                                );
                            ui.add_space(SPACE_SM);

                            let strip_rect = min_resp.rect.union(close_resp.rect);
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::unique("nexus_win_caption_rect"),
                                    strip_rect,
                                );
                            });

                            if min_resp.clicked()
                                && let Some(win) = &self.window
                            {
                                win.set_minimized(true);
                            }
                            if max_resp.clicked()
                                && let Some(win) = &self.window
                            {
                                win.set_maximized(!win.is_maximized());
                            }
                            if close_resp.clicked() {
                                if self.tray.is_some() && self.auto_exit_ms.is_none() {
                                    let win_opt = self.window.clone();
                                    self.mark_prefs_dirty();
                                    self.flush_prefs_if_dirty(true);
                                    self.window_visible = false;
                                    self.hidden_since = Some(Instant::now());
                                    self.hidden_trimmed = false;
                                    self.sync_cadence_lease();
                                    if let Some(win) = win_opt {
                                        win.set_visible(false);
                                    }
                                } else if self.quit_allowed() {
                                    self.pending_quit = true;
                                }
                            }
                        }

                        // Quick Style & Theme popover (rightmost, left of the caption buttons).
                        let out = crate::desktop_views::draw_quick_appearance_popover(
                            ui,
                            &mut self.app.theme,
                            &mut self.color_wheel,
                            &mut self.last_tint_mode,
                            accent,
                            reduced_motion,
                        );
                        appearance_outcome.changed |= out.changed;
                        appearance_outcome.open_settings |= out.open_settings;

                        // Quick actions: the former "More Features" items plus page actions.
                        let actions_btn = egui::Button::new(
                            RichText::new("     Actions").font(FontId::proportional(13.0)),
                        )
                        .min_size(Vec2::new(0.0, 26.0));
                        let (actions_resp, _) =
                            egui::containers::menu::MenuButton::from_button(actions_btn).ui(ui, |ui| {
                            let gm_label = if self.gaming_mode.active {
                                "Gaming Mode: ON"
                            } else {
                                "Gaming Mode"
                            };
                            if ui
                                .button(gm_label)
                                .on_hover_text(
                                    "Gaming Mode: pause background shaders and throttle background hogs for maximum frame rate",
                                )
                                .clicked()
                            {
                                self.toggle_gaming_mode();
                                ui.close();
                            }
                            let popout_on = self.show_popout_overlay
                                && self.app.theme.popout_mode != PopoutMode::Off;
                            let popout_lbl = if popout_on {
                                "Dock Popout (On Desktop)"
                            } else {
                                "Launch Popout Window"
                            };
                            if ui
                                .button(popout_lbl)
                                .on_hover_text(
                                    "Open or close the independent floating .nexusskin desktop mini-monitor window",
                                )
                                .clicked()
                            {
                                self.toggle_popout_mode();
                                ui.close();
                            }
                            if ui
                                .button("Optimize Memory (dry run)")
                                .on_hover_text(
                                    "Identify heavy memory consumers eligible for background working-set trim",
                                )
                                .clicked()
                            {
                                self.optimize_memory_dry_run();
                                ui.close();
                            }
                            if ui
                                .button("Fullscreen Screensaver (F12)")
                                .on_hover_text(
                                    "Launch fullscreen 3D Vector Tunnel telemetry screensaver (F12)",
                                )
                                .clicked()
                            {
                                self.screensaver_active = true;
                                self.screensaver_last_pointer_activity = Instant::now();
                                ui.close();
                            }
                            if ui
                                .button(format!(
                                    "Text Zoom: {}%",
                                    self.app.theme.text_size_percent
                                ))
                                .on_hover_text("Cycle interface text zoom scale (100% - 200%)")
                                .clicked()
                            {
                                let pct = if self.app.theme.text_size_percent >= 200 {
                                    self.app.theme.text_size_percent = 100;
                                    100
                                } else {
                                    self.app.theme.increase_text_size()
                                };
                                ui.ctx().set_zoom_factor(
                                    (f32::from(pct) / 100.0)
                                        * meta.font_size_multiplier.clamp(0.75, 2.0),
                                );
                                prefs_dirty = true;
                            }
                            if self.active_view == GuiView::Dest(Destination::Summary) {
                                ui.separator();
                                let editing = self.page_editor.is_editing();
                                if ui
                                    .button(if editing {
                                        "Finish editing page"
                                    } else {
                                        "Edit page"
                                    })
                                    .on_hover_text("Add, reorder, remove, or configure tiles on this page")
                                    .clicked()
                                {
                                    self.toggle_page_edit();
                                    ui.close();
                                }
                                ui.menu_button("Page actions", |ui| {
                                    let id = self.active_page.clone();
                                    toolbar_page_action = self.page_actions_menu(ui, &id, true);
                                });
                            }
                        });
                        let actions_resp = actions_resp.on_hover_text(
                            "Quick actions: gaming mode, popout, optimize memory, screensaver, text zoom, page actions",
                        );
                        let icon_rect = Rect::from_center_size(
                            Pos2::new(actions_resp.rect.left() + 15.0, actions_resp.rect.center().y),
                            Vec2::splat(14.0),
                        );
                        crate::liquid::draw_settings_icon(
                            ui.painter(),
                            icon_rect,
                            crate::liquid::SettingsIcon::Sparkles,
                            ui.visuals().text_color(),
                        );
                        if actions_resp.has_focus() {
                            crate::style_painters::draw_focus_ring(
                                ui.painter(),
                                actions_resp.rect,
                                6.0,
                                &style_tokens,
                            );
                        }

                        // Command palette trigger pill.
                        let palette_label = if cfg!(target_os = "macos") {
                            "Cmd+K"
                        } else {
                            "Ctrl+K"
                        };
                        let palette_r = style_spec.geometry.pill_radius.clamp(0.0, 13.0) as u8;
                        let palette_resp = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("Search  {palette_label}"))
                                        .font(FontId::proportional(12.5))
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .corner_radius(CornerRadius::same(palette_r))
                                .min_size(Vec2::new(0.0, 26.0)),
                            )
                            .on_hover_text(format!(
                                "Open the command palette: go to any view or run an action ({palette_label})"
                            ));
                        if palette_resp.has_focus() {
                            crate::style_painters::draw_focus_ring(
                                ui.painter(),
                                palette_resp.rect,
                                f32::from(palette_r),
                                &style_tokens,
                            );
                        }
                        if palette_resp.clicked() {
                            self.command_palette_open = !self.command_palette_open;
                            self.command_palette_query.clear();
                        }

                        // Compact health status: dot + concise text, no loud badge.
                        ui.add_space(SPACE_XS);
                        let h_word = match health_summary.overall_level {
                            HealthLevel::Excellent => "Optimal",
                            HealthLevel::Good => "Good",
                            HealthLevel::Fair => "Fair",
                            HealthLevel::Poor => "Degraded",
                            HealthLevel::Critical => "Critical",
                        };
                        let h_col = if style_spec.widgets.meter_variant
                            == crate::style::MeterVariant::HairlineProgress
                            && matches!(
                                health_summary.overall_level,
                                HealthLevel::Excellent | HealthLevel::Good
                            ) {
                            style_tokens.signal_accent
                        } else {
                            health_level_hig_color(ui, health_summary.overall_level)
                        };
                        let status_fg = if style_spec.surface.luna_header_gradient {
                            style_tokens.classic_header_fg
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{h_word} · {:.0}",
                                        health_summary.overall_score
                                    ))
                                    .font(FontId::proportional(12.5))
                                    .color(status_fg),
                                )
                                .selectable(false),
                            )
                            .on_hover_text("System health score");
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_rect.center(), 4.0, h_col);
                    });
                });
                #[cfg(any(target_os = "windows", target_os = "linux"))]
                if let Some(win) = &self.window {
                    if top_drag_resp.double_clicked_by(egui::PointerButton::Primary) {
                        win.set_maximized(!win.is_maximized());
                    } else if top_drag_resp.drag_started_by(egui::PointerButton::Primary)
                        && win_resize_dir.is_none()
                        && !ui.ctx().any_popup_open()
                    {
                        let _ = win.drag_window();
                    }
                }
                #[cfg(target_os = "macos")]
                if let Some(win) = &self.window
                    && top_drag_resp.drag_started_by(egui::PointerButton::Primary)
                    && !ui.ctx().any_popup_open()
                {
                    let _ = win.drag_window();
                }
            });
        // Same write path as the Settings appearance controls: mutate `self.app.theme`,
        // then mark prefs dirty (flushed by the frame's `prefs_dirty` handling).
        if appearance_outcome.changed {
            prefs_dirty = true;
        }
        if appearance_outcome.open_settings {
            self.settings_tab = SettingsTab::StyleAndTheme;
            self.active_view = GuiView::Dest(Destination::Settings);
            self.platform_cache
                .ensure_loaded_sync_for_view(self.active_view);
        }
        if let Some(action) = toolbar_page_action {
            self.apply_page_menu_action(action);
        }

        // Quiet Bottom Health Strip
        let rt_state = self
            .auto_runtime_shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        egui::Panel::bottom("nexus_status_bar")
            .exact_size(UTILITY_STATUS_BAR_H)
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(win_bg)
                    .inner_margin(egui::Margin {
                        left: SPACE_MD as i8,
                        right: SPACE_MD as i8,
                        top: SPACE_XS as i8,
                        bottom: SPACE_SM as i8,
                    }),
            )
            .show(ui, |ui| {
                let status_text = format_status_bar_text(
                    &self.snapshot,
                    self.platform_cache.primary_ip.as_deref(),
                    rt_state.recent_alerts.len(),
                    &self.action_status,
                );
                render_shell_utility_bar(ui, &status_text, style_spec, &style_tokens);
            });

        // Left 4-Section Grouped macOS Sidebar (navigation + pinned bottom footer)
        let unfocused_dim = if self.window_focused {
            0.0
        } else {
            style_spec.surface.unfocused_chrome_dim.clamp(0.0, 1.0)
        };
        let sidebar_alpha = if glass_on {
            let base =
                (crate::theme::glass_bar_wash(active_dark, self.app.theme.nexusglass_surface_wash)
                    * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            let boost = (unfocused_dim * 42.0).round() as u8;
            let soft_washi = !active_dark
                && style_spec.manifest.ambient_accent
                    == crate::style::AmbientChromeAccent::SakuraBlossomCorner;
            let min_washi_sidebar = if soft_washi { 226 } else { 0 };
            base.saturating_add(boost)
                .max(opacity_floor_q)
                .max(min_washi_sidebar)
        } else {
            255
        };
        let sidebar_base = if self.app.theme.display_mode == DisplayMode::Color {
            style_tokens.shell_sidebar_fill
        } else {
            win_bg
        };
        let sidebar_fill = Color32::from_rgba_unmultiplied(
            sidebar_base.r(),
            sidebar_base.g(),
            sidebar_base.b(),
            sidebar_alpha,
        );
        let chrome_accent = if self.app.theme.display_mode == DisplayMode::Color {
            style_tokens.chrome_accent
        } else {
            accent
        };
        let viewport_rect = ui.ctx().viewport_rect();
        let viewport_w = viewport_rect.width();
        let radar_device_open = self.active_view == GuiView::WirelessRadar
            && self.platform_cache.selected_lan_host_ip.is_some();
        let proc_slide_open = self.app.process_table.inspector_open && !radar_device_open;
        let shell_layout = compute_shell_layout(&ShellFrameRequest {
            spec: style_spec,
            active_view: self.active_view,
            viewport_rect,
            sidebar_collapsed: self.sidebar_user_collapsed,
            slideover_width: if proc_slide_open || radar_device_open {
                DEFAULT_SLIDEOVER_W
            } else {
                0.0
            },
        });
        let archetype = shell_layout.archetype;
        let _ = (
            shell_layout.nav_rect,
            shell_layout.sub_nav_rect,
            shell_layout.utility_bar_rect,
            shell_layout.content_rect,
        );
        let mut page_click: Option<crate::pages::model::PageId> = None;
        let mut sidebar_action: Option<PageMenuAction> = None;

        if archetype == ShellArchetype::TopConsoleNav {
            let nav_resp = egui::Panel::top("nexus_top_console_nav")
                .frame(
                    egui::Frame::side_top_panel(ui.style())
                        .fill(sidebar_fill)
                        .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_XS as i8)),
                )
                .show(ui, |ui| {
                    crate::style_painters::paint_toolbar_chrome(
                        ui.painter(),
                        ui.max_rect().expand2(Vec2::new(SPACE_MD, SPACE_XS)),
                        style_spec,
                        &style_tokens,
                    );
                    if let Some(next_view) = render_top_console_nav(
                        ui,
                        self.active_view,
                        style_spec,
                        &style_tokens,
                        os_reduced_motion,
                    ) {
                        self.active_view = next_view;
                        self.platform_cache.ensure_loaded_sync_for_view(next_view);
                    }
                });
            self.sidebar_last_rect = Some(nav_resp.response.rect);
        } else {
            // Sidebar choreography: target width from layout + state, smoothed by a critically
            // damped spring (snaps under reduced motion). Narrow windows (< 960 px) collapse to 58 px.
            let pointer_over_sidebar = self.sidebar_last_rect.is_some_and(|r| {
                ui.ctx()
                    .pointer_hover_pos()
                    .is_some_and(|p| r.expand(2.0).contains(p))
            });
            // Keep Bento expanded while a popup (page context menu) is open from it.
            let sidebar_hovered = pointer_over_sidebar
                || (is_bento
                    && self.sidebar_anim_w > SIDEBAR_RAIL_W + 1.0
                    && ui.ctx().any_popup_open());
            let raw_target_w = sidebar_target_width(
                layout,
                self.active_view == GuiView::Dest(Destination::Settings),
                viewport_w,
                self.sidebar_user_collapsed,
                sidebar_hovered,
                self.sidebar_pinned,
            );
            let target_w = if shell_layout.collapsed_to_rail || raw_target_w <= SIDEBAR_RAIL_W {
                shell_layout.rail_width.max(ARCHETYPE_RAIL_W)
            } else {
                raw_target_w
            };
            let dt = ui.input(|i| i.stable_dt);
            self.sidebar_anim_w = crate::style_painters::critically_damped_step(
                self.sidebar_anim_w,
                &mut self.sidebar_anim_v,
                target_w,
                dt,
                SIDEBAR_WIDTH_OMEGA,
                os_reduced_motion,
            );
            if (self.sidebar_anim_w - target_w).abs() < 0.25 {
                self.sidebar_anim_w = target_w;
                self.sidebar_anim_v = 0.0;
            } else {
                ui.ctx().request_repaint();
            }
            let sidebar_w = self.sidebar_anim_w.round();
            let rail = sidebar_w < SIDEBAR_RAIL_CONTENT_BELOW;
            let floating = archetype == ShellArchetype::FloatingSidebar && !rail;
            let float_inset: i8 = style_spec.geometry.sidebar_inset.round().clamp(6.0, 14.0) as i8;
            let row_pad: f32 = 6.0;
            let row_radius = if floating {
                crate::style::GeometrySpec::inner_radius(style_spec.geometry.panel_radius, row_pad)
            } else {
                style_spec.geometry.control_radius
            };
            let sp = crate::style_painters::SurfacePainter::new(style_spec, &style_tokens);
            let sidebar_frame = if floating {
                egui::Frame::new()
                    .fill(sidebar_fill)
                    .inner_margin(egui::Margin::same(row_pad as i8))
                    .outer_margin(egui::Margin::same(float_inset))
                    .corner_radius(CornerRadius::same(
                        style_spec.geometry.panel_radius.clamp(0.0, 255.0) as u8,
                    ))
                    .stroke(Stroke::new(
                        style_spec.geometry.hairline_width.max(0.5),
                        style_tokens.border,
                    ))
                    .shadow(sp.surface_tinted_shadow(
                        [0, 2],
                        14,
                        if active_dark { 0.28 } else { 0.12 },
                    ))
            } else {
                egui::Frame::side_top_panel(ui.style())
                    .fill(sidebar_fill)
                    .inner_margin(if rail {
                        egui::Margin::symmetric(8, 12)
                    } else {
                        egui::Margin::symmetric(10, 12)
                    })
            };
            let row_style = SidebarRowStyle {
                spec: style_spec,
                tokens: &style_tokens,
                radius: row_radius,
                rail,
            };
            let sidebar_resp = egui::Panel::left("nexus_sidebar")
                .frame(sidebar_frame)
                .exact_size(sidebar_w)
                .resizable(false)
                .show_separator_line(
                    !floating
                        && style_spec.geometry.border_mode != crate::style::BorderMode::RuleBottom,
                )
                .show(ui, |ui| {
                    let chrome_rect = if archetype == ShellArchetype::HardwareRack {
                        ui.max_rect()
                            .expand2(Vec2::new(if rail { 6.0 } else { 8.0 }, 10.0))
                    } else {
                        ui.max_rect()
                    };
                    paint_sidebar_archetype_chrome(
                        ui.painter(),
                        chrome_rect,
                        style_spec,
                        &style_tokens,
                    );
                    egui::Panel::bottom("nexus_sidebar_footer")
                        .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT).inner_margin(
                            egui::Margin {
                                left: 0,
                                right: 0,
                                top: SPACE_SM as i8,
                                bottom: if floating { 0 } else { SPACE_SM as i8 },
                            },
                        ))
                        .show(ui, |ui| {
                            let settings_selected =
                                self.active_view == GuiView::Dest(Destination::Settings);
                            if render_settings_entry_button(
                                ui,
                                settings_selected,
                                rail,
                                chrome_accent,
                                style_spec,
                                &style_tokens,
                            )
                            .clicked()
                            {
                                self.active_view = GuiView::Dest(Destination::Settings);
                                self.platform_cache
                                    .ensure_loaded_sync_for_view(self.active_view);
                            }
                        });

                    let nav_height = (ui.available_height() - 6.0).max(120.0);
                    egui::ScrollArea::vertical()
                        .id_salt("nav_scroll")
                        .max_height(nav_height)
                        .show(ui, |ui| {
                            // PAGES section (PR 7): shown once the user has a page other than the
                            // Dashboard, or the Dashboard is hidden. With the Dashboard alone the
                            // sidebar is unchanged.
                            let entries = self.page_library.entries();
                            let visible: Vec<_> = entries.iter().filter(|e| !e.hidden).collect();
                            let show_pages = !(visible.len() == 1 && visible[0].is_dashboard());
                            let dashboard_id = crate::pages::model::PageId(
                                crate::pages::store::DASHBOARD_PAGE_ID.to_string(),
                            );
                            if show_pages {
                                if !rail {
                                    sidebar_section_title(ui, "Pages");
                                }
                                for entry in &visible {
                                    let selected = self.active_view
                                        == GuiView::Dest(Destination::Summary)
                                        && self.active_page == entry.id;
                                    let icon = if entry.is_dashboard() {
                                        crate::rail_icons::rail_icon_for_view(GuiView::Dest(
                                            Destination::Summary,
                                        ))
                                    } else {
                                        crate::rail_icons::RailIcon::Page
                                    };
                                    let resp = sidebar_nav_row(
                                        ui,
                                        &entry.title,
                                        icon,
                                        selected,
                                        chrome_accent,
                                        row_style,
                                    );
                                    if resp.clicked() {
                                        page_click = Some(entry.id.clone());
                                    }
                                    resp.context_menu(|ui| {
                                        if let Some(a) = self.page_actions_menu(ui, &entry.id, true)
                                        {
                                            sidebar_action = Some(a);
                                        }
                                    });
                                }
                                ui.add_space(SPACE_SM);
                            }
                            for (sec_idx, (section_title, views)) in
                                GuiView::SIDEBAR_SECTIONS.iter().enumerate()
                            {
                                if rail {
                                    if sec_idx > 0 {
                                        ui.add_space(SPACE_XS);
                                        ui.separator();
                                        ui.add_space(SPACE_XS);
                                    }
                                } else {
                                    if sec_idx > 0 {
                                        ui.add_space(SPACE_SM);
                                    }
                                    sidebar_section_title(ui, section_title);
                                }
                                for &nav in *views {
                                    let is_page_host = nav == GuiView::Dest(Destination::Summary);
                                    if is_page_host && show_pages {
                                        continue;
                                    }
                                    let selected = self.active_view == nav;
                                    // The page host row shows the Dashboard page's title, so a
                                    // rename shows even when it is the only page.
                                    let title = if is_page_host {
                                        entries
                                            .iter()
                                            .find(|e| e.is_dashboard())
                                            .map_or(nav.title(), |e| e.title.as_str())
                                    } else {
                                        nav.title()
                                    };
                                    let resp = sidebar_nav_row(
                                        ui,
                                        title,
                                        crate::rail_icons::rail_icon_for_view(nav),
                                        selected,
                                        chrome_accent,
                                        row_style,
                                    );
                                    if is_page_host {
                                        resp.context_menu(|ui| {
                                            if let Some(a) =
                                                self.page_actions_menu(ui, &dashboard_id, true)
                                            {
                                                sidebar_action = Some(a);
                                            }
                                        });
                                        if resp.clicked() {
                                            page_click = Some(dashboard_id.clone());
                                        }
                                        continue;
                                    }
                                    if resp.clicked() {
                                        self.active_view = nav;
                                        self.platform_cache.ensure_loaded_sync_for_view(nav);
                                    }
                                }
                            }
                            ui.add_space(SPACE_XS);
                        });
                });
            if floating {
                let panel_rect = sidebar_resp.response.rect.shrink(float_inset as f32);
                ui.painter()
                    .extend(sp.floating_sidebar_rim_shapes(panel_rect));
            }
            self.sidebar_last_rect = Some(sidebar_resp.response.rect);
            if let Some(id) = page_click {
                self.request_open_page(id);
                if self.active_view == GuiView::Dest(Destination::Summary) {
                    self.platform_cache
                        .ensure_loaded_sync_for_view(GuiView::Dest(Destination::Summary));
                }
            }
            if let Some(action) = sidebar_action {
                self.apply_page_menu_action(action);
            }
        }

        // Right edit drawer (page settings or one tile) while the Dashboard page is in Editing.
        if self.active_view == GuiView::Dest(Destination::Summary)
            && self.page_editor.is_editing()
            && self.page_drawer.is_some()
        {
            self.draw_page_drawer(ui);
        }

        // Main Central Panel dispatching all 18 views, with the non-blocking right-hand
        // SlideoverHost docked cleanly inside the main content area (no modal backdrop).
        let central_frame = if self.active_view == GuiView::Dest(Destination::Summary) {
            let m = self.app.theme.density.page_margin(self.page_view.margin);
            egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::same(m as i8))
        } else {
            egui::Frame::central_panel(ui.style())
        };
        let slide_state_id = egui::Id::unique("nexus_process_slideover_state");
        let mut slide_state = ui
            .ctx()
            .data(|d| d.get_temp::<SlideoverState>(slide_state_id))
            .unwrap_or_default();
        slide_state.open = proc_slide_open || radar_device_open;
        let view_key = crate::widgets::motion::view_motion_key(self.active_view);
        let slide_cfg_base = SlideoverConfig {
            id_salt: slide_state_id,
            view_key,
            title: if radar_device_open {
                "Device Inspector"
            } else {
                "Process Inspector"
            },
            subtitle: None,
            width: DEFAULT_SLIDEOVER_W,
            tabs: if radar_device_open {
                &["Details", "Ports"]
            } else {
                &["Overview", "Controls"]
            },
            can_prev: false,
            can_next: false,
            spec: style_spec,
            tokens: &style_tokens,
            reduced_motion: os_reduced_motion,
        };
        let (slide_progress, _) =
            step_slideover_progress(ui.ctx(), &mut slide_state, &slide_cfg_base);

        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                let host_rect = ui.max_rect();
                let eff_slide_w = if slide_state.open || slide_progress > 0.001 {
                    slideover_effective_width(
                        host_rect.width(),
                        DEFAULT_SLIDEOVER_W,
                        slide_progress,
                    )
                } else {
                    0.0
                };
                let view_rect = Rect::from_min_max(
                    host_rect.min,
                    Pos2::new(
                        (host_rect.right() - eff_slide_w).max(host_rect.left()),
                        host_rect.bottom(),
                    ),
                );
                let mut view_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(view_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                view_ui.shrink_clip_rect(view_rect);
                {
                    let ui = &mut view_ui;
                    match self.active_view {
                GuiView::Dest(Destination::Summary) => self.draw_summary_view(ui, accent),
                GuiView::Dest(Destination::Performance) => self.draw_performance_view(ui, accent),
                GuiView::Dest(Destination::Processes) => {
                    if self.draw_processes_view(ui, accent) {
                        prefs_dirty = true;
                    }
                }
                GuiView::Dest(Destination::Services) => {
                    draw_services_view(
                        ui,
                        &mut self.platform_cache,
                        &mut self.action_status,
                        accent,
                    );
                }
                GuiView::Dest(Destination::Startup) => {
                    draw_startup_view(
                        ui,
                        &mut self.platform_cache,
                        &mut self.action_status,
                        accent,
                    );
                }
                GuiView::Dest(Destination::Connections) => {
                    draw_connections_view(
                        ui,
                        &mut self.platform_cache,
                        accent,
                        style_spec,
                        &style_tokens,
                        os_reduced_motion,
                    );
                }
                GuiView::WirelessRadar => {
                    draw_wireless_radar_view(
                        ui,
                        &mut self.platform_cache,
                        &self.wifi_async_slot,
                        &self.lan_async_slot,
                        accent,
                        style_spec,
                        &style_tokens,
                        os_reduced_motion,
                    );
                }
                GuiView::Dest(Destination::AppleSilicon) => {
                    self.draw_apple_silicon_view(ui, accent);
                }
                GuiView::Dest(Destination::DiskSpace) => self.draw_disk_space_view(ui, accent),
                GuiView::Dest(Destination::FlightRecorder) => {
                    self.draw_flight_recorder_view(ui, accent);
                }
                GuiView::Dest(Destination::Benchmarks) => self.draw_benchmarks_view(ui, accent),
                GuiView::Dest(Destination::SystemInfo) => {
                    if self.storage_inspector.is_empty() && !self.storage_inspector_loading {
                        self.storage_inspector_loading = true;
                        let slot = Arc::clone(&self.storage_inspector_slot);
                        std::thread::spawn(move || {
                            let data = collect_storage_inspector();
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(data);
                        });
                    }
                    if let Some((report, filename)) = draw_system_info_and_health_view(
                        ui,
                        &self.snapshot,
                        &mut self.platform_cache,
                        &self.storage_inspector,
                        &mut self.sysinfo_category,
                        &self.wifi_async_slot,
                        accent,
                    ) {
                        self.start_sysinfo_export(report, &filename);
                    }
                }
                GuiView::Dest(Destination::Users) => {
                    draw_users_view(ui, &mut self.platform_cache, accent);
                }
                GuiView::Dest(Destination::InstalledApps) => {
                    if draw_installed_apps_view(ui, &mut self.platform_cache, accent) {
                        prefs_dirty = true;
                    }
                }
                GuiView::Dest(Destination::Drivers) => {
                    draw_drivers_view(ui, &mut self.platform_cache, accent);
                }
                GuiView::Dest(Destination::PowerAndFreq) => {
                    let prev_sleep = self.sleep_preventing;
                    draw_power_and_freq_view(
                        ui,
                        &self.snapshot,
                        &mut self.sleep_preventing,
                        &mut self.perf_profiles,
                        &mut self.action_status,
                        accent,
                        style_spec,
                        &style_tokens,
                        os_reduced_motion,
                    );
                    if self.sleep_preventing != prev_sleep {
                        prefs_dirty = true;
                    }
                }
                GuiView::Dest(Destination::Settings) => {
                    let mut chrome_actions: Vec<ChromeAction> = Vec::new();
                    let mut chrome_dirty = false;
                    let mut rules_dirty = false;
                    let mut reset_confirmations = false;
                    let rate_ms = self.preferred_interval_ms;
                    let gaming_active = self.gaming_mode.active;
                    let popout_active =
                        self.show_popout_overlay && self.app.theme.popout_mode != PopoutMode::Off;
                    let skips_set = self.confirm_skips.any();
                    let snap = &self.snapshot;
                    let rules_engine = &mut self.rules_engine;
                    let mem_reclaim = &self.mem_reclaim;
                    let new_rule_pattern = &mut self.new_rule_pattern;
                    let new_rule_cpu_threshold = &mut self.new_rule_cpu_threshold;
                    let last_tint_mode = &mut self.last_tint_mode;
                    let mut replay_welcome = false;
                    let settings_dirty = {
                        let mut settings_ctx = SettingsViewCtx {
                            active_tab: &mut self.settings_tab,
                            theme: &mut self.app.theme,
                            color_wheel: &mut self.color_wheel,
                            saved_custom_presets: &mut self.saved_custom_presets,
                            preset_json_buf: &mut self.preset_json_buf,
                            quiet_hours: &mut self.quiet_hours,
                            autobalance: &mut self.autobalance,
                            idle_throttle: &mut self.idle_throttle,
                            automation_auto_execute: &mut self.automation_auto_execute,
                            alerts_cpu_thresh: &mut self.alerts_cpu_thresh,
                            alerts_mem_thresh: &mut self.alerts_mem_thresh,
                            alerts_temp_thresh: &mut self.alerts_temp_thresh,
                            alerts_disk_thresh: &mut self.alerts_disk_thresh,
                            alerts_webhook_buf: &mut self.alerts_webhook_buf,
                            runtime_state: &rt_state,
                            remote_server: &mut self.remote_server,
                            remote_allow_cgnat: &mut self.remote_allow_cgnat,
                            remote_advertise_bonjour: &mut self.remote_advertise_bonjour,
                            sensor_ai: &mut self.sensor_ai,
                            tokio_handle: self.tokio_rt.handle(),
                            status_out: &mut self.action_status,
                            replay_welcome: &mut replay_welcome,
                            accent,
                            popout_display: &mut |ui, theme, card| {
                                let (dirty, actions) = if card == "pop.popout" {
                                    draw_popout_card(ui, theme, popout_active, accent)
                                } else {
                                    draw_display_cadence_card(
                                        ui,
                                        theme,
                                        last_tint_mode,
                                        rate_ms,
                                        gaming_active,
                                        accent,
                                    )
                                };
                                chrome_dirty |= dirty;
                                chrome_actions.extend(actions);
                            },
                            automation_extra: &mut |ui, card| {
                                if card == "auto.confirm" {
                                    if draw_confirmations_card(ui, skips_set, accent) {
                                        reset_confirmations = true;
                                    }
                                } else if draw_watchdog_rules_card(
                                    ui,
                                    snap,
                                    rules_engine,
                                    mem_reclaim,
                                    new_rule_pattern,
                                    new_rule_cpu_threshold,
                                    accent,
                                ) {
                                    rules_dirty = true;
                                }
                            },
                            updates: &mut |ui| self.update.settings_controls(ui),
                        };
                        draw_settings_view(ui, &mut settings_ctx)
                    };
                    if replay_welcome {
                        self.welcome_tour.replay();
                    }
                    if reset_confirmations {
                        chrome_actions.push(ChromeAction::ResetConfirmations);
                    }
                    if settings_dirty || chrome_dirty || rules_dirty {
                        prefs_dirty = true;
                    }
                    if self.apply_chrome_actions(chrome_actions) {
                        prefs_dirty = true;
                    }
                }
                GuiView::Honesty => self.draw_honesty_view(ui, accent),
                    }
                }
                if (slide_state.open || slide_progress > 0.001) && radar_device_open {
                    let hosts: Vec<nexus_core::LanHostEntry> = self
                        .platform_cache
                        .lan_report
                        .as_ref()
                        .map(|r| r.hosts.clone())
                        .unwrap_or_default();
                    let sel_idx = self
                        .platform_cache
                        .selected_lan_host_ip
                        .as_deref()
                        .and_then(|ip| hosts.iter().position(|h| h.ip.as_str() == ip));
                    let sel_host = sel_idx.and_then(|i| hosts.get(i));
                    let prev_ip = sel_idx
                        .and_then(|i| i.checked_sub(1))
                        .and_then(|i| hosts.get(i))
                        .map(|h| h.ip.to_string());
                    let next_ip = sel_idx
                        .and_then(|i| hosts.get(i + 1))
                        .map(|h| h.ip.to_string());
                    let dev_sub = sel_host.map(|h| h.ip.to_string());
                    let dev_cfg = SlideoverConfig {
                        id_salt: slide_state_id,
                        view_key,
                        title: "Device Inspector",
                        subtitle: dev_sub.as_deref(),
                        width: DEFAULT_SLIDEOVER_W,
                        tabs: &["Details", "Ports"],
                        can_prev: prev_ip.is_some(),
                        can_next: next_ip.is_some(),
                        spec: style_spec,
                        tokens: &style_tokens,
                        reduced_motion: os_reduced_motion,
                    };
                    let slide_resp = show_slideover_in_rect(
                        ui,
                        host_rect,
                        &mut slide_state,
                        &dev_cfg,
                        |ui, active_tab| {
                            let Some(h) = sel_host else {
                                ui.label("Select a device on the radar map or list.");
                                return;
                            };
                            if active_tab == 0 {
                                egui::Grid::new("radar_device_facts")
                                    .num_columns(2)
                                    .striped(true)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        let row = |ui: &mut egui::Ui, k: &str, v: &str| {
                                            ui.label(
                                                RichText::new(k).color(style_tokens.text_secondary),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(v)
                                                        .font(FontId::monospace(TEXT_BODY)),
                                                )
                                                .selectable(true)
                                                .wrap(),
                                            );
                                            ui.end_row();
                                        };
                                        row(
                                            ui,
                                            "Hostname",
                                            if h.hostname.is_empty() {
                                                "—"
                                            } else {
                                                h.hostname.as_str()
                                            },
                                        );
                                        row(ui, "IP Address", h.ip.as_str());
                                        row(ui, "MAC", h.mac.as_deref().unwrap_or("—"));
                                        row(ui, "Vendor", h.vendor.as_deref().unwrap_or("—"));
                                        row(ui, "OS Guess", h.os_guess.as_deref().unwrap_or("—"));
                                        let lat = h.latency_ms.format_with_unit(1, "ms");
                                        row(ui, "Latency", &lat);
                                    });
                            } else if h.open_ports.is_empty() {
                                ui.label(
                                    RichText::new("No open TCP ports detected.")
                                        .color(style_tokens.text_muted),
                                );
                            } else {
                                for p in &h.open_ports {
                                    ui.horizontal_wrapped(|ui| {
                                        hig_status_pill(
                                            ui,
                                            &format!("{}/{}", p.port, p.protocol),
                                            accent,
                                        );
                                        ui.label(format!("{} {}", p.service, p.version));
                                    });
                                    ui.add_space(SPACE_XS);
                                }
                            }
                        },
                    );
                    if slide_resp.close_clicked {
                        self.platform_cache.selected_lan_host_ip = None;
                        slide_state.open = false;
                    }
                    if slide_resp.prev_clicked
                        && let Some(ip) = prev_ip
                    {
                        self.platform_cache.selected_lan_host_ip = Some(ip);
                    }
                    if slide_resp.next_clicked
                        && let Some(ip) = next_ip
                    {
                        self.platform_cache.selected_lan_host_ip = Some(ip);
                    }
                } else if slide_state.open || slide_progress > 0.001 {
                    self.proc_details.poll();
                    let sel_key = self
                        .app
                        .process_table
                        .selection
                        .primary()
                        .copied()
                        .or(self.app.process_table.selected_key);
                    let dossier = sel_key
                        .and_then(|k| self.app.process_table.inspect_process(&self.snapshot, k));
                    let prev_key = sel_key
                        .and_then(|k| self.app.process_table.adjacent_process_key(&self.snapshot, k, -1));
                    let next_key = sel_key
                        .and_then(|k| self.app.process_table.adjacent_process_key(&self.snapshot, k, 1));
                    let sub = dossier
                        .as_ref()
                        .map(|d| format!("{} · PID {}", d.name, d.key.pid));
                    let slide_cfg = SlideoverConfig {
                        id_salt: slide_state_id,
                        view_key,
                        title: "Process Inspector",
                        subtitle: sub.as_deref(),
                        width: DEFAULT_SLIDEOVER_W,
                        tabs: &["Overview", "Controls"],
                        can_prev: prev_key.is_some(),
                        can_next: next_key.is_some(),
                        spec: style_spec,
                        tokens: &style_tokens,
                        reduced_motion: os_reduced_motion,
                    };
                    struct PendingProcAction {
                        targets: Vec<(nexus_core::ProcessKey, String)>,
                        action: ProcAction,
                        nice: Option<i32>,
                    }
                    let mut pending_action: Option<PendingProcAction> = None;
                    let slide_resp = show_slideover_in_rect(
                        ui,
                        host_rect,
                        &mut slide_state,
                        &slide_cfg,
                        |ui, active_tab| {
                            let weak = ui.visuals().weak_text_color();
                            let Some(ref d) = dossier else {
                                ui.label(
                                    RichText::new("Select a process to inspect its live telemetry and command details.")
                                        .color(weak),
                                );
                                return;
                            };
                            let st_col = if d.status_label == "Exited" {
                                hig_red(ui)
                            } else {
                                hig_green(ui)
                            };
                            hig_status_pill(ui, d.status_label.as_str(), st_col);
                            ui.add_space(SPACE_XS);
                            let is_live = d.status_label != "Exited";
                            let det = if self.platform_cache.screenshot_redact {
                                Some(crate::views::redact::redacted_process_details(d.name.as_str()))
                            } else {
                                if is_live {
                                    self.proc_details.request(d.key, ui.ctx());
                                }
                                self.proc_details.get(&d.key).cloned()
                            };
                            let spark =
                                self.platform_cache.process_sparklines.get(&d.key).cloned();
                            let pending = det.is_none() && is_live;
                            let det = det.unwrap_or_default();
                            let na = if det.ended {
                                "Process ended"
                            } else if !is_live {
                                "Exited"
                            } else if pending {
                                "Loading..."
                            } else {
                                "Not available"
                            };
                            egui::ScrollArea::vertical()
                                .id_salt("process_inspector_scroll")
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    if active_tab == 0 {
                                        let empty: std::collections::VecDeque<f32> =
                                            std::collections::VecDeque::new();
                                        let cpu_s = spark.as_ref().map_or(&empty, |s| &s.cpu);
                                        let mem_s = spark.as_ref().map_or(&empty, |s| &s.mem_mib);
                                        let avg_peak = |vals: &std::collections::VecDeque<f32>, unit: &str| {
                                            if vals.is_empty() {
                                                return "Avg — · Peak —".to_string();
                                            }
                                            let sum: f32 = vals.iter().copied().sum();
                                            let peak: f32 = vals.iter().copied().fold(0.0_f32, f32::max);
                                            let avg = sum / (vals.len() as f32);
                                            format!("Avg {avg:.1}{unit} · Peak {peak:.1}{unit}")
                                        };
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("CPU history")
                                                    .font(FontId::proportional(TEXT_CAPTION))
                                                    .color(weak),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(avg_peak(cpu_s, "%"))
                                                            .font(FontId::monospace(TEXT_CAPTION))
                                                            .color(style_tokens.text_secondary),
                                                    );
                                                },
                                            );
                                        });
                                        crate::desktop_views::draw_history_line(
                                            ui,
                                            cpu_s,
                                            Vec2::new(
                                                ui.available_width().max(160.0),
                                                ROW_HEIGHT * 1.25,
                                            ),
                                            false,
                                        );
                                        ui.add_space(SPACE_XS);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Memory history (MiB)")
                                                    .font(FontId::proportional(TEXT_CAPTION))
                                                    .color(weak),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(avg_peak(mem_s, " MiB"))
                                                            .font(FontId::monospace(TEXT_CAPTION))
                                                            .color(style_tokens.text_secondary),
                                                    );
                                                },
                                            );
                                        });
                                        crate::desktop_views::draw_history_line(
                                            ui,
                                            mem_s,
                                            Vec2::new(
                                                ui.available_width().max(160.0),
                                                ROW_HEIGHT * 1.25,
                                            ),
                                            false,
                                        );
                                        ui.add_space(SPACE_SM);
                                        egui::Grid::new("inspector_facts_grid")
                                            .num_columns(2)
                                            .striped(true)
                                            .spacing([12.0, 6.0])
                                            .show(ui, |ui| {
                                                let row = |ui: &mut egui::Ui,
                                                           k: &str,
                                                           v: String,
                                                           strong: bool| {
                                                    ui.label(RichText::new(k).color(weak));
                                                    let txt = if strong {
                                                        RichText::new(v).strong()
                                                    } else {
                                                        RichText::new(v)
                                                    };
                                                    ui.add(
                                                        egui::Label::new(txt).wrap().selectable(true),
                                                    );
                                                    ui.end_row();
                                                };
                                                row(ui, "Name", d.name.to_string(), true);
                                                row(
                                                    ui,
                                                    "PID / Parent",
                                                    format!("{} / {}", d.key.pid, d.ppid),
                                                    false,
                                                );
                                                row(
                                                    ui,
                                                    "Creation Token",
                                                    format!("{} us", d.key.creation_token_us),
                                                    false,
                                                );
                                                row(
                                                    ui,
                                                    "Coalition Group",
                                                    d.group_key.to_string(),
                                                    false,
                                                );
                                                row(
                                                    ui,
                                                    "User",
                                                    det.user.clone().unwrap_or_else(|| na.into()),
                                                    false,
                                                );
                                                row(
                                                    ui,
                                                    "Started",
                                                    det.started.clone().unwrap_or_else(|| na.into()),
                                                    false,
                                                );
                                                row(
                                                    ui,
                                                    "Command",
                                                    det.command.clone().unwrap_or_else(|| na.into()),
                                                    false,
                                                );
                                                if let Some(n) = det.open_files {
                                                    row(ui, "Open files", n.to_string(), false);
                                                }
                                                row(ui, "CPU Load", d.cpu_formatted.clone(), false);
                                                row(
                                                    ui,
                                                    "Phys Footprint",
                                                    d.phys_footprint_formatted.clone(),
                                                    false,
                                                );
                                                row(
                                                    ui,
                                                    "Resident (RSS)",
                                                    d.resident_formatted.clone(),
                                                    false,
                                                );
                                            });
                                        ui.add_space(SPACE_SM);
                                        ui.label(
                                            RichText::new("Binary Path & Command")
                                                .font(FontId::proportional(TEXT_CAPTION))
                                                .color(weak),
                                        );
                                        egui::Frame::new()
                                            .fill(style_tokens.elevated_fill)
                                            .stroke(Stroke::new(1.0, style_tokens.border))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(egui::Margin::same(6))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(
                                                            det.command
                                                                .clone()
                                                                .unwrap_or_else(|| na.into()),
                                                        )
                                                        .font(FontId::monospace(TEXT_CAPTION)),
                                                    )
                                                    .wrap()
                                                    .selectable(true),
                                                );
                                            });
                                    } else {
                                        ui.label(
                                            RichText::new("PID-Reuse-Safe Controls")
                                                .font(FontId::proportional(TEXT_BODY))
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new(
                                                "Verifies PID and creation token, then confirms before acting.",
                                            )
                                            .font(FontId::proportional(TEXT_CAPTION))
                                            .color(weak),
                                        );
                                        ui.add_space(SPACE_XS);
                                        ui.horizontal_wrapped(|ui| {
                                            for (label, action) in [
                                                ("Hold to Quit", ProcAction::Quit),
                                                ("Hold to Force Quit", ProcAction::ForceQuit),
                                            ] {
                                                let (resp, confirmed) =
                                                    crate::style_painters::hold_to_confirm_button(
                                                        ui,
                                                        label,
                                                        crate::style_painters::DEFAULT_HOLD_SECS,
                                                        style_spec,
                                                        &style_tokens,
                                                        os_reduced_motion,
                                                    );
                                                resp.on_hover_text(
                                                    "Press and hold (pointer, Space or Enter) for about 0.7 s",
                                                );
                                                if confirmed {
                                                    pending_action = Some(PendingProcAction {
                                                        targets: vec![(d.key, d.name.to_string())],
                                                        action,
                                                        nice: None,
                                                    });
                                                }
                                            }
                                            if ui.button("Suspend").clicked() {
                                                pending_action = Some(PendingProcAction {
                                                    targets: vec![(d.key, d.name.to_string())],
                                                    action: ProcAction::Suspend,
                                                    nice: None,
                                                });
                                            }
                                            if ui.button("Resume").clicked() {
                                                pending_action = Some(PendingProcAction {
                                                    targets: vec![(d.key, d.name.to_string())],
                                                    action: ProcAction::Resume,
                                                    nice: None,
                                                });
                                            }
                                        });
                                        ui.add_space(SPACE_XS);
                                        ui.horizontal_wrapped(|ui| {
                                            for &nice in &PRIORITY_PRESET_VALUES {
                                                if ui.button(format!("Nice {nice:+}")).clicked() {
                                                    pending_action = Some(PendingProcAction {
                                                        targets: vec![(d.key, d.name.to_string())],
                                                        action: ProcAction::SetPriority,
                                                        nice: Some(nice),
                                                    });
                                                }
                                            }
                                        });
                                    }
                                });
                        },
                    );
                    if let Some(pa) = pending_action {
                        self.request_process_action(pa.targets, pa.action, pa.nice);
                    }
                    if slide_resp.close_clicked {
                        self.app.process_table.inspector_open = false;
                        self.app.process_table.details_open = false;
                        slide_state.open = false;
                    }
                    if slide_resp.tab_changed.is_some() || slide_resp.animating {
                        let _ = (slide_resp.visible, slide_resp.rect);
                    }
                    if slide_resp.prev_clicked
                        && let Some(pk) = prev_key
                    {
                        self.app.process_table.selected_key = Some(pk);
                        self.app.process_table.selection.click(
                            &pk,
                            crate::selection::ClickMods::default(),
                            &[pk],
                        );
                    }
                    if slide_resp.next_clicked
                        && let Some(nk) = next_key
                    {
                        self.app.process_table.selected_key = Some(nk);
                        self.app.process_table.selection.click(
                            &nk,
                            crate::selection::ClickMods::default(),
                            &[nk],
                        );
                    }
                }
                ui.ctx()
                    .data_mut(|d| d.insert_temp(slide_state_id, slide_state));
            });

        // Cmd+K Command Palette Modal
        if self.command_palette_open {
            self.draw_command_palette_modal(ui, accent);
        }

        // First-launch / replay Welcome & Feature Intro Modal
        let welcome_outcome = draw_welcome_tour_modal(
            ui.ctx(),
            &mut self.welcome_tour,
            &mut self.app.theme,
            accent,
        );
        if welcome_outcome.completed_or_skipped {
            self.welcome_seen = true;
        }
        if welcome_outcome.prefs_dirty {
            prefs_dirty = true;
        }

        let update_ctx = ui.ctx().clone();
        self.update.show(&update_ctx);
        self.draw_process_dialogs(&update_ctx);
        self.draw_process_confirm(&update_ctx);
        let file_lock_actions =
            draw_file_lock_finder_modal(&update_ctx, &mut self.file_lock_finder, accent);
        for action in file_lock_actions {
            match action {
                FileLockModalAction::PickFile => self.spawn_file_lock_picker(false),
                FileLockModalAction::PickFolder => self.spawn_file_lock_picker(true),
                FileLockModalAction::Recheck => {
                    let paths = self.file_lock_finder.target_paths.clone();
                    self.start_file_lock_scan(paths);
                }
                FileLockModalAction::Terminate { pid, key } => {
                    self.spawn_file_lock_terminate(pid, key);
                }
            }
        }

        // Page edit shortcuts: Cmd/Ctrl+Z, Shift+Cmd/Ctrl+Z and Esc. They run after every
        // dialog and modal of the frame, so a dialog that closes on Esc takes the key first,
        // and only when no text field has focus and no popup, prompt or palette is open.
        if self.page_editor.is_editing()
            && !self.page_editor.is_confirming()
            && esc_was_free
            && !self.command_palette_open
            && !self.welcome_tour.open
            && self.page_dialog.is_none()
            && self.active_view == GuiView::Dest(Destination::Summary)
            && !ui.ctx().egui_wants_keyboard_input()
            && !ui.ctx().any_popup_open()
        {
            // Esc is consumed so the ConfirmLeave modal it may open does not read the same
            // press as its own close (Keep editing).
            let (redo, undo, esc) = ui.ctx().input_mut(|i| {
                let redo = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
                let undo = i.consume_key(egui::Modifiers::COMMAND, Key::Z);
                (
                    redo,
                    undo,
                    i.consume_key(egui::Modifiers::NONE, Key::Escape),
                )
            });
            if redo {
                self.page_edit_redo();
            } else if undo {
                self.page_edit_undo();
            }
            if redo || undo {
                self.drop_stale_page_selection();
            }
            if esc {
                self.leave_page_edit(EditIntent::CloseEditor);
            }
        }

        // Navigation guard: any path that switched away from the Dashboard this frame while
        // its page is in Editing goes through ConfirmLeave (no path commits silently).
        if self.page_editor.is_editing()
            && view_at_frame_start == GuiView::Dest(Destination::Summary)
            && self.active_view != view_at_frame_start
        {
            let target = self.active_view;
            self.active_view = view_at_frame_start;
            self.leave_page_edit(EditIntent::OpenView(target));
        }
        self.poll_page_file_dialog();
        self.draw_page_confirm_leave(&update_ctx);
        if !self.page_editor.is_confirming() {
            self.draw_page_dialog(&update_ctx);
        }

        // Close the open edit gesture once its pointer is up and its widget lost focus.
        if let Some(session) = self.page_editor.session_mut()
            && let Some(key) = session.gesture()
        {
            let down = update_ctx.input(|i| i.pointer.any_down());
            let focused = update_ctx.memory(|m| m.focused()).map(|id| id.value());
            if !down && focused != Some(key) {
                session.end_gesture();
            }
        }

        if view_at_frame_start == GuiView::Dest(Destination::DiskSpace)
            && self.active_view != GuiView::Dest(Destination::DiskSpace)
        {
            self.treemap_rects.clear();
            self.treemap_rects.shrink_to_fit();
            self.treemap_last_size = None;
        }

        self.sync_cadence_lease();

        if prefs_dirty {
            self.mark_prefs_dirty();
        }

        #[cfg(any(target_os = "windows", target_os = "linux"))]
        if let Some(dir) = win_resize_dir
            && !ui.ctx().egui_is_using_pointer()
            && !ui.ctx().any_popup_open()
        {
            ui.ctx()
                .set_cursor_icon(crate::frameless_chrome::resize_cursor(dir));
        }
    }

    /// Applies actions requested from the Settings chrome card. Returns true when prefs changed.
    pub(crate) fn apply_chrome_actions(&mut self, actions: Vec<ChromeAction>) -> bool {
        let mut dirty = false;
        for action in actions {
            match action {
                ChromeAction::SetRate(ms) => {
                    self.preferred_interval_ms = ms;
                    self.sync_cadence_lease();
                    dirty = true;
                }
                ChromeAction::ToggleGaming => self.toggle_gaming_mode(),
                ChromeAction::TogglePopout => self.toggle_popout_mode(),
                ChromeAction::ResetConfirmations => {
                    self.confirm_skips.reset();
                    self.action_status = "Process action confirmations are back on.".to_string();
                    dirty = true;
                }
                ChromeAction::ResetPopoutPosition => {
                    self.popout_pos_x = None;
                    self.popout_pos_y = None;
                    self.popout_pos_dirty_at = None;
                    if let Some(pop_win) = &self.popout_window {
                        pop_win.set_outer_position(winit::dpi::LogicalPosition::new(960.0, 96.0));
                    }
                    dirty = true;
                }
            }
        }
        dirty
    }
}
