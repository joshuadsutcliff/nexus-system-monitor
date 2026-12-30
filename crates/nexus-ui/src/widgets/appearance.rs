#![forbid(unsafe_code)]

use crate::theme::spacing::{TEXT_BODY, TEXT_CAPTION};
use crate::theme::{
    CrystalGlassPreset, ThemeEngine, ThemePresetMetadata, hsv_to_rgb, parse_hex_rgba, rgb_to_hex,
    rgb_to_hsv,
};
use crate::widgets::cards::hig_card_header;
use crate::widgets::format::srgb_to_color32;
use crate::widgets::meters::set_instrument_style_override;
use compact_str::CompactString;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use nexus_core::{DisplayMode, VfdTextColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorWheelTarget {
    Accent,
    TextAccent,
    WindowBg,
    SurfaceBg,
    SidebarBg,
}

impl ColorWheelTarget {
    pub const ALL: [Self; 5] = [
        Self::Accent,
        Self::TextAccent,
        Self::WindowBg,
        Self::SurfaceBg,
        Self::SidebarBg,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Accent => "Accent",
            Self::TextAccent => "Text Accent",
            Self::WindowBg => "Window Bg",
            Self::SurfaceBg => "Surface Bg",
            Self::SidebarBg => "Sidebar Bg",
        }
    }

    pub fn get_rgb(self, meta: &ThemePresetMetadata) -> [f32; 3] {
        match self {
            Self::Accent => meta.accent_srgb,
            Self::TextAccent => meta.text_accent_srgb,
            Self::WindowBg => meta.window_bg_srgb,
            Self::SurfaceBg => meta.surface_bg_srgb,
            Self::SidebarBg => meta.sidebar_bg_srgb,
        }
    }

    pub fn set_rgb(self, meta: &mut ThemePresetMetadata, rgb: [f32; 3]) {
        let hex = CompactString::from(rgb_to_hex(rgb));
        match self {
            Self::Accent => {
                meta.accent_srgb = rgb;
                meta.accent_hex = hex;
            }
            Self::TextAccent => {
                meta.text_accent_srgb = rgb;
                meta.text_accent_hex = hex;
            }
            Self::WindowBg => {
                meta.window_bg_srgb = rgb;
                meta.window_bg_hex = hex;
            }
            Self::SurfaceBg => {
                meta.surface_bg_srgb = rgb;
                meta.surface_bg_hex = hex;
            }
            Self::SidebarBg => {
                meta.sidebar_bg_srgb = rgb;
                meta.sidebar_bg_hex = hex;
            }
        }
    }
}

pub struct ColorWheelState {
    pub target: ColorWheelTarget,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub hex_buf: String,
    pub preset_name_buf: String,
    wheel_tex: Option<egui::TextureHandle>,
    last_v: f32,
}

impl Default for ColorWheelState {
    fn default() -> Self {
        Self::new()
    }
}

impl ColorWheelState {
    pub fn new() -> Self {
        let meta = CrystalGlassPreset::CrystalGlass.metadata();
        let (h, s, v) = rgb_to_hsv(
            meta.accent_srgb[0],
            meta.accent_srgb[1],
            meta.accent_srgb[2],
        );
        Self {
            target: ColorWheelTarget::Accent,
            h,
            s,
            v,
            hex_buf: rgb_to_hex(meta.accent_srgb),
            preset_name_buf: "My Custom Theme".to_string(),
            wheel_tex: None,
            last_v: -1.0,
        }
    }

    pub fn sync_from_meta(&mut self, meta: &ThemePresetMetadata) {
        let rgb = self.target.get_rgb(meta);
        let (h, s, v) = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
        self.h = h;
        self.s = s;
        self.v = v;
        self.hex_buf = rgb_to_hex(rgb);
    }

