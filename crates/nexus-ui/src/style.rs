//! Orthogonal UI style system: 11 visual styles (`UiStyle`) composed with the 23
//! colour themes (`CrystalGlassPreset`).
//!
//! The style owns geometry, surface treatment, widget variants, typography and motion
//! (`StyleSpec`). The theme owns the hue ramp. [`resolve_surface_tokens`] merges both,
//! applies display saturation and `DisplayMode` first, then runs a deterministic
//! WCAG 2.2 contrast solver so every text token reaches >= 4.5:1 against its effective
//! surface (and the focus ring reaches >= 3.0:1).
//!
//! `unsafe` is forbidden by the crate-level `#![forbid(unsafe_code)]` in `lib.rs`.
#![forbid(unsafe_code)]

use egui::Color32;
use nexus_core::DisplayMode;
use nexus_core::tokens::InstrumentStyle;
use serde::{Deserialize, Serialize};

use crate::theme::{ThemePresetMetadata, apply_display_saturation_rgb};

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// Visual style family. Orthogonal to the colour theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UiStyle {
    #[default]
    ModernGlass,
    MacOs,
    KdePlasma,
    Windows11,
    Windows7,
    WindowsVista,
    WindowsXp,
    Retro,
    Futuristic,
    Minimalist,
    Fancy,
}

/// Grouping used by the Settings style picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StyleCategory {
    Modern,
    Classic,
    Aesthetic,
}

impl UiStyle {
    pub const ALL: [UiStyle; 11] = [
        UiStyle::ModernGlass,
        UiStyle::MacOs,
        UiStyle::KdePlasma,
        UiStyle::Windows11,
        UiStyle::Windows7,
        UiStyle::WindowsVista,
        UiStyle::WindowsXp,
        UiStyle::Retro,
        UiStyle::Futuristic,
        UiStyle::Minimalist,
        UiStyle::Fancy,
    ];

    #[inline]
    const fn index(self) -> usize {
        match self {
            UiStyle::ModernGlass => 0,
            UiStyle::MacOs => 1,
            UiStyle::KdePlasma => 2,
            UiStyle::Windows11 => 3,
            UiStyle::Windows7 => 4,
            UiStyle::WindowsVista => 5,
            UiStyle::WindowsXp => 6,
            UiStyle::Retro => 7,
            UiStyle::Futuristic => 8,
            UiStyle::Minimalist => 9,
            UiStyle::Fancy => 10,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            UiStyle::ModernGlass => "Modern Glass",
            UiStyle::MacOs => "macOS",
            UiStyle::KdePlasma => "KDE Plasma",
            UiStyle::Windows11 => "Windows 11",
            UiStyle::Windows7 => "Windows 7",
            UiStyle::WindowsVista => "Windows Vista",
            UiStyle::WindowsXp => "Windows XP",
            UiStyle::Retro => "Retro",
            UiStyle::Futuristic => "Futuristic",
            UiStyle::Minimalist => "Minimalist",
            UiStyle::Fancy => "Fancy",
        }
    }

    pub fn category(&self) -> StyleCategory {
        match self {
            UiStyle::ModernGlass | UiStyle::MacOs | UiStyle::KdePlasma | UiStyle::Windows11 => {
                StyleCategory::Modern
            }
            UiStyle::Windows7 | UiStyle::WindowsVista | UiStyle::WindowsXp => {
                StyleCategory::Classic
            }
            UiStyle::Retro | UiStyle::Futuristic | UiStyle::Minimalist | UiStyle::Fancy => {
                StyleCategory::Aesthetic
            }
        }
    }

    pub fn tagline(&self) -> &'static str {
        match self {
            UiStyle::ModernGlass => "Graphite neutrals, quiet hairlines, layered glass",
            UiStyle::MacOs => "Floating sidebar, optical rims, traffic-light inset",
            UiStyle::KdePlasma => "Breeze frames with a crisp highlight rail",
            UiStyle::Windows11 => "Mica surfaces and soft rounded corners",
            UiStyle::Windows7 => "Aero glass with a glossy top sheen",
            UiStyle::WindowsVista => "Dark Aero with a jewel rim",
            UiStyle::WindowsXp => "Luna gradient title bands and 3D borders",
            UiStyle::Retro => "CRT and VFD phosphor on a dark ground",
            UiStyle::Futuristic => "HUD corner brackets and glowing hairlines",
            UiStyle::Minimalist => "Swiss hairlines and bottom rules",
            UiStyle::Fancy => "Layered depth with a specular rim",
        }
    }

    #[inline]
    pub fn spec(&self) -> &'static StyleSpec {
        &STYLE_SPECS[self.index()]
    }
}

/// Workspace layout concept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorkspaceLayout {
    #[default]
    InstrumentConsole,
    BentoStudio,
}

impl WorkspaceLayout {
    pub const ALL: [WorkspaceLayout; 2] = [
        WorkspaceLayout::InstrumentConsole,
        WorkspaceLayout::BentoStudio,
    ];

    pub fn display_name(&self) -> &'static str {
        match self {
            WorkspaceLayout::InstrumentConsole => "Instrument Console",
            WorkspaceLayout::BentoStudio => "Bento Studio",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            WorkspaceLayout::InstrumentConsole => {
                "Instrument console with a quick popover and live settings preview"
            }
            WorkspaceLayout::BentoStudio => {
                "Expanding icon rail, 50/50 split hero and a three-column bento grid"
            }
        }
    }
}

/// User override for the instrument (meter) style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum InstrumentStyleOverride {
    #[default]
    Auto,
    Modern,
    RetroVfd,
}