    fn ensure_wheel_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        if self.wheel_tex.is_none() || (self.v - self.last_v).abs() > 0.02 {
            const DIM: usize = 144;
            let radius = (DIM as f32) * 0.5;
            let mut pixels = vec![Color32::TRANSPARENT; DIM * DIM];
            for y in 0..DIM {
                for x in 0..DIM {
                    let dx = (x as f32 + 0.5) - radius;
                    let dy = (y as f32 + 0.5) - radius;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist <= radius {
                        let angle = dy.atan2(dx).to_degrees().rem_euclid(360.0);
                        let sat = (dist / radius).clamp(0.0, 1.0);
                        let rgb = hsv_to_rgb(angle, sat, self.v.clamp(0.05, 1.0));
                        let edge_aa = ((radius - dist).clamp(0.0, 1.2) / 1.2 * 255.0) as u8;
                        pixels[y * DIM + x] = Color32::from_rgba_unmultiplied(
                            (rgb[0] * 255.0) as u8,
                            (rgb[1] * 255.0) as u8,
                            (rgb[2] * 255.0) as u8,
                            edge_aa,
                        );
                    }
                }
            }
            let image = egui::ColorImage::new([DIM, DIM], pixels);
            let tex = ctx.load_texture("nexus_hsv_wheel", image, egui::TextureOptions::LINEAR);
            self.last_v = self.v;
            return self.wheel_tex.insert(tex);
        }
        if let Some(ref tex) = self.wheel_tex {
            return tex;
        }
        let image = egui::ColorImage::new([1, 1], vec![Color32::BLACK]);
        let tex = ctx.load_texture("nexus_hsv_wheel", image, egui::TextureOptions::LINEAR);
        self.wheel_tex.insert(tex)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_hsv_color_wheel(
    ui: &mut egui::Ui,
    theme: &mut ThemeEngine,
    state: &mut ColorWheelState,
    saved_custom_presets: &mut Vec<ThemePresetMetadata>,
    preset_json_buf: &mut String,
    status_out: &mut String,
    accent: Color32,
) -> bool {
    let mut dirty = false;
    hig_card_header(
        ui,
        "Interactive Color Wheel & Custom Preset Studio",
        "Customize accent, text, window, surface, and sidebar colors or save your own theme.",
        accent,
    );

    ui.horizontal_wrapped(|ui| {
        ui.label("Target:");
        for tgt in ColorWheelTarget::ALL {
            if ui
                .selectable_label(state.target == tgt, tgt.label())
                .clicked()
            {
                state.target = tgt;
                let meta = theme.active_preset_metadata();
                state.sync_from_meta(&meta);
            }
        }
    });

    ui.horizontal(|ui| {
        let tex_id = state.ensure_wheel_texture(ui.ctx()).id();
        let wheel_side = (ui.available_width() * 0.34).clamp(96.0, 144.0);
        let wheel_size = Vec2::splat(wheel_side);
        let (wheel_rect, wheel_resp) =
            ui.allocate_exact_size(wheel_size, egui::Sense::click_and_drag());
        if (wheel_resp.dragged() || wheel_resp.clicked())
            && let Some(pos) = wheel_resp.interact_pointer_pos()
        {
            let center = wheel_rect.center();
            let radius = wheel_rect.width() * 0.5;
            let dx = pos.x - center.x;
            let dy = pos.y - center.y;
            let dist = (dx * dx + dy * dy).sqrt().min(radius);
            state.h = dy.atan2(dx).to_degrees().rem_euclid(360.0);
            state.s = (dist / radius).clamp(0.0, 1.0);
            state.hex_buf = rgb_to_hex(hsv_to_rgb(state.h, state.s, state.v));
        }

        let painter = ui.painter_at(wheel_rect);
        painter.image(
            tex_id,
            wheel_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        let rad = state.h.to_radians();
        let r_px = state.s * (wheel_rect.width() * 0.5);
        let cursor_pos = Pos2::new(
            wheel_rect.center().x + rad.cos() * r_px,
            wheel_rect.center().y + rad.sin() * r_px,
        );
        painter.circle_stroke(cursor_pos, 5.5, Stroke::new(2.0, Color32::WHITE));
        painter.circle_stroke(cursor_pos, 3.5, Stroke::new(1.5, Color32::BLACK));

        // Vertical Brightness (Value) strip
        let (val_rect, val_resp) =
            ui.allocate_exact_size(Vec2::new(18.0, wheel_side), egui::Sense::click_and_drag());
        if (val_resp.dragged() || val_resp.clicked())
            && let Some(pos) = val_resp.interact_pointer_pos()
        {
            state.v = (1.0 - ((pos.y - val_rect.min.y) / val_rect.height())).clamp(0.0, 1.0);
            state.hex_buf = rgb_to_hex(hsv_to_rgb(state.h, state.s, state.v));
        }
        let top_rgb = hsv_to_rgb(state.h, state.s, 1.0);
        let top_c = srgb_to_color32(top_rgb);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(val_rect.left_top(), top_c);
        mesh.colored_vertex(val_rect.right_top(), top_c);
        mesh.colored_vertex(val_rect.left_bottom(), Color32::BLACK);
        mesh.colored_vertex(val_rect.right_bottom(), Color32::BLACK);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.painter().rect_stroke(
            val_rect,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::from_gray(110)),
            StrokeKind::Inside,
        );
        let vy = val_rect.min.y + (1.0 - state.v) * val_rect.height();
        ui.painter().line_segment(
            [
                Pos2::new(val_rect.min.x - 2.0, vy),
                Pos2::new(val_rect.max.x + 2.0, vy),
            ],
            Stroke::new(2.0, Color32::WHITE),
        );

        ui.vertical(|ui| {
            let cur_rgb = hsv_to_rgb(state.h, state.s, state.v);
            let (sw_rect, _) = ui.allocate_exact_size(Vec2::new(48.0, 24.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(sw_rect, CornerRadius::same(4), srgb_to_color32(cur_rgb));
            ui.painter().rect_stroke(
                sw_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, Color32::WHITE),
                StrokeKind::Inside,
            );
            ui.label(format!(
                "H:{:.0} S:{:.0}% V:{:.0}%",
                state.h,
                state.s * 100.0,
                state.v * 100.0
            ));
            ui.horizontal(|ui| {
                ui.label("Hex:");
                if ui
                    .add(egui::TextEdit::singleline(&mut state.hex_buf).desired_width(76.0))
                    .changed()
                    && let Some(rgba) = parse_hex_rgba(&state.hex_buf)
                {
                    let (h, s, v) = rgb_to_hsv(rgba[0], rgba[1], rgba[2]);
                    state.h = h;
                    state.s = s;
                    state.v = v;
                }
            });
            if ui.button("Apply Color to Active Theme").clicked() {
                let mut meta = theme.active_preset_metadata();
                state.target.set_rgb(&mut meta, cur_rgb);
                if meta.id == theme.glass_preset.metadata().id {
                    meta.id = CompactString::from(format!("{}-custom", meta.id));
                    meta.name = CompactString::from(format!("{} (Custom)", meta.name));
                }
                theme.custom_preset = Some(meta);
                if let Ok(j) = theme.export_active_preset_json() {
                    *preset_json_buf = j;
                }
                *status_out = format!(
                    "Applied {} color {} to active theme.",
                    state.target.label(),
                    state.hex_buf
                );
                dirty = true;
            }
            if ui.button("Reset to Built-In Preset").clicked() {
                theme.custom_preset = None;
                let meta = theme.active_preset_metadata();
                state.sync_from_meta(&meta);
                if let Ok(j) = theme.export_active_preset_json() {
                    *preset_json_buf = j;
                }
                *status_out = format!("Reset to built-in preset '{}'.", meta.name);
                dirty = true;
            }
        });
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Preset Name:");
        let name_w = (ui.available_width() - 160.0).clamp(96.0, 150.0);
        ui.add(egui::TextEdit::singleline(&mut state.preset_name_buf).desired_width(name_w));
        if ui.button("Save as Named Preset").clicked() {
            let clean_name = state.preset_name_buf.trim();
            if !clean_name.is_empty() {
                let mut meta = theme.active_preset_metadata();
                let slug = clean_name
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect::<String>();
                meta.id = CompactString::from(format!("custom-{slug}"));
                meta.name = CompactString::from(clean_name);
                if let Some(existing) = saved_custom_presets.iter_mut().find(|p| p.id == meta.id) {
                    *existing = meta.clone();
                } else {
                    saved_custom_presets.push(meta.clone());
                }
                theme.custom_preset = Some(meta);
                if let Ok(j) = theme.export_active_preset_json() {
                    *preset_json_buf = j;
                }
                *status_out = format!("Saved custom preset '{}'.", clean_name);
                dirty = true;
            }
        }
    });

    if !saved_custom_presets.is_empty() {
        ui.label(RichText::new("Saved Custom Presets:").small().strong());
        let mut delete_idx: Option<usize> = None;
        for (idx, cp) in saved_custom_presets.iter().enumerate() {
            ui.horizontal(|ui| {
                let (sw, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    sw,
                    CornerRadius::same(2),
                    srgb_to_color32(cp.accent_srgb),
                );
                let active = theme.custom_preset.as_ref().is_some_and(|c| c.id == cp.id);
                if ui
                    .selectable_label(active, format!("{} ({})", cp.name, cp.accent_hex))
                    .clicked()
                {
                    theme.custom_preset = Some(cp.clone());
                    theme.nexusglass_enabled = cp.is_glass_enabled;
                    state.sync_from_meta(cp);
                    dirty = true;
                }
                if ui.small_button("x").clicked() {
                    delete_idx = Some(idx);
                }
            });
        }
        if let Some(di) = delete_idx {
            saved_custom_presets.remove(di);
            dirty = true;
        }
    }

    dirty
}

/// Applies a curated [`CrystalGlassPreset`] to `theme`, clears any custom preset override,
/// and syncs `color_wheel` to the preset's accent metadata.
pub fn apply_curated_theme_preset(
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
    preset: CrystalGlassPreset,
) {
    let meta = preset.metadata();
    theme.glass_preset = preset;
    theme.custom_preset = None;
    color_wheel.sync_from_meta(&meta);
}

/// Renders the scrollable curated theme preset list with accent color swatches.
/// Returns `true` if the user selected a preset.
pub fn draw_curated_theme_presets_list(
    ui: &mut egui::Ui,
    id_salt: &str,
    max_height: f32,
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
) -> bool {
    let mut changed = false;
    egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .max_height(max_height)
        .show(ui, |ui| {
            for p in CrystalGlassPreset::ALL {
                let meta = p.metadata();
                let sw = srgb_to_color32(meta.accent_srgb);
                let is_active = theme.glass_preset == p && theme.custom_preset.is_none();
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, CornerRadius::same(3), sw);
                    if ui
                        .selectable_label(is_active, format!("{} ({})", meta.name, meta.accent_hex))
                        .clicked()
                    {
                        apply_curated_theme_preset(theme, color_wheel, p);
                        changed = true;
                    }
                });
            }
        });
    changed
}

/// Centers a single readable column up to `max_width` inside the available width.
pub fn centered_settings_column(
    ui: &mut egui::Ui,
    max_width: f32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let avail = ui.available_width().max(240.0);
    let col_w = avail.min(max_width);
    let side_pad = ((avail - col_w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        if side_pad > 0.0 {
            ui.add_space(side_pad);
        }
        ui.allocate_ui_with_layout(
            Vec2::new(col_w, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(col_w);
                ui.set_max_width(col_w);
                add_contents(ui);
            },
        );
    });
}

/// Renders one Settings row with a left-aligned label and right-aligned control(s).
pub fn settings_row(ui: &mut egui::Ui, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(label).font(FontId::proportional(TEXT_BODY)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.horizontal(|ui| control(ui));
        });
    });
    ui.add_space(2.0);
}

/// Renders one Settings row with a title, secondary subtitle, and right-aligned control(s).
pub fn settings_row_with_subtitle(
    ui: &mut egui::Ui,
    label: &str,
    subtitle: &str,
    control: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 48.0).max(160.0));
            ui.label(RichText::new(label).font(FontId::proportional(TEXT_BODY)));
            ui.add(
                egui::Label::new(
                    RichText::new(subtitle)
                        .font(FontId::proportional(TEXT_CAPTION))
                        .color(ui.visuals().weak_text_color()),
                )
                .wrap(),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.horizontal(|ui| control(ui));
        });
    });
    ui.add_space(2.0);
}