impl InstrumentStyleOverride {
    /// `Auto` follows the UI style: `RetroVfd` for `UiStyle::Retro`, else `Modern`.
    pub fn resolve(&self, style: UiStyle) -> InstrumentStyle {
        match self {
            InstrumentStyleOverride::Auto => {
                if style == UiStyle::Retro {
                    InstrumentStyle::RetroVfd
                } else {
                    InstrumentStyle::Modern
                }
            }
            InstrumentStyleOverride::Modern => InstrumentStyle::Modern,
            InstrumentStyleOverride::RetroVfd => InstrumentStyle::RetroVfd,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BorderMode {
    Hairline,
    Bevel3D,
    AeroGlass,
    BracketCorners,
    RuleBottom,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GlassPreference {
    Preferred,
    Subtle,
    Opaque,
    AeroGloss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShadowTier {
    None,
    SoftNeutral,
    ElevatedLayered,
    GlowEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToggleVariant {
    LiquidPill,
    MacSwitch,
    BreezeSwitch,
    FluentSwitch,
    ClassicCheckbox,
    VfdLamp,
    HudSwitch,
    MinimalLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SliderVariant {
    LiquidTrack,
    MacTrack,
    BreezeTrack,
    FluentTrack,
    ClassicThumb,
    VfdSegments,
    HudRail,
    HairlineRail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TabVariant {
    SegmentedPill,
    UnderlineSweep,
    TabFolder,
    BracketRail,
    MinimalRule,
}

/// One card chrome treatment per `UiStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardChrome {
    ModernGlassSpecular,
    MacOsOpticalRim,
    KdeBreezeFrame,
    Windows11Mica,
    Windows7AeroGloss,
    VistaJewelRim,
    XpLunaGradient,
    RetroCrtBezel,
    FuturisticBrackets,
    MinimalistRule,
    FancyLayered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MeterVariant {
    SmoothBar,
    SegmentedVfd,
    GlossBar,
    HudTicks,
    HairlineProgress,
}

// ---------------------------------------------------------------------------
// StyleSpec
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeometrySpec {
    pub window_radius: f32,
    pub panel_radius: f32,
    pub card_radius: f32,
    pub control_radius: f32,
    pub pill_radius: f32,
    pub sidebar_width: f32,
    pub sidebar_floating: bool,
    pub sidebar_inset: f32,
    pub hairline_width: f32,
    pub border_mode: BorderMode,
    pub corner_bracket_len: f32,
    pub top_bar_height: f32,
    pub macos_traffic_light_inset: f32,
}

impl GeometrySpec {
    /// Nested radius: `max(0, outer - pad)`.
    #[inline]
    pub const fn inner_radius(outer: f32, pad: f32) -> f32 {
        let r = outer - pad;
        if r > 0.0 { r } else { 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSpec {
    pub glass_preference: GlassPreference,
    pub top_specular_alpha: f32,
    pub bevel_light_alpha: f32,
    pub bevel_dark_alpha: f32,
    pub inner_rim_width: f32,
    pub shadow_tier: ShadowTier,
    pub blur_scale: f32,
    pub tint_scale: f32,
    pub scanline_alpha: f32,
    pub phosphor_bloom: bool,
    pub luna_header_gradient: bool,
    pub aero_jewel_sheen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetSpec {
    pub toggle_variant: ToggleVariant,
    pub slider_variant: SliderVariant,
    pub tab_variant: TabVariant,
    pub card_chrome: CardChrome,
    pub meter_variant: MeterVariant,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypographySpec {
    pub prefer_monospace_ui: bool,
    /// 400..=600.
    pub heading_weight_max: u16,
    pub slashed_zero_telemetry: bool,
    pub sentence_case_labels: bool,
    pub density_scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSpec {
    pub spring_damping: f32,
    pub enter_ms: f32,
    pub exit_ms: f32,
    pub menu_ms: f32,
    pub popover_start_scale: f32,
    pub toggle_squash: f32,
    pub odometer_enabled: bool,
    pub accordion_glide: bool,
}

/// Zero-allocation, `const` style description.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyleSpec {
    pub style: UiStyle,
    pub geometry: GeometrySpec,
    pub surface: SurfaceSpec,
    pub widgets: WidgetSpec,
    pub typography: TypographySpec,
    pub motion: MotionSpec,
}

const fn motion(toggle_squash: f32, odometer_enabled: bool, accordion_glide: bool) -> MotionSpec {
    MotionSpec {
        spring_damping: 1.0,
        enter_ms: 220.0,
        exit_ms: 160.0,
        menu_ms: 250.0,
        popover_start_scale: 0.95,
        toggle_squash,
        odometer_enabled,
        accordion_glide,
    }
}

const fn typo(mono: bool, weight: u16, slashed: bool, density: f32) -> TypographySpec {
    TypographySpec {
        prefer_monospace_ui: mono,
        heading_weight_max: weight,
        slashed_zero_telemetry: slashed,
        sentence_case_labels: true,
        density_scale: density,
    }
}

pub static STYLE_SPECS: [StyleSpec; 11] = [
    // ModernGlass
    StyleSpec {
        style: UiStyle::ModernGlass,
        geometry: GeometrySpec {
            window_radius: 14.0,
            panel_radius: 12.0,
            card_radius: 10.0,
            control_radius: 7.0,
            pill_radius: 999.0,
            sidebar_width: 220.0,
            sidebar_floating: true,
            sidebar_inset: 8.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 44.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            top_specular_alpha: 0.10,
            bevel_light_alpha: 0.06,
            bevel_dark_alpha: 0.10,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::SoftNeutral,
            blur_scale: 1.0,
            tint_scale: 1.0,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::LiquidPill,
            slider_variant: SliderVariant::LiquidTrack,
            tab_variant: TabVariant::SegmentedPill,
            card_chrome: CardChrome::ModernGlassSpecular,
            meter_variant: MeterVariant::SmoothBar,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.08, true, true),
    },
    // MacOs
    StyleSpec {
        style: UiStyle::MacOs,
        geometry: GeometrySpec {
            window_radius: 12.0,
            panel_radius: 10.0,
            card_radius: 10.0,
            control_radius: 6.0,
            pill_radius: 999.0,
            sidebar_width: 228.0,
            sidebar_floating: true,
            sidebar_inset: 10.0,
            hairline_width: 0.5,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 52.0,
            macos_traffic_light_inset: 78.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            top_specular_alpha: 0.08,
            bevel_light_alpha: 0.05,
            bevel_dark_alpha: 0.08,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::ElevatedLayered,
            blur_scale: 1.2,
            tint_scale: 0.8,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::MacSwitch,
            slider_variant: SliderVariant::MacTrack,
            tab_variant: TabVariant::SegmentedPill,
            card_chrome: CardChrome::MacOsOpticalRim,
            meter_variant: MeterVariant::SmoothBar,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.06, true, true),
    },
    // KdePlasma
    StyleSpec {
        style: UiStyle::KdePlasma,
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 5.0,
            card_radius: 5.0,
            control_radius: 4.0,
            pill_radius: 999.0,
            sidebar_width: 216.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 40.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Subtle,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.04,
            bevel_dark_alpha: 0.12,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::SoftNeutral,
            blur_scale: 0.6,
            tint_scale: 1.0,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::BreezeSwitch,
            slider_variant: SliderVariant::BreezeTrack,
            tab_variant: TabVariant::UnderlineSweep,
            card_chrome: CardChrome::KdeBreezeFrame,
            meter_variant: MeterVariant::SmoothBar,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.05, true, true),
    },
    // Windows11
    StyleSpec {
        style: UiStyle::Windows11,
        geometry: GeometrySpec {
            window_radius: 8.0,
            panel_radius: 8.0,
            card_radius: 8.0,
            control_radius: 4.0,
            pill_radius: 999.0,
            sidebar_width: 240.0,
            sidebar_floating: false,
            sidebar_inset: 4.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 48.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Subtle,
            top_specular_alpha: 0.04,
            bevel_light_alpha: 0.04,
            bevel_dark_alpha: 0.10,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::SoftNeutral,
            blur_scale: 0.8,
            tint_scale: 0.6,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::FluentSwitch,
            slider_variant: SliderVariant::FluentTrack,
            tab_variant: TabVariant::UnderlineSweep,
            card_chrome: CardChrome::Windows11Mica,
            meter_variant: MeterVariant::SmoothBar,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.06, true, true),
    },
    // Windows7
    StyleSpec {
        style: UiStyle::Windows7,
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 4.0,
            card_radius: 4.0,
            control_radius: 3.0,
            pill_radius: 3.0,
            sidebar_width: 210.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::AeroGlass,
            corner_bracket_len: 0.0,
            top_bar_height: 30.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::AeroGloss,
            top_specular_alpha: 0.35,
            bevel_light_alpha: 0.30,
            bevel_dark_alpha: 0.25,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::ElevatedLayered,
            blur_scale: 1.0,
            tint_scale: 1.2,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::ClassicCheckbox,
            slider_variant: SliderVariant::ClassicThumb,
            tab_variant: TabVariant::TabFolder,
            card_chrome: CardChrome::Windows7AeroGloss,
            meter_variant: MeterVariant::GlossBar,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.0, false, false),
    },
    // WindowsVista
    StyleSpec {
        style: UiStyle::WindowsVista,
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 4.0,
            card_radius: 4.0,
            control_radius: 3.0,
            pill_radius: 3.0,
            sidebar_width: 210.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::AeroGlass,
            corner_bracket_len: 0.0,
            top_bar_height: 30.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::AeroGloss,
            top_specular_alpha: 0.28,
            bevel_light_alpha: 0.22,
            bevel_dark_alpha: 0.35,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::GlowEdge,
            blur_scale: 1.0,
            tint_scale: 1.4,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: true,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::ClassicCheckbox,
            slider_variant: SliderVariant::ClassicThumb,
            tab_variant: TabVariant::TabFolder,
            card_chrome: CardChrome::VistaJewelRim,
            meter_variant: MeterVariant::GlossBar,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.0, false, false),
    },
    // WindowsXp
    StyleSpec {
        style: UiStyle::WindowsXp,
        geometry: GeometrySpec {
            window_radius: 8.0,
            panel_radius: 3.0,
            card_radius: 3.0,
            control_radius: 3.0,
            pill_radius: 3.0,
            sidebar_width: 200.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Bevel3D,
            corner_bracket_len: 0.0,
            top_bar_height: 30.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            top_specular_alpha: 0.20,
            bevel_light_alpha: 0.55,
            bevel_dark_alpha: 0.40,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::None,
            blur_scale: 0.0,
            tint_scale: 1.0,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: true,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::ClassicCheckbox,
            slider_variant: SliderVariant::ClassicThumb,
            tab_variant: TabVariant::TabFolder,
            card_chrome: CardChrome::XpLunaGradient,
            meter_variant: MeterVariant::GlossBar,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.0, false, false),
    },
    // Retro
    StyleSpec {
        style: UiStyle::Retro,
        geometry: GeometrySpec {
            window_radius: 2.0,
            panel_radius: 0.0,
            card_radius: 0.0,
            control_radius: 0.0,
            pill_radius: 0.0,
            sidebar_width: 208.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Bevel3D,
            corner_bracket_len: 0.0,
            top_bar_height: 36.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.10,
            bevel_dark_alpha: 0.50,
            inner_rim_width: 2.0,
            shadow_tier: ShadowTier::GlowEdge,
            blur_scale: 0.0,
            tint_scale: 1.0,
            scanline_alpha: 0.08,
            phosphor_bloom: true,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::VfdLamp,
            slider_variant: SliderVariant::VfdSegments,
            tab_variant: TabVariant::BracketRail,
            card_chrome: CardChrome::RetroCrtBezel,
            meter_variant: MeterVariant::SegmentedVfd,
        },
        typography: typo(true, 400, true, 1.0),
        motion: motion(0.0, true, false),
    },
    // Futuristic
    StyleSpec {
        style: UiStyle::Futuristic,
        geometry: GeometrySpec {
            window_radius: 4.0,
            panel_radius: 2.0,
            card_radius: 2.0,
            control_radius: 2.0,
            pill_radius: 2.0,
            sidebar_width: 212.0,
            sidebar_floating: true,
            sidebar_inset: 6.0,
            hairline_width: 1.0,
            border_mode: BorderMode::BracketCorners,
            corner_bracket_len: 10.0,
            top_bar_height: 42.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            top_specular_alpha: 0.05,
            bevel_light_alpha: 0.0,
            bevel_dark_alpha: 0.0,
            inner_rim_width: 1.0,
            shadow_tier: ShadowTier::GlowEdge,
            blur_scale: 1.0,
            tint_scale: 1.3,
            scanline_alpha: 0.0,
            phosphor_bloom: true,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::HudSwitch,
            slider_variant: SliderVariant::HudRail,
            tab_variant: TabVariant::BracketRail,
            card_chrome: CardChrome::FuturisticBrackets,
            meter_variant: MeterVariant::HudTicks,
        },
        typography: typo(false, 500, true, 1.0),
        motion: motion(0.04, true, true),
    },
    // Minimalist
    StyleSpec {
        style: UiStyle::Minimalist,
        geometry: GeometrySpec {
            window_radius: 0.0,
            panel_radius: 0.0,
            card_radius: 0.0,
            control_radius: 2.0,
            pill_radius: 2.0,
            sidebar_width: 200.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::RuleBottom,
            corner_bracket_len: 0.0,
            top_bar_height: 40.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.0,
            bevel_dark_alpha: 0.0,
            inner_rim_width: 0.0,
            shadow_tier: ShadowTier::None,
            blur_scale: 0.0,
            tint_scale: 0.5,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::MinimalLine,
            slider_variant: SliderVariant::HairlineRail,
            tab_variant: TabVariant::MinimalRule,
            card_chrome: CardChrome::MinimalistRule,
            meter_variant: MeterVariant::HairlineProgress,
        },
        typography: typo(false, 500, false, 1.05),
        motion: motion(0.0, false, true),
    },
    // Fancy
    StyleSpec {
        style: UiStyle::Fancy,
        geometry: GeometrySpec {
            window_radius: 18.0,
            panel_radius: 16.0,
            card_radius: 14.0,
            control_radius: 9.0,
            pill_radius: 999.0,
            sidebar_width: 232.0,
            sidebar_floating: true,
            sidebar_inset: 12.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 48.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            top_specular_alpha: 0.18,
            bevel_light_alpha: 0.10,
            bevel_dark_alpha: 0.18,
            inner_rim_width: 1.5,
            shadow_tier: ShadowTier::ElevatedLayered,
            blur_scale: 1.3,
            tint_scale: 1.2,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::LiquidPill,
            slider_variant: SliderVariant::LiquidTrack,
            tab_variant: TabVariant::SegmentedPill,
            card_chrome: CardChrome::FancyLayered,
            meter_variant: MeterVariant::SmoothBar,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.10, true, true),
    },
];

// ---------------------------------------------------------------------------
// Environment + resolved tokens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvFlags {
    pub dark_mode: bool,
    pub reduced_motion: bool,
    pub reduced_transparency: bool,
    /// Wallpaper-derived minimum surface opacity, clamped to `[0, 1]`.
    pub wallpaper_opacity_floor: f32,
    pub on_battery: bool,
}

impl Default for EnvFlags {
    fn default() -> Self {
        Self {
            dark_mode: true,
            reduced_motion: false,
            reduced_transparency: false,
            wallpaper_opacity_floor: 0.0,
            on_battery: false,
        }
    }
}

/// Fully resolved, heap-free style tokens.
///
/// Fills are opaque RGB; the matching `*_alpha` is the effective opacity the surface
/// must be painted with. Text tokens are guaranteed >= 4.5:1 against every text-bearing
/// surface composited with its alpha over BOTH pure white and pure black backing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedStyleTokens {
    pub window_fill: Color32,
    pub window_alpha: f32,
    pub sidebar_fill: Color32,
    pub sidebar_alpha: f32,
    pub card_fill: Color32,
    pub card_alpha: f32,
    pub toolbar_fill: Color32,
    pub toolbar_alpha: f32,
    pub elevated_fill: Color32,
    pub elevated_alpha: f32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    /// Solved to >= 3.0:1 (non-essential / disabled text).
    pub text_muted: Color32,
    pub text_accent: Color32,
    pub accent: Color32,
    pub pill_bg: Color32,
    pub pill_fg: Color32,
    pub classic_header_bg_top: Color32,
    pub classic_header_bg_bottom: Color32,
    pub classic_header_fg: Color32,
    pub border: Color32,
    pub bevel_light: Color32,
    pub bevel_dark: Color32,
    pub specular: Color32,
    pub focus_ring: Color32,
    pub glass_enabled: bool,
    pub animation_time: f32,
    pub scanline_alpha: f32,
    pub odometer_enabled: bool,
}

impl ResolvedStyleTokens {
    /// The text-bearing surfaces as `(fill, alpha)` pairs.
    pub fn text_surfaces(&self) -> [(Color32, f32); 5] {
        [
            (self.window_fill, self.window_alpha),
            (self.sidebar_fill, self.sidebar_alpha),
            (self.card_fill, self.card_alpha),
            (self.toolbar_fill, self.toolbar_alpha),
            (self.elevated_fill, self.elevated_alpha),
        ]
    }
}

// ---------------------------------------------------------------------------
// WCAG maths
// ---------------------------------------------------------------------------

#[inline]
fn channel_linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2.x relative luminance of an (opaque) sRGB colour.
pub fn relative_luminance(c: Color32) -> f64 {
    0.2126 * channel_linear(c.r()) + 0.7152 * channel_linear(c.g()) + 0.0722 * channel_linear(c.b())
}

/// WCAG 2.x contrast ratio in `[1, 21]`; alpha is ignored.
pub fn contrast_ratio(a: Color32, b: Color32) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Quantizes an opacity to the 8-bit value a painter would actually use.
#[inline]
pub fn quantize_alpha(alpha: f32) -> f32 {
    (alpha.clamp(0.0, 1.0) * 255.0).round() / 255.0
}

/// Source-over composite of an opaque `fill` at `alpha` over an opaque `backing`.
pub fn composite_over(fill: Color32, alpha: f32, backing: Color32) -> Color32 {
    let a = quantize_alpha(alpha);
    let mix = |f: u8, b: u8| -> u8 {
        (a * f32::from(f) + (1.0 - a) * f32::from(b))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        mix(fill.r(), backing.r()),
        mix(fill.g(), backing.g()),
        mix(fill.b(), backing.b()),
    )
}

/// Worst-case composites of a surface: over pure white and over pure black backing.
/// Opaque surfaces (alpha >= 1) yield the fill twice.
pub fn worst_case_backings(fill: Color32, alpha: f32) -> [Color32; 2] {
    [
        composite_over(fill, alpha, Color32::WHITE),
        composite_over(fill, alpha, Color32::BLACK),
    ]
}

fn min_contrast(c: Color32, bgs: &[Color32]) -> f64 {
    bgs.iter()
        .map(|&b| contrast_ratio(c, b))
        .fold(f64::INFINITY, f64::min)
}

#[inline]
fn to_color(rgb: [f32; 3]) -> Color32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(q(rgb[0]), q(rgb[1]), q(rgb[2]))
}

#[inline]
fn to_rgb(c: Color32) -> [f32; 3] {
    [
        f32::from(c.r()) / 255.0,
        f32::from(c.g()) / 255.0,
        f32::from(c.b()) / 255.0,
    ]
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

const WHITE3: [f32; 3] = [1.0, 1.0, 1.0];
const BLACK3: [f32; 3] = [0.0, 0.0, 0.0];
const SOLVER_STEPS: u32 = 64;
/// Headroom used when conditioning surfaces so the pole colour clears 4.5:1 comfortably.
const SURFACE_TARGET: f64 = 4.75;
const TEXT_TARGET: f64 = 4.5;
const FOCUS_TARGET: f64 = 3.0;
/// Windows XP Luna toolbar gradient stops: #1C57C9 (top) -> #12409E (bottom).
const LUNA_TOOLBAR_TOP: [f32; 3] = [28.0 / 255.0, 87.0 / 255.0, 201.0 / 255.0];
const LUNA_TOOLBAR_BOTTOM: [f32; 3] = [18.0 / 255.0, 64.0 / 255.0, 158.0 / 255.0];

/// Which pole (light or dark) gives the higher worst-case contrast against `bgs`.
fn best_pole(bgs: &[Color32]) -> Color32 {
    if min_contrast(Color32::WHITE, bgs) >= min_contrast(Color32::BLACK, bgs) {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}

/// Deterministic hue-preserving luminance clamp. Steps `base` toward the pole that gives
/// higher contrast (linear sRGB mix toward black/white keeps HSV hue) and returns the
/// first colour that reaches `target` against every colour in `bgs`. Terminal fallback is
/// the pure pole itself.
pub fn solve_text_contrast(base: [f32; 3], bgs: &[Color32], target: f64) -> Color32 {
    let pole = best_pole(bgs);
    let pole3 = to_rgb(pole);
    for i in 0..=SOLVER_STEPS {
        let t = i as f32 / SOLVER_STEPS as f32;
        let c = to_color(lerp3(base, pole3, t));
        if min_contrast(c, bgs) >= target {
            return c;
        }
    }
    pole
}

/// Raises a surface's alpha (from `alpha` toward 1.0) until `pole` clears `target`
/// against both worst-case backings; if still short when opaque, pushes the fill toward
/// the anti-pole. Always terminates: a pure anti-pole fill gives 21:1.
fn condition_surface(rgb: [f32; 3], alpha: f32, pole: Color32, target: f64) -> (Color32, f32) {
    let mut a = quantize_alpha(alpha);
    let fill = to_color(rgb);
    loop {
        if min_contrast(pole, &worst_case_backings(fill, a)) >= target {
            return (fill, a);
        }
        if a >= 1.0 {
            break;
        }
        a = quantize_alpha(a + 2.0 / 255.0);
    }
    let anti = if pole == Color32::WHITE {
        BLACK3
    } else {
        WHITE3
    };
    for i in 1..=SOLVER_STEPS {
        let t = i as f32 / SOLVER_STEPS as f32;
        let f = to_color(lerp3(rgb, anti, t));
        if contrast_ratio(pole, f) >= target {
            return (f, 1.0);
        }
    }
    (to_color(anti), 1.0)
}

/// Conditions both stops of a header band so `pole` clears `target` on each.
fn condition_band(top: [f32; 3], bottom: [f32; 3], target: f64) -> (Color32, Color32, Color32) {
    let t0 = to_color(top);
    let b0 = to_color(bottom);
    let pole = best_pole(&[t0, b0]);
    let (t, _) = condition_surface(top, 1.0, pole, target);
    let (b, _) = condition_surface(bottom, 1.0, pole, target);
    (t, b, pole)
}

// ---------------------------------------------------------------------------
// Resolver
// ---------------------------------------------------------------------------

/// Merges `style` + theme + display mode + environment into contrast-safe tokens.
pub fn resolve_surface_tokens(
    style: UiStyle,
    theme_meta: &ThemePresetMetadata,
    display_mode: DisplayMode,
    display_saturation: f32,
    env: EnvFlags,
) -> ResolvedStyleTokens {
    let spec = style.spec();
    let sat = |rgb: [f32; 3]| apply_display_saturation_rgb(rgb, display_mode, display_saturation);

    // 1. Display saturation / DisplayMode first.
    let mut window = sat(theme_meta.window_bg_srgb);
    let mut sidebar = sat(theme_meta.sidebar_bg_srgb);
    let mut surface = sat(theme_meta.surface_bg_srgb);
    let accent = sat(theme_meta.accent_srgb);
    let text_accent_base = sat(theme_meta.text_accent_srgb);

    // Retro keeps phosphor on a dark CRT/VFD ground regardless of theme lightness.
    let is_retro = style == UiStyle::Retro;
    if is_retro {
        const CRT: [f32; 3] = [0.020, 0.035, 0.025];
        let k = if theme_meta.is_dark { 0.55 } else { 0.92 };
        window = lerp3(window, CRT, k);
        sidebar = lerp3(sidebar, CRT, k);
        surface = lerp3(surface, CRT, k);
    }

    // 2. Glass decision + base alphas.
    let glass_enabled = theme_meta.is_glass_enabled
        && !env.reduced_transparency
        && spec.surface.glass_preference != GlassPreference::Opaque;
    let wallpaper_floor = if env.wallpaper_opacity_floor.is_finite() {
        env.wallpaper_opacity_floor.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let base_alpha = if glass_enabled {
        let floor = theme_meta.glass_opacity_floor.clamp(0.0, 1.0);
        let a = match spec.surface.glass_preference {
            GlassPreference::Preferred | GlassPreference::AeroGloss => floor,
            GlassPreference::Subtle => floor + (1.0 - floor) * 0.5,
            GlassPreference::Opaque => 1.0,
        };
        a.max(wallpaper_floor)
    } else {
        1.0
    };
    let surf_alpha = |bias: f32| -> f32 {
        if glass_enabled {
            (base_alpha + bias).clamp(wallpaper_floor, 1.0)
        } else {
            1.0
        }
    };

    // 3. Pick the text pole from the opaque window colour (Retro: always light text).
    let pole = if is_retro {
        Color32::WHITE
    } else {
        best_pole(&[to_color(window)])
    };
    let pole3 = to_rgb(pole);
    let toolbar = window;
    let elevated = lerp3(surface, pole3, 0.04);

    // 4. Raise alpha first, then (if needed) push fills, so the pole clears every surface.
    let (window_fill, window_alpha) =
        condition_surface(window, surf_alpha(0.0), pole, SURFACE_TARGET);
    let (sidebar_fill, sidebar_alpha) =
        condition_surface(sidebar, surf_alpha(-0.04), pole, SURFACE_TARGET);
    let card_base_alpha = if style == UiStyle::ModernGlass {
        1.0
    } else {
        surf_alpha(0.04)
    };
    let (card_fill, card_alpha) = condition_surface(surface, card_base_alpha, pole, SURFACE_TARGET);
    let (toolbar_fill, toolbar_alpha) =
        condition_surface(toolbar, surf_alpha(-0.02), pole, SURFACE_TARGET);
    let (elevated_fill, elevated_alpha) =
        condition_surface(elevated, surf_alpha(0.10), pole, SURFACE_TARGET);

    let surfaces = [
        (window_fill, window_alpha),
        (sidebar_fill, sidebar_alpha),
        (card_fill, card_alpha),
        (toolbar_fill, toolbar_alpha),
        (elevated_fill, elevated_alpha),
    ];
    let mut bgs = [Color32::BLACK; 10];
    for (i, &(f, a)) in surfaces.iter().enumerate() {
        let w = worst_case_backings(f, a);
        bgs[i * 2] = w[0];
        bgs[i * 2 + 1] = w[1];
    }

    // 5. Text solve.
    let primary_base = if pole == Color32::WHITE {
        [0.95, 0.96, 0.97]
    } else {
        [0.08, 0.09, 0.10]
    };
    let text_primary = solve_text_contrast(primary_base, &bgs, TEXT_TARGET);
    let primary3 = to_rgb(text_primary);
    let text_secondary = solve_text_contrast(lerp3(primary3, window, 0.30), &bgs, TEXT_TARGET);
    let text_muted = solve_text_contrast(lerp3(primary3, window, 0.45), &bgs, 3.0);
    let text_accent = solve_text_contrast(text_accent_base, &bgs, TEXT_TARGET);

    // Pills: accent background, opaque.
    let pill_bg = to_color(accent);
    let pill_fg = solve_text_contrast(primary_base, &[pill_bg], TEXT_TARGET);

    // Classic header band (XP Luna gradient; others a flat elevated band).
    let (band_top, band_bottom) = if spec.surface.luna_header_gradient {
        // Fixed Luna toolbar blue (#1C57C9 -> #12409E) with a white title.
        (LUNA_TOOLBAR_TOP, LUNA_TOOLBAR_BOTTOM)
    } else {
        let e = to_rgb(elevated_fill);
        (e, e)
    };
    let (classic_header_bg_top, classic_header_bg_bottom, header_pole) =
        condition_band(band_top, band_bottom, SURFACE_TARGET);
    let header_base = if header_pole == Color32::WHITE {
        [0.97, 0.98, 1.0]
    } else {
        [0.05, 0.06, 0.08]
    };
    let classic_header_fg = if spec.surface.luna_header_gradient {
        Color32::WHITE
    } else {
        solve_text_contrast(
            header_base,
            &[classic_header_bg_top, classic_header_bg_bottom],
            TEXT_TARGET,
        )
    };

    // 6. Focus ring: maximise the minimum ratio against window / sidebar / card.
    let ring_bgs = [bgs[0], bgs[1], bgs[2], bgs[3], bgs[4], bgs[5]];
    let candidates = [
        solve_text_contrast(accent, &ring_bgs, FOCUS_TARGET),
        text_accent,
        text_primary,
        Color32::WHITE,
        Color32::BLACK,
    ];
    let mut focus_ring = candidates[0];
    let mut best = min_contrast(focus_ring, &ring_bgs);
    for &c in &candidates[1..] {
        let r = min_contrast(c, &ring_bgs);
        if r > best {
            best = r;
            focus_ring = c;
        }
    }

    // 7. Chrome colours.
    let a8 = |a: f32| (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    let border_rgb = to_color(lerp3(to_rgb(window_fill), pole3, 0.22));
    let border =
        Color32::from_rgba_unmultiplied(border_rgb.r(), border_rgb.g(), border_rgb.b(), 255);
    let bevel_light =
        Color32::from_rgba_unmultiplied(255, 255, 255, a8(spec.surface.bevel_light_alpha));
    let bevel_dark = Color32::from_rgba_unmultiplied(0, 0, 0, a8(spec.surface.bevel_dark_alpha));
    let specular = Color32::from_rgba_unmultiplied(
        255,
        255,
        255,
        a8(if glass_enabled {
            spec.surface.top_specular_alpha
        } else {
            spec.surface.top_specular_alpha * 0.5
        }),
    );

    let reduced = env.reduced_motion;
    ResolvedStyleTokens {
        window_fill,
        window_alpha,
        sidebar_fill,
        sidebar_alpha,
        card_fill,
        card_alpha,
        toolbar_fill,
        toolbar_alpha,
        elevated_fill,
        elevated_alpha,
        text_primary,
        text_secondary,
        text_muted,
        text_accent,
        accent: pill_bg,
        pill_bg,
        pill_fg,
        classic_header_bg_top,
        classic_header_bg_bottom,
        classic_header_fg,
        border,
        bevel_light,
        bevel_dark,
        specular,
        focus_ring,
        glass_enabled,
        animation_time: if reduced {
            0.0
        } else {
            spec.motion.enter_ms / 1000.0
        },
        scanline_alpha: if reduced {
            0.0
        } else {
            spec.surface.scanline_alpha
        },
        odometer_enabled: spec.motion.odometer_enabled && !reduced,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::CrystalGlassPreset;

    fn assert_tokens(t: &ResolvedStyleTokens, ctx: &str, worst: &mut f64) {
        let mut bgs = Vec::with_capacity(10);
        for (f, a) in t.text_surfaces() {
            bgs.extend_from_slice(&worst_case_backings(f, a));
        }
        for (name, c) in [
            ("text_primary", t.text_primary),
            ("text_secondary", t.text_secondary),
            ("text_accent", t.text_accent),
        ] {
            let r = min_contrast(c, &bgs);
            *worst = worst.min(r);
            assert!(r >= 4.5, "{ctx}: {name} {r:.3}:1");
        }
        let r = contrast_ratio(t.pill_fg, t.pill_bg);
        *worst = worst.min(r);
        assert!(r >= 4.5, "{ctx}: pill_fg {r:.3}:1");
        let r = min_contrast(
            t.classic_header_fg,
            &[t.classic_header_bg_top, t.classic_header_bg_bottom],
        );
        *worst = worst.min(r);
        assert!(r >= 4.5, "{ctx}: classic_header_fg {r:.3}:1");
        let ring_bgs = &bgs[0..6];
        let r = min_contrast(t.focus_ring, ring_bgs);
        assert!(r >= 3.0, "{ctx}: focus_ring {r:.3}:1");
    }

    #[test]
    fn windows_xp_toolbar_is_fixed_luna_blue_with_white_title() {
        let base = CrystalGlassPreset::ALL[0].metadata();
        let t = resolve_surface_tokens(
            UiStyle::WindowsXp,
            &base,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(t.classic_header_bg_top, Color32::from_rgb(0x1C, 0x57, 0xC9));
        assert_eq!(
            t.classic_header_bg_bottom,
            Color32::from_rgb(0x12, 0x40, 0x9E)
        );
        assert_eq!(t.classic_header_fg, Color32::WHITE);
        let r = min_contrast(
            t.classic_header_fg,
            &[t.classic_header_bg_top, t.classic_header_bg_bottom],
        );
        assert!(r >= 6.4, "luna header contrast {r:.3}:1");
    }

    #[test]
    fn style_contrast_matrix_253_combinations() {
        assert_eq!(UiStyle::ALL.len() * CrystalGlassPreset::ALL.len(), 253);
        let mut worst = f64::INFINITY;
        let mut cases = 0usize;
        for preset in CrystalGlassPreset::ALL {
            let base = preset.metadata();
            for glass in [false, true] {
                let mut meta = base.clone();
                meta.is_glass_enabled = glass;
                for style in UiStyle::ALL {
                    for floor in [0.0_f32, 0.87] {
                        for (mode, s) in [
                            (DisplayMode::Color, 1.0_f32),
                            (DisplayMode::Color, 0.0),
                            (DisplayMode::Color, 1.5),
                            (DisplayMode::Mono, 1.5),
                            (DisplayMode::Green, 1.0),
                        ] {
                            let env = EnvFlags {
                                wallpaper_opacity_floor: floor,
                                ..EnvFlags::default()
                            };
                            let t = resolve_surface_tokens(style, &meta, mode, s, env);
                            let ctx = format!(
                                "{style:?} x {preset:?} glass={glass} floor={floor} {mode:?} sat={s}"
                            );
                            assert_tokens(&t, &ctx, &mut worst);
                            cases += 1;
                        }
                    }
                }
            }
        }
        eprintln!("style matrix: {cases} cases, worst text ratio {worst:.3}:1");
        assert!(worst >= 4.5);
    }

    #[test]
    fn style_wcag_reference_values() {
        assert!((contrast_ratio(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 1e-9);
        let grey = Color32::from_rgb(0x76, 0x76, 0x76);
        let r = contrast_ratio(grey, Color32::WHITE);
        assert!((r - 4.54).abs() < 0.01, "{r}");
    }

    #[test]
    fn style_solver_terminal_fallback_is_pure_pole() {
        // A mid grey against mid grey cannot reach 21:1; the solver must return a pole.
        let bg = Color32::from_rgb(119, 119, 119);
        let c = solve_text_contrast([0.47, 0.47, 0.47], &[bg], 21.0);
        assert!(c == Color32::WHITE || c == Color32::BLACK);
    }

    #[test]
    fn style_inner_radius() {
        assert_eq!(GeometrySpec::inner_radius(12.0, 4.0), 8.0);
        assert_eq!(GeometrySpec::inner_radius(4.0, 12.0), 0.0);
        const R: f32 = GeometrySpec::inner_radius(10.0, 10.0);
        assert_eq!(R, 0.0);
    }

    #[test]
    fn style_reduced_motion_gates() {
        let meta = CrystalGlassPreset::ALL[0].metadata();
        let env = EnvFlags {
            reduced_motion: true,
            ..EnvFlags::default()
        };
        let t = resolve_surface_tokens(UiStyle::Retro, &meta, DisplayMode::Color, 1.0, env);
        assert_eq!(t.animation_time, 0.0);
        assert_eq!(t.scanline_alpha, 0.0);
        assert!(!t.odometer_enabled);
        let t = resolve_surface_tokens(
            UiStyle::Retro,
            &meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert!(t.animation_time > 0.0);
        assert!(t.scanline_alpha > 0.0);
        assert!(t.odometer_enabled);
    }

    #[test]
    fn style_reduced_transparency_gate() {
        let mut meta = CrystalGlassPreset::ALL[0].metadata();
        meta.is_glass_enabled = true;
        let env = EnvFlags {
            reduced_transparency: true,
            ..EnvFlags::default()
        };
        let t = resolve_surface_tokens(UiStyle::ModernGlass, &meta, DisplayMode::Color, 1.0, env);
        assert!(!t.glass_enabled);
        for (_, a) in t.text_surfaces() {
            assert_eq!(a, 1.0);
        }
        let t = resolve_surface_tokens(
            UiStyle::ModernGlass,
            &meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert!(t.glass_enabled);
    }

    #[test]
    fn modern_glass_cards_are_opaque_while_floating_chrome_stays_translucent() {
        let mut meta = CrystalGlassPreset::NexusDefault.metadata();
        meta.is_glass_enabled = true;
        let t = resolve_surface_tokens(
            UiStyle::ModernGlass,
            &meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert!(t.glass_enabled);
        assert_eq!(t.card_alpha, 1.0);
        assert!(t.sidebar_alpha < 1.0);
        assert!(t.window_alpha < 1.0);
        assert!(t.toolbar_alpha < 1.0);
    }

    #[test]
    fn style_metadata_and_overrides() {
        for (i, s) in UiStyle::ALL.iter().enumerate() {
            assert_eq!(s.spec().style, *s);
            assert_eq!(s.index(), i);
            assert!(!s.display_name().is_empty() && !s.tagline().is_empty());
            let w = s.spec().typography.heading_weight_max;
            assert!((400..=600).contains(&w));
        }
        assert!(UiStyle::Retro.spec().typography.prefer_monospace_ui);
        assert_eq!(UiStyle::WindowsXp.category(), StyleCategory::Classic);
        assert_eq!(
            InstrumentStyleOverride::Auto.resolve(UiStyle::Retro),
            InstrumentStyle::RetroVfd
        );
        assert_eq!(
            InstrumentStyleOverride::Auto.resolve(UiStyle::MacOs),
            InstrumentStyle::Modern
        );
        assert_eq!(WorkspaceLayout::ALL.len(), 2);
    }
}