/// Style picker groups, in popover order. Every [`crate::style::UiStyle`] belongs to exactly
/// one group via [`crate::style::UiStyle::category`].
pub const QUICK_STYLE_GROUPS: [(crate::style::StyleCategory, &str); 3] = [
    (crate::style::StyleCategory::Modern, "Modern"),
    (crate::style::StyleCategory::Classic, "Classic"),
    (crate::style::StyleCategory::Custom, "Custom"),
];

/// The styles of one popover group, in [`crate::style::UiStyle::ALL`] order.
pub fn quick_styles_in(
    category: crate::style::StyleCategory,
) -> impl Iterator<Item = crate::style::UiStyle> {
    crate::style::UiStyle::ALL
        .into_iter()
        .filter(move |s| s.category() == category)
}

/// Popover open animation start scale (brief: 0.95 → 1.0).
pub const QUICK_POPOVER_START_SCALE: f32 = 0.95;
/// Spring stiffness for a ~250 ms critically damped settle (4 / 0.25 s).
pub const QUICK_POPOVER_OMEGA: f32 = 16.0;

/// Result of one [`draw_quick_appearance_popover`] frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct QuickAppearanceOutcome {
    /// A style, theme, layout, or display control changed: the caller marks prefs dirty.
    pub changed: bool,
    /// The "All appearance settings..." link was clicked.
    pub open_settings: bool,
}

/// Toolbar "Quick Style & Theme" button and its popover: the 13 UI styles grouped
/// Modern / Classic / Custom, the 23 color theme presets, the display-mode
/// controls that used to live in the sidebar footer, and a link to
/// Settings → Style & Theme.
///
/// The open animation runs a critically damped spring from 0.95 to 1.0 and renders it
/// as opacity plus a small top inset (egui popups have no scale transform). It snaps
/// when `reduced_motion` is on.
pub fn draw_quick_appearance_popover(
    ui: &mut egui::Ui,
    theme: &mut ThemeEngine,
    color_wheel: &mut ColorWheelState,
    last_tint_mode: &mut DisplayMode,
    accent: Color32,
    reduced_motion: bool,
) -> QuickAppearanceOutcome {
    let mut out = QuickAppearanceOutcome::default();
    let mut changed = false;
    let label = format!("     {}", theme.ui_style.display_name());
    let button = egui::Button::new(RichText::new(label).font(FontId::proportional(13.0)))
        .min_size(Vec2::new(0.0, 26.0));
    let anim_id = ui.scope_id().with("nexus_quick_appearance_anim");
    let (response, _) = egui::containers::menu::MenuButton::from_button(button)
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
            // First frame after opening: the popover was not drawn on the previous frame.
            let frame_nr = ui.ctx().cumulative_frame_nr();
            let dt = ui.input(|i| i.stable_dt);
            let (mut scale, mut vel, last) = ui
                .ctx()
                .data(|d| d.get_temp::<(f32, f32, u64)>(anim_id))
                .unwrap_or((QUICK_POPOVER_START_SCALE, 0.0, 0));
            if last.saturating_add(1) < frame_nr {
                scale = QUICK_POPOVER_START_SCALE;
                vel = 0.0;
            }
            scale = crate::style_painters::critically_damped_step(
                scale,
                &mut vel,
                1.0,
                dt,
                QUICK_POPOVER_OMEGA,
                reduced_motion,
            );
            ui.ctx()
                .data_mut(|d| d.insert_temp(anim_id, (scale, vel, frame_nr)));
            let t = ((scale - QUICK_POPOVER_START_SCALE) / (1.0 - QUICK_POPOVER_START_SCALE))
                .clamp(0.0, 1.0);
            if t < 0.999 {
                ui.ctx().request_repaint();
                ui.multiply_opacity(t.max(0.15));
                ui.add_space((1.0 - t) * 6.0);
            }

            ui.set_min_width(280.0);
            ui.set_max_width(300.0);
            egui::ScrollArea::vertical()
                .id_salt("quick_appearance_scroll")
                .max_height(520.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("Style").strong());
                    for (cat, cat_label) in QUICK_STYLE_GROUPS {
                        ui.label(
                            RichText::new(cat_label)
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.horizontal_wrapped(|ui| {
                            for style in quick_styles_in(cat) {
                                if ui
                                    .selectable_label(theme.ui_style == style, style.display_name())
                                    .on_hover_text(style.tagline())
                                    .clicked()
                                    && theme.ui_style != style
                                {
                                    theme.ui_style = style;
                                    theme.sync_instrument_style();
                                    out.changed = true;
                                }
                            }
                        });
                    }

                    ui.separator();
                    ui.label(RichText::new("Color theme").strong());
                    if let Some(custom) = &theme.custom_preset {
                        ui.label(
                            RichText::new(format!("Active: {} (Custom)", custom.name))
                                .small()
                                .color(accent),
                        );
                    }
                    if draw_curated_theme_presets_list(
                        ui,
                        "footer_themes_presets_list",
                        165.0,
                        theme,
                        color_wheel,
                    ) {
                        changed = true;
                    }

                    ui.separator();
                    ui.label(RichText::new("Meter Style").strong());
                    ui.horizontal_wrapped(|ui| {
                        for style in [
                            nexus_core::InstrumentStyle::Modern,
                            nexus_core::InstrumentStyle::RetroVfd,
                        ] {
                            if ui
                                .selectable_label(
                                    theme.effective_instrument_style() == style,
                                    style.label(),
                                )
                                .clicked()
                            {
                                set_instrument_style_override(theme, style);
                                changed = true;
                            }
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new("Display Mode").strong());
                    let is_tint =
                        !matches!(theme.display_mode, DisplayMode::Color | DisplayMode::Mono);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .selectable_label(theme.display_mode == DisplayMode::Color, "Color")
                            .clicked()
                        {
                            theme.display_mode = DisplayMode::Color;
                            changed = true;
                        }
                        if ui
                            .selectable_label(theme.display_mode == DisplayMode::Mono, "Mono")
                            .clicked()
                        {
                            theme.display_mode = DisplayMode::Mono;
                            changed = true;
                        }
                        if ui.selectable_label(is_tint, "Tint").clicked() {
                            theme.display_mode = *last_tint_mode;
                            changed = true;
                        }
                    });
                    if is_tint {
                        ui.horizontal_wrapped(|ui| {
                            for tint in [
                                DisplayMode::Green,
                                DisplayMode::Amber,
                                DisplayMode::Blue,
                                DisplayMode::Red,
                                DisplayMode::Purple,
                            ] {
                                if ui
                                    .selectable_label(theme.display_mode == tint, tint.title())
                                    .clicked()
                                {
                                    theme.display_mode = tint;
                                    *last_tint_mode = tint;
                                    changed = true;
                                }
                            }
                        });
                    }

                    ui.add_space(4.0);
                    ui.label(RichText::new("VFD Color").strong());
                    ui.horizontal_wrapped(|ui| {
                        for (vc, label) in [
                            (VfdTextColor::Automatic, "Auto"),
                            (VfdTextColor::Amber, "Amber"),
                            (VfdTextColor::Green, "Green"),
                            (VfdTextColor::Blue, "Cyan"),
                        ] {
                            if ui
                                .selectable_label(theme.vfd_text_color == vc, label)
                                .clicked()
                            {
                                theme.vfd_text_color = vc;
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Saturation");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Slider::new(&mut theme.display_saturation, 0.0..=1.5)
                                        .fixed_decimals(2),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut theme.visual_bloom, "Visual Bloom")
                            .changed()
                        {
                            changed = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    theme.visual_bloom,
                                    egui::Slider::new(&mut theme.visual_bloom_level, 1..=11),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                    });

                    ui.separator();
                    if ui
                        .link("All appearance settings...")
                        .on_hover_text("Open Settings → Style & Theme")
                        .clicked()
                    {
                        out.open_settings = true;
                        ui.close();
                    }
                });
        });
    out.changed |= changed;
    let icon_rect = Rect::from_center_size(
        Pos2::new(response.rect.left() + 15.0, response.rect.center().y),
        Vec2::splat(14.0),
    );
    crate::liquid::draw_settings_icon(
        ui.painter(),
        icon_rect,
        crate::liquid::SettingsIcon::Appearance,
        ui.visuals().text_color(),
    );
    if response.has_focus() {
        let ring = crate::style_painters::solve_focus_ring_color(accent, ui.visuals().panel_fill);
        crate::style_painters::draw_focus_ring_color(ui.painter(), response.rect, 6.0, ring);
    }
    response.on_hover_text("Quick style & theme: UI style, color theme, and workspace layout");
    out
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    use crate::theme::CrystalGlassPreset;
    #[test]
    fn apply_curated_theme_preset_clears_custom_preset_and_syncs_color_wheel() {
        let mut theme = ThemeEngine::default();
        theme.custom_preset = Some(CrystalGlassPreset::Nord.metadata());
        let mut wheel = ColorWheelState::new();
        apply_curated_theme_preset(&mut theme, &mut wheel, CrystalGlassPreset::Neon);
        assert_eq!(theme.glass_preset, CrystalGlassPreset::Neon);
        assert!(theme.custom_preset.is_none());
        let expected = CrystalGlassPreset::Neon.metadata();
        assert_eq!(
            theme.active_preset_metadata().accent_hex,
            expected.accent_hex
        );
    }

    #[test]
    fn quick_appearance_button_opens_popover_and_dismisses_on_outside_click() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let mut theme = ThemeEngine::default();
        let mut wheel = ColorWheelState::new();
        let mut last_tint = DisplayMode::Green;
        let mut btn_center = egui::Pos2::ZERO;
        let mut btn_id = egui::Id::NULL;

        let mut out = ctx.run_ui(
            egui::RawInput {
                time: Some(0.1),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| {
                ui.horizontal(|ui| {
                    btn_id = ui.next_auto_id();
                    let _ = draw_quick_appearance_popover(
                        ui,
                        &mut theme,
                        &mut wheel,
                        &mut last_tint,
                        Color32::LIGHT_BLUE,
                        true,
                    );
                    btn_center = ui.min_rect().center();
                });
            },
        );
        out.textures_delta.clear();
        assert!(!egui::Popup::is_any_open(&ctx));

        for (step, events) in [
            vec![egui::Event::PointerMoved(btn_center)],
            vec![egui::Event::PointerButton {
                pos: btn_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: btn_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![],
        ]
        .into_iter()
        .enumerate()
        {
            let mut input = egui::RawInput {
                time: Some(0.2 + step as f64 * 0.05),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(std::mem::take(&mut input), |ui| {
                ui.horizontal(|ui| {
                    let _ = draw_quick_appearance_popover(
                        ui,
                        &mut theme,
                        &mut wheel,
                        &mut last_tint,
                        Color32::LIGHT_BLUE,
                        true,
                    );
                });
            });
            out.textures_delta.clear();
        }
        let popup_id = btn_id.with("popup");
        assert!(
            egui::Popup::is_id_open(&ctx, popup_id),
            "clicking Colors / Themes at {btn_center:?} should open popover"
        );
        if let Some(resp) = ctx.read_response(popup_id) {
            assert!(
                resp.rect.width() <= 320.0,
                "Colors / Themes popover width {} should stay compact",
                resp.rect.width()
            );
        }

        // Click outside the popup to verify clean click-outside dismissal.
        let outside = egui::pos2(900.0, 400.0);
        for (idx, events) in [
            vec![egui::Event::PointerMoved(outside)],
            vec![egui::Event::PointerButton {
                pos: outside,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::PointerButton {
                pos: outside,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![],
        ]
        .into_iter()
        .enumerate()
        {
            let mut input = egui::RawInput {
                time: Some(1.0 + idx as f64 * 0.05),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(std::mem::take(&mut input), |ui| {
                ui.horizontal(|ui| {
                    let _ = draw_quick_appearance_popover(
                        ui,
                        &mut theme,
                        &mut wheel,
                        &mut last_tint,
                        Color32::LIGHT_BLUE,
                        true,
                    );
                });
            });
            out.textures_delta.clear();
        }
        assert!(
            !egui::Popup::is_id_open(&ctx, popup_id),
            "clicking outside should close the Colors / Themes popover"
        );
        assert!(
            !egui::Popup::is_any_open(&ctx),
            "no popup should remain open after clicking outside"
        );
    }
}
