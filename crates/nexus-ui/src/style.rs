//! Orthogonal UI style system: 13 visual styles (`UiStyle`) composed with the 23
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

use crate::theme::{CrystalGlassPreset, ThemePresetMetadata, apply_display_saturation_rgb};

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

/// Visual style family. Orthogonal to the colour theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UiStyle {
    #[serde(alias = "MacOs")]
    MacOs27,
    Windows11,
    #[serde(alias = "KdePlasma")]
    KdePlasma68,
    #[default]
    #[serde(alias = "ModernGlass", alias = "Fancy")]
    NexusModern,
    #[serde(alias = "WindowsXp")]
    Windows7,
    WindowsVista,
    Retro,
    SteamOs,
    Anime,
    #[serde(alias = "Futuristic")]
    Jarvis,
    Minimalist,
    Sakura,
    SteamPunk,
}

/// Grouping used by the Settings style picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StyleCategory {
    Modern,
    Classic,
    #[serde(alias = "Aesthetic")]
    Custom,
}

impl UiStyle {
    pub const ALL: [UiStyle; 13] = [
        UiStyle::MacOs27,
        UiStyle::Windows11,
        UiStyle::KdePlasma68,
        UiStyle::NexusModern,
        UiStyle::Windows7,
        UiStyle::WindowsVista,
        UiStyle::Retro,
        UiStyle::SteamOs,
        UiStyle::Anime,
        UiStyle::Jarvis,
        UiStyle::Minimalist,
        UiStyle::Sakura,
        UiStyle::SteamPunk,
    ];

    /// First-launch default matching the host operating system.
    ///
    /// Existing saved `preferences.json` files keep their explicit (or alias-mapped)
    /// `ui_style`; only fresh profiles use this host-OS default.
    pub const fn default_for_host_os() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs27
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows11
        }
        #[cfg(target_os = "linux")]
        {
            Self::KdePlasma68
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Self::NexusModern
        }
    }

    #[inline]
    const fn index(self) -> usize {
        match self {
            UiStyle::MacOs27 => 0,
            UiStyle::Windows11 => 1,
            UiStyle::KdePlasma68 => 2,
            UiStyle::NexusModern => 3,
            UiStyle::Windows7 => 4,
            UiStyle::WindowsVista => 5,
            UiStyle::Retro => 6,
            UiStyle::SteamOs => 7,
            UiStyle::Anime => 8,
            UiStyle::Jarvis => 9,
            UiStyle::Minimalist => 10,
            UiStyle::Sakura => 11,
            UiStyle::SteamPunk => 12,
        }
    }

    pub fn display_name(&self) -> &'static str {
        STYLE_MANIFESTS[self.index()].display_name
    }

    pub fn category(&self) -> StyleCategory {
        STYLE_MANIFESTS[self.index()].category
    }

    #[inline]
    pub const fn manifest(self) -> &'static StyleManifest {
        &STYLE_MANIFESTS[self.index()]
    }

    pub fn tagline(&self) -> &'static str {
        match self {
            UiStyle::MacOs27 => "Floating Liquid Glass chrome over a solid content canvas",
            UiStyle::Windows11 => "Mica backdrop with solid raised Fluent cards",
            UiStyle::KdePlasma68 => "Breeze Union panes with crisp 1 px structural lines",
            UiStyle::NexusModern => "Calm obsidian studio surfaces with opt-in NexusGlass",
            UiStyle::Windows7 => "Daylight Aero glass with a luminous top sheen",
            UiStyle::WindowsVista => "Dark smoked Aero glass with aurora jewel rims",
            UiStyle::Retro => "Vintage gunmetal VFD instrument deck with glowing segments",
            UiStyle::SteamOs => "Dark navy console tiles with crisp white focus halos",
            UiStyle::Anime => "Cel-shaded ink borders and chamfered cyber-anime panels",
            UiStyle::Jarvis => "Deep obsidian HUD with corner brackets and arc rings",
            UiStyle::Minimalist => "Swiss daylight paper with 1 px hairlines and zero glass",
            UiStyle::Sakura => "Warm washi ivory daylight cards with soft rose accents",
            UiStyle::SteamPunk => "Riveted dark iron chassis with brass bezels and dials",
        }
    }

    #[inline]
    pub fn spec(&self) -> &'static StyleSpec {
        &STYLE_SPECS[self.index()]
    }

    /// True when the style mandates opaque surfaces (Precedence Rule #4).
    #[inline]
    pub const fn is_opaque_style(self) -> bool {
        matches!(self.manifest().glass_preference, GlassPreference::Opaque)
    }

    /// Parses a CLI/slug name into a [`UiStyle`] (case-insensitive, ignoring hyphens/spaces).
    pub fn from_slug(raw: &str) -> Option<Self> {
        let norm: String = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match norm.as_str() {
            "macos27" | "macos" | "liquidglass" => Some(Self::MacOs27),
            "windows11" | "win11" | "fluent" => Some(Self::Windows11),
            "kdeplasma68" | "kdeplasma" | "kde" | "breeze" => Some(Self::KdePlasma68),
            "nexusmodern" | "nexus" | "modernglass" | "fancy" => Some(Self::NexusModern),
            "windows7" | "win7" | "windowsxp" => Some(Self::Windows7),
            "windowsvista" | "vista" => Some(Self::WindowsVista),
            "retro" | "vfd" => Some(Self::Retro),
            "steamos" | "steam" => Some(Self::SteamOs),
            "anime" | "cyberanime" => Some(Self::Anime),
            "jarvis" | "futuristic" | "hud" => Some(Self::Jarvis),
            "minimalist" | "swiss" => Some(Self::Minimalist),
            "sakura" | "cherryblossom" => Some(Self::Sakura),
            "steampunk" | "brass" => Some(Self::SteamPunk),
            _ => None,
        }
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

/// Controls whether interior data cards stay opaque even while window/sidebar glass is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardSurfacePolicy {
    /// Solid opaque interior cards (`card_base_alpha = 1.0`), keeping optical glass on outer chrome.
    OpaqueCards,
    /// Contrast-conditioned translucent Aero gloss cards (Windows 7 and Windows Vista only).
    AeroGlossCards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShadowTier {
    None,
    SoftNeutral,
    ElevatedLayered,
    GlowEdge,
}

/// Declarative top-toolbar overlay accent painted over the luminance-floored toolbar fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarChrome {
    Plain,
    AeroTopSheen,
    MinimalistRule,
    RetroAccentRule,
    JarvisHudRail,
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
    MacOsOpticalRim,
    Windows11Mica,
    KdeBreezeFrame,
    NexusModernSpecular,
    Windows7AeroGloss,
    VistaJewelRim,
    RetroCrtBezel,
    SteamOsConsoleTile,
    AnimeInkFrame,
    JarvisHudBrackets,
    MinimalistRule,
    SakuraWashiCard,
    SteamPunkBrassBezel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MeterVariant {
    SmoothBar,
    FlatStrip,
    SegmentedVfd,
    GlossBar,
    HudTicks,
    HairlineProgress,
}

/// Active sidebar navigation indicator geometry driven purely by `WidgetSpec`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NavIndicatorStyle {
    /// Rounded pill bleeding outward by `GeometrySpec::active_pill_bleed` (`MacOs27`, `NexusModern`).
    PillBleed,
    /// `3 px` rounded vertical left accent indicator pill (`Windows11` NavigationView).
    LeftAccentPill,
    /// Flush `3 px` Plasma highlight rail along the left edge (`KdePlasma68` Breeze).
    LeftHighlightRail,
    /// Beveled glossy Aero selection pill (`Windows7` sky-blue, `WindowsVista` emerald-teal aurora).
    AeroBevelPill,
    /// Borderless Swiss dot indicator with zero background fill (`Minimalist` Braun signal-orange dot).
    MinimalistDot,
    /// Machined recessed push-button plate with glowing indicator LED (`Retro` hardware rack).
    RackLedButton,
}

impl NavIndicatorStyle {
    /// Whether the active sidebar icon should shift to `tokens.chrome_accent`.
    /// `MinimalistDot` and `RackLedButton` keep primary ink so signal accents stay on the dot/LED.
    #[inline]
    pub const fn tints_active_icon(self) -> bool {
        !matches!(self, Self::MinimalistDot | Self::RackLedButton)
    }
}

/// Five reusable shell frame archetypes shared across all 13 `UiStyle`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShellArchetype {
    /// Floating rounded inset sidebar (`MacOs27`, `NexusModern`, `Sakura`).
    FloatingSidebar,
    /// Flush docked left sidebar (`Windows11`, `KdePlasma68`, `Windows7`, `WindowsVista`, `Minimalist`).
    DockedSidebar,
    /// Top 4-hub navigation bar plus compact secondary sub-tab strip (`SteamOs`, `Jarvis`).
    TopConsoleNav,
    /// Machined rack selector bank (`Retro`, `SteamPunk`).
    HardwareRack,
    /// Angled cyber-deck rail with chamfered markers (`Anime`).
    AngledDeck,
}

impl ShellArchetype {
    pub const ALL: [Self; 5] = [
        Self::FloatingSidebar,
        Self::DockedSidebar,
        Self::TopConsoleNav,
        Self::HardwareRack,
        Self::AngledDeck,
    ];
}

/// Declarative Dashboard blueprint family for each style (consumed in Wave 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DashboardArchetype {
    StudioGrid,
    FluentTiles,
    BreezeWorkbench,
    AeroGadgets,
    VfdDeck,
    ConsoleHub,
    CyberDeck,
    ArcCommand,
    SwissEditorial,
    WashiCalm,
    BrassGaugePanel,
}

/// Font pairing profile declared per style (resolved from startup-loaded font atlas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontProfile {
    NativeSans,
    BreezeSans,
    ClassicSegoe,
    RetroMono,
    ConsoleSans,
    CyberGeometric,
    SwissGrotesk,
    WashiSans,
    BrassSerif,
}

/// Vector icon styling family declared per style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IconSetId {
    Monoline,
    Fluent,
    Breeze,
    AeroShaded,
    VfdGlyph,
    ConsoleGlyph,
    CyberSharp,
    HudVector,
    Hairline,
    SakuraLine,
    BrassEngraved,
}

/// Signature default polarity for a style before user overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DefaultPolarity {
    OsAuto,
    Dark,
    Light,
}

/// Where the primary Settings button appears in shell chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SettingsEntryStyle {
    /// Compact footer/header icon paired with macOS App Menu and `Cmd/Ctrl+,`.
    IconPlusAppMenu,
    /// Labeled pinned `Settings` row in the sidebar footer.
    PinnedLabeledRow,
}

/// Primary hero gauge metaphor rendered by `WidgetKit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GaugeMetaphor {
    SmoothBar,
    GlossBar,
    SegmentedVfd,
    AnalogDial,
    ArcRing,
    HairlineBar,
}

/// Static-by-default chrome accent painted in one pass by `SurfacePainter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AmbientChromeAccent {
    None,
    SpecularTopSheen,
    AeroDiagonalSheen,
    VfdScanlineRule,
    ConsoleFocusFrame,
    CyberChamferStrip,
    HudCornerBrackets,
    SwissBottomRule,
    SakuraBlossomCorner,
    BrassRivets,
}

/// Critically damped motion profile (`damping_ratio == 1.0`, zero bounce/overshoot).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionProfile {
    pub damping_ratio: f32,
    pub nav_omega: f32,
    pub tab_glide_omega: f32,
    pub slideover_omega: f32,
    pub odometer_omega: f32,
    pub toast_omega: f32,
    pub popover_enter_ms: f32,
    pub popover_exit_ms: f32,
    pub popover_start_scale: f32,
    pub toggle_squash: f32,
}

/// Const manifest describing a style's shell archetype, typography, icons, motion, and pairings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyleManifest {
    pub style: UiStyle,
    pub display_name: &'static str,
    pub category: StyleCategory,
    pub shell_archetype: ShellArchetype,
    pub dashboard_archetype: DashboardArchetype,
    pub font_profile: FontProfile,
    pub icon_set: IconSetId,
    pub motion_profile: MotionProfile,
    pub default_polarity: DefaultPolarity,
    pub paired_preset: CrystalGlassPreset,
    pub glass_preference: GlassPreference,
    pub card_surface_policy: CardSurfacePolicy,
    pub settings_entry: SettingsEntryStyle,
    pub primary_gauge: GaugeMetaphor,
    pub ambient_accent: AmbientChromeAccent,
    /// True for modern styles using `liquid.rs` capsule toggles/sliders; false for native classic controls.
    pub uses_liquid_controls: bool,
}

const fn critically_damped_profile(
    nav_omega: f32,
    tab_glide_omega: f32,
    slideover_omega: f32,
    toggle_squash: f32,
) -> MotionProfile {
    MotionProfile {
        damping_ratio: 1.0,
        nav_omega,
        tab_glide_omega,
        slideover_omega,
        odometer_omega: 14.0,
        toast_omega: 18.0,
        popover_enter_ms: 250.0,
        popover_exit_ms: 160.0,
        popover_start_scale: 0.95,
        toggle_squash,
    }
}

pub const STYLE_MANIFESTS: [StyleManifest; 13] = [
    StyleManifest {
        style: UiStyle::MacOs27,
        display_name: "macOS 27",
        category: StyleCategory::Modern,
        shell_archetype: ShellArchetype::FloatingSidebar,
        dashboard_archetype: DashboardArchetype::StudioGrid,
        font_profile: FontProfile::NativeSans,
        icon_set: IconSetId::Monoline,
        motion_profile: critically_damped_profile(16.0, 20.0, 18.0, 0.06),
        default_polarity: DefaultPolarity::OsAuto,
        paired_preset: CrystalGlassPreset::NexusDefault,
        glass_preference: GlassPreference::Preferred,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::IconPlusAppMenu,
        primary_gauge: GaugeMetaphor::SmoothBar,
        ambient_accent: AmbientChromeAccent::SpecularTopSheen,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::Windows11,
        display_name: "Windows 11",
        category: StyleCategory::Modern,
        shell_archetype: ShellArchetype::DockedSidebar,
        dashboard_archetype: DashboardArchetype::FluentTiles,
        font_profile: FontProfile::NativeSans,
        icon_set: IconSetId::Fluent,
        motion_profile: critically_damped_profile(16.0, 22.0, 18.0, 0.06),
        default_polarity: DefaultPolarity::OsAuto,
        paired_preset: CrystalGlassPreset::NexusDefault,
        glass_preference: GlassPreference::Subtle,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::SmoothBar,
        ambient_accent: AmbientChromeAccent::SpecularTopSheen,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::KdePlasma68,
        display_name: "KDE Plasma 6.8",
        category: StyleCategory::Modern,
        shell_archetype: ShellArchetype::DockedSidebar,
        dashboard_archetype: DashboardArchetype::BreezeWorkbench,
        font_profile: FontProfile::BreezeSans,
        icon_set: IconSetId::Breeze,
        motion_profile: critically_damped_profile(18.0, 24.0, 20.0, 0.05),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::KdeBreezeDark,
        glass_preference: GlassPreference::Subtle,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::SmoothBar,
        ambient_accent: AmbientChromeAccent::None,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::NexusModern,
        display_name: "Nexus Modern",
        category: StyleCategory::Modern,
        shell_archetype: ShellArchetype::FloatingSidebar,
        dashboard_archetype: DashboardArchetype::StudioGrid,
        font_profile: FontProfile::NativeSans,
        icon_set: IconSetId::Monoline,
        motion_profile: critically_damped_profile(16.0, 20.0, 18.0, 0.08),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::CrystalGlass,
        glass_preference: GlassPreference::Preferred,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::SmoothBar,
        ambient_accent: AmbientChromeAccent::SpecularTopSheen,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::Windows7,
        display_name: "Windows 7",
        category: StyleCategory::Classic,
        shell_archetype: ShellArchetype::DockedSidebar,
        dashboard_archetype: DashboardArchetype::AeroGadgets,
        font_profile: FontProfile::ClassicSegoe,
        icon_set: IconSetId::AeroShaded,
        motion_profile: critically_damped_profile(20.0, 24.0, 20.0, 0.0),
        default_polarity: DefaultPolarity::Light,
        paired_preset: CrystalGlassPreset::CleanLight,
        glass_preference: GlassPreference::AeroGloss,
        card_surface_policy: CardSurfacePolicy::AeroGlossCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::GlossBar,
        ambient_accent: AmbientChromeAccent::AeroDiagonalSheen,
        uses_liquid_controls: false,
    },
    StyleManifest {
        style: UiStyle::WindowsVista,
        display_name: "Windows Vista",
        category: StyleCategory::Classic,
        shell_archetype: ShellArchetype::DockedSidebar,
        dashboard_archetype: DashboardArchetype::AeroGadgets,
        font_profile: FontProfile::ClassicSegoe,
        icon_set: IconSetId::AeroShaded,
        motion_profile: critically_damped_profile(20.0, 24.0, 20.0, 0.0),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::OceanDepth,
        glass_preference: GlassPreference::AeroGloss,
        card_surface_policy: CardSurfacePolicy::AeroGlossCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::AnalogDial,
        ambient_accent: AmbientChromeAccent::AeroDiagonalSheen,
        uses_liquid_controls: false,
    },
    StyleManifest {
        style: UiStyle::Retro,
        display_name: "Retro",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::HardwareRack,
        dashboard_archetype: DashboardArchetype::VfdDeck,
        font_profile: FontProfile::RetroMono,
        icon_set: IconSetId::VfdGlyph,
        motion_profile: critically_damped_profile(24.0, 28.0, 22.0, 0.0),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::Techno,
        glass_preference: GlassPreference::Opaque,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::SegmentedVfd,
        ambient_accent: AmbientChromeAccent::VfdScanlineRule,
        uses_liquid_controls: false,
    },
    StyleManifest {
        style: UiStyle::SteamOs,
        display_name: "SteamOS",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::TopConsoleNav,
        dashboard_archetype: DashboardArchetype::ConsoleHub,
        font_profile: FontProfile::ConsoleSans,
        icon_set: IconSetId::ConsoleGlyph,
        motion_profile: critically_damped_profile(18.0, 22.0, 20.0, 0.05),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::Nord,
        glass_preference: GlassPreference::Opaque,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::IconPlusAppMenu,
        primary_gauge: GaugeMetaphor::SmoothBar,
        ambient_accent: AmbientChromeAccent::ConsoleFocusFrame,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::Anime,
        display_name: "Anime",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::AngledDeck,
        dashboard_archetype: DashboardArchetype::CyberDeck,
        font_profile: FontProfile::CyberGeometric,
        icon_set: IconSetId::CyberSharp,
        motion_profile: critically_damped_profile(20.0, 26.0, 22.0, 0.06),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::Anime,
        glass_preference: GlassPreference::Opaque,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::SegmentedVfd,
        ambient_accent: AmbientChromeAccent::CyberChamferStrip,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::Jarvis,
        display_name: "JARVIS",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::TopConsoleNav,
        dashboard_archetype: DashboardArchetype::ArcCommand,
        font_profile: FontProfile::CyberGeometric,
        icon_set: IconSetId::HudVector,
        motion_profile: critically_damped_profile(18.0, 24.0, 20.0, 0.04),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::Futuristic,
        glass_preference: GlassPreference::Preferred,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::IconPlusAppMenu,
        primary_gauge: GaugeMetaphor::ArcRing,
        ambient_accent: AmbientChromeAccent::HudCornerBrackets,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::Minimalist,
        display_name: "Minimalist",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::DockedSidebar,
        dashboard_archetype: DashboardArchetype::SwissEditorial,
        font_profile: FontProfile::SwissGrotesk,
        icon_set: IconSetId::Hairline,
        motion_profile: critically_damped_profile(22.0, 26.0, 22.0, 0.0),
        default_polarity: DefaultPolarity::Light,
        paired_preset: CrystalGlassPreset::Minimalist,
        glass_preference: GlassPreference::Opaque,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::HairlineBar,
        ambient_accent: AmbientChromeAccent::SwissBottomRule,
        uses_liquid_controls: false,
    },
    StyleManifest {
        style: UiStyle::Sakura,
        display_name: "Sakura",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::FloatingSidebar,
        dashboard_archetype: DashboardArchetype::WashiCalm,
        font_profile: FontProfile::WashiSans,
        icon_set: IconSetId::SakuraLine,
        motion_profile: critically_damped_profile(15.0, 19.0, 17.0, 0.06),
        default_polarity: DefaultPolarity::Light,
        paired_preset: CrystalGlassPreset::CherryBlossom,
        glass_preference: GlassPreference::Preferred,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::SmoothBar,
        ambient_accent: AmbientChromeAccent::SakuraBlossomCorner,
        uses_liquid_controls: true,
    },
    StyleManifest {
        style: UiStyle::SteamPunk,
        display_name: "SteamPunk",
        category: StyleCategory::Custom,
        shell_archetype: ShellArchetype::HardwareRack,
        dashboard_archetype: DashboardArchetype::BrassGaugePanel,
        font_profile: FontProfile::BrassSerif,
        icon_set: IconSetId::BrassEngraved,
        motion_profile: critically_damped_profile(20.0, 22.0, 18.0, 0.0),
        default_polarity: DefaultPolarity::Dark,
        paired_preset: CrystalGlassPreset::Sunset,
        glass_preference: GlassPreference::Opaque,
        card_surface_policy: CardSurfacePolicy::OpaqueCards,
        settings_entry: SettingsEntryStyle::PinnedLabeledRow,
        primary_gauge: GaugeMetaphor::AnalogDial,
        ambient_accent: AmbientChromeAccent::BrassRivets,
        uses_liquid_controls: false,
    },
];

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
    pub active_pill_bleed: f32,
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
    pub card_surface_policy: CardSurfacePolicy,
    pub toolbar_chrome: ToolbarChrome,
    pub flat_nested_cards: bool,
    /// When true, shell window/sidebar surfaces and base UI text preserve the active
    /// theme preset's raw sRGB surface ramp and neutral light/dark foregrounds.
    pub preserve_preset_chrome: bool,
    pub top_specular_alpha: f32,
    pub bevel_light_alpha: f32,
    pub bevel_dark_alpha: f32,
    pub inner_rim_width: f32,
    /// Chrome tint muting factor (`0.0..=1.0`) applied when the window is unfocused.
    pub unfocused_chrome_dim: f32,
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
    pub nav_indicator: NavIndicatorStyle,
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
    pub manifest: StyleManifest,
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

pub static STYLE_SPECS: [StyleSpec; 13] = [
    // MacOs27
    StyleSpec {
        style: UiStyle::MacOs27,
        manifest: STYLE_MANIFESTS[0],
        geometry: GeometrySpec {
            window_radius: 12.0,
            panel_radius: 10.0,
            card_radius: 10.0,
            control_radius: 6.0,
            pill_radius: 999.0,
            sidebar_width: 228.0,
            sidebar_floating: true,
            sidebar_inset: 10.0,
            active_pill_bleed: 4.0,
            hairline_width: 0.5,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 52.0,
            macos_traffic_light_inset: 78.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.14,
            bevel_light_alpha: 0.08,
            bevel_dark_alpha: 0.08,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.35,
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
            nav_indicator: NavIndicatorStyle::PillBleed,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.06, true, true),
    },
    // Windows11
    StyleSpec {
        style: UiStyle::Windows11,
        manifest: STYLE_MANIFESTS[1],
        geometry: GeometrySpec {
            window_radius: 8.0,
            panel_radius: 8.0,
            card_radius: 8.0,
            control_radius: 4.0,
            pill_radius: 999.0,
            sidebar_width: 240.0,
            sidebar_floating: false,
            sidebar_inset: 4.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 48.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Subtle,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.04,
            bevel_light_alpha: 0.04,
            bevel_dark_alpha: 0.10,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.18,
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
            nav_indicator: NavIndicatorStyle::LeftAccentPill,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.06, true, true),
    },
    // KdePlasma68
    StyleSpec {
        style: UiStyle::KdePlasma68,
        manifest: STYLE_MANIFESTS[2],
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 5.0,
            card_radius: 5.0,
            control_radius: 4.0,
            pill_radius: 999.0,
            sidebar_width: 216.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 40.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Subtle,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.04,
            bevel_dark_alpha: 0.12,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.08,
            shadow_tier: ShadowTier::None,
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
            meter_variant: MeterVariant::FlatStrip,
            nav_indicator: NavIndicatorStyle::LeftHighlightRail,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.05, true, true),
    },
    // NexusModern
    StyleSpec {
        style: UiStyle::NexusModern,
        manifest: STYLE_MANIFESTS[3],
        geometry: GeometrySpec {
            window_radius: 14.0,
            panel_radius: 12.0,
            card_radius: 10.0,
            control_radius: 7.0,
            pill_radius: 999.0,
            sidebar_width: 220.0,
            sidebar_floating: true,
            sidebar_inset: 8.0,
            active_pill_bleed: 3.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 44.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: true,
            preserve_preset_chrome: true,
            top_specular_alpha: 0.12,
            bevel_light_alpha: 0.06,
            bevel_dark_alpha: 0.10,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.12,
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
            card_chrome: CardChrome::NexusModernSpecular,
            meter_variant: MeterVariant::SmoothBar,
            nav_indicator: NavIndicatorStyle::PillBleed,
        },
        typography: typo(false, 600, false, 1.0),
        motion: motion(0.08, true, true),
    },
    // Windows7
    StyleSpec {
        style: UiStyle::Windows7,
        manifest: STYLE_MANIFESTS[4],
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 4.0,
            card_radius: 4.0,
            control_radius: 3.0,
            pill_radius: 3.0,
            sidebar_width: 210.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::AeroGlass,
            corner_bracket_len: 0.0,
            top_bar_height: 30.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::AeroGloss,
            card_surface_policy: CardSurfacePolicy::AeroGlossCards,
            toolbar_chrome: ToolbarChrome::AeroTopSheen,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.35,
            bevel_light_alpha: 0.30,
            bevel_dark_alpha: 0.25,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.0,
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
            nav_indicator: NavIndicatorStyle::AeroBevelPill,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.0, false, false),
    },
    // WindowsVista
    StyleSpec {
        style: UiStyle::WindowsVista,
        manifest: STYLE_MANIFESTS[5],
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 4.0,
            card_radius: 4.0,
            control_radius: 3.0,
            pill_radius: 3.0,
            sidebar_width: 210.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::AeroGlass,
            corner_bracket_len: 0.0,
            top_bar_height: 30.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::AeroGloss,
            card_surface_policy: CardSurfacePolicy::AeroGlossCards,
            toolbar_chrome: ToolbarChrome::AeroTopSheen,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.28,
            bevel_light_alpha: 0.22,
            bevel_dark_alpha: 0.35,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.0,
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
            nav_indicator: NavIndicatorStyle::AeroBevelPill,
        },
        typography: typo(false, 600, false, 0.95),
        motion: motion(0.0, false, false),
    },
    // Retro
    StyleSpec {
        style: UiStyle::Retro,
        manifest: STYLE_MANIFESTS[6],
        geometry: GeometrySpec {
            window_radius: 2.0,
            panel_radius: 0.0,
            card_radius: 0.0,
            control_radius: 0.0,
            pill_radius: 0.0,
            sidebar_width: 224.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Bevel3D,
            corner_bracket_len: 0.0,
            top_bar_height: 40.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::RetroAccentRule,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.22,
            bevel_dark_alpha: 0.72,
            inner_rim_width: 2.0,
            unfocused_chrome_dim: 0.0,
            shadow_tier: ShadowTier::GlowEdge,
            blur_scale: 0.0,
            tint_scale: 1.0,
            scanline_alpha: 0.06,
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
            nav_indicator: NavIndicatorStyle::RackLedButton,
        },
        typography: typo(true, 400, true, 1.0),
        motion: motion(0.0, true, false),
    },
    // SteamOs
    StyleSpec {
        style: UiStyle::SteamOs,
        manifest: STYLE_MANIFESTS[7],
        geometry: GeometrySpec {
            window_radius: 10.0,
            panel_radius: 10.0,
            card_radius: 10.0,
            control_radius: 8.0,
            pill_radius: 999.0,
            sidebar_width: 224.0,
            sidebar_floating: false,
            sidebar_inset: 6.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 48.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.04,
            bevel_light_alpha: 0.05,
            bevel_dark_alpha: 0.18,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.0,
            shadow_tier: ShadowTier::SoftNeutral,
            blur_scale: 0.0,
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
            card_chrome: CardChrome::SteamOsConsoleTile,
            meter_variant: MeterVariant::SmoothBar,
            nav_indicator: NavIndicatorStyle::PillBleed,
        },
        typography: typo(false, 600, true, 1.0),
        motion: motion(0.05, true, true),
    },
    // Anime
    StyleSpec {
        style: UiStyle::Anime,
        manifest: STYLE_MANIFESTS[8],
        geometry: GeometrySpec {
            window_radius: 4.0,
            panel_radius: 2.0,
            card_radius: 2.0,
            control_radius: 2.0,
            pill_radius: 2.0,
            sidebar_width: 218.0,
            sidebar_floating: false,
            sidebar_inset: 4.0,
            active_pill_bleed: 0.0,
            hairline_width: 2.0,
            border_mode: BorderMode::BracketCorners,
            corner_bracket_len: 8.0,
            top_bar_height: 44.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.0,
            bevel_dark_alpha: 0.45,
            inner_rim_width: 2.0,
            unfocused_chrome_dim: 0.0,
            shadow_tier: ShadowTier::ElevatedLayered,
            blur_scale: 0.0,
            tint_scale: 1.1,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::LiquidPill,
            slider_variant: SliderVariant::LiquidTrack,
            tab_variant: TabVariant::BracketRail,
            card_chrome: CardChrome::AnimeInkFrame,
            meter_variant: MeterVariant::SegmentedVfd,
            nav_indicator: NavIndicatorStyle::PillBleed,
        },
        typography: typo(false, 600, true, 1.0),
        motion: motion(0.06, true, true),
    },
    // Jarvis
    StyleSpec {
        style: UiStyle::Jarvis,
        manifest: STYLE_MANIFESTS[9],
        geometry: GeometrySpec {
            window_radius: 4.0,
            panel_radius: 3.0,
            card_radius: 3.0,
            control_radius: 3.0,
            pill_radius: 2.0,
            sidebar_width: 212.0,
            sidebar_floating: true,
            sidebar_inset: 6.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::BracketCorners,
            corner_bracket_len: 11.0,
            top_bar_height: 44.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::JarvisHudRail,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.05,
            bevel_light_alpha: 0.0,
            bevel_dark_alpha: 0.0,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.0,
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
            card_chrome: CardChrome::JarvisHudBrackets,
            meter_variant: MeterVariant::HudTicks,
            nav_indicator: NavIndicatorStyle::PillBleed,
        },
        typography: typo(false, 500, true, 1.0),
        motion: motion(0.04, true, true),
    },
    // Minimalist
    StyleSpec {
        style: UiStyle::Minimalist,
        manifest: STYLE_MANIFESTS[10],
        geometry: GeometrySpec {
            window_radius: 0.0,
            panel_radius: 0.0,
            card_radius: 0.0,
            control_radius: 2.0,
            pill_radius: 2.0,
            sidebar_width: 200.0,
            sidebar_floating: false,
            sidebar_inset: 0.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::RuleBottom,
            corner_bracket_len: 0.0,
            top_bar_height: 40.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::MinimalistRule,
            flat_nested_cards: true,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.0,
            bevel_light_alpha: 0.0,
            bevel_dark_alpha: 0.0,
            inner_rim_width: 0.0,
            unfocused_chrome_dim: 0.0,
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
            nav_indicator: NavIndicatorStyle::MinimalistDot,
        },
        typography: typo(false, 500, false, 1.05),
        motion: motion(0.0, false, true),
    },
    // Sakura
    StyleSpec {
        style: UiStyle::Sakura,
        manifest: STYLE_MANIFESTS[11],
        geometry: GeometrySpec {
            window_radius: 16.0,
            panel_radius: 14.0,
            card_radius: 14.0,
            control_radius: 8.0,
            pill_radius: 999.0,
            sidebar_width: 226.0,
            sidebar_floating: true,
            sidebar_inset: 10.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.0,
            border_mode: BorderMode::Hairline,
            corner_bracket_len: 0.0,
            top_bar_height: 46.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Preferred,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.10,
            bevel_light_alpha: 0.06,
            bevel_dark_alpha: 0.08,
            inner_rim_width: 1.0,
            unfocused_chrome_dim: 0.0,
            shadow_tier: ShadowTier::SoftNeutral,
            blur_scale: 1.1,
            tint_scale: 0.9,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::LiquidPill,
            slider_variant: SliderVariant::LiquidTrack,
            tab_variant: TabVariant::SegmentedPill,
            card_chrome: CardChrome::SakuraWashiCard,
            meter_variant: MeterVariant::SmoothBar,
            nav_indicator: NavIndicatorStyle::PillBleed,
        },
        typography: typo(false, 500, false, 1.0),
        motion: motion(0.06, true, true),
    },
    // SteamPunk
    StyleSpec {
        style: UiStyle::SteamPunk,
        manifest: STYLE_MANIFESTS[12],
        geometry: GeometrySpec {
            window_radius: 6.0,
            panel_radius: 4.0,
            card_radius: 4.0,
            control_radius: 3.0,
            pill_radius: 4.0,
            sidebar_width: 214.0,
            sidebar_floating: false,
            sidebar_inset: 4.0,
            active_pill_bleed: 0.0,
            hairline_width: 1.5,
            border_mode: BorderMode::Bevel3D,
            corner_bracket_len: 0.0,
            top_bar_height: 42.0,
            macos_traffic_light_inset: 0.0,
        },
        surface: SurfaceSpec {
            glass_preference: GlassPreference::Opaque,
            card_surface_policy: CardSurfacePolicy::OpaqueCards,
            toolbar_chrome: ToolbarChrome::Plain,
            flat_nested_cards: false,
            preserve_preset_chrome: false,
            top_specular_alpha: 0.08,
            bevel_light_alpha: 0.18,
            bevel_dark_alpha: 0.45,
            inner_rim_width: 2.0,
            unfocused_chrome_dim: 0.0,
            shadow_tier: ShadowTier::ElevatedLayered,
            blur_scale: 0.0,
            tint_scale: 1.0,
            scanline_alpha: 0.0,
            phosphor_bloom: false,
            luna_header_gradient: false,
            aero_jewel_sheen: false,
        },
        widgets: WidgetSpec {
            toggle_variant: ToggleVariant::ClassicCheckbox,
            slider_variant: SliderVariant::ClassicThumb,
            tab_variant: TabVariant::TabFolder,
            card_chrome: CardChrome::SteamPunkBrassBezel,
            meter_variant: MeterVariant::GlossBar,
            nav_indicator: NavIndicatorStyle::RackLedButton,
        },
        typography: typo(false, 600, true, 1.0),
        motion: motion(0.0, true, false),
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
    /// Whether the main window is focused/key. Unfocused windows mute chrome tinting per style.
    pub window_focused: bool,
}

impl Default for EnvFlags {
    fn default() -> Self {
        Self {
            dark_mode: true,
            reduced_motion: false,
            reduced_transparency: false,
            wallpaper_opacity_floor: 0.0,
            on_battery: false,
            window_focused: true,
        }
    }
}

/// Five-step polarity precedence ladder:
/// `OS Reduced Transparency / High Contrast > Style Hard Floor > Explicit User Override > Style Default Polarity + Paired Preset > OS Auto Appearance`.
///
/// Note: Reduced Transparency disables optical glass independently without flipping polarity;
/// OS High Contrast follows OS polarity and supersedes style floors.
pub const fn resolve_effective_dark_mode(
    manifest: &StyleManifest,
    os_reduced_transparency: bool,
    os_high_contrast: bool,
    explicit_user_dark_override: Option<bool>,
    os_is_dark: bool,
) -> bool {
    let _ = os_reduced_transparency;
    if os_high_contrast {
        return os_is_dark;
    }
    if matches!(manifest.style, UiStyle::Retro) {
        return true;
    }
    if let Some(user_dark) = explicit_user_dark_override {
        return user_dark;
    }
    match manifest.default_polarity {
        DefaultPolarity::Dark => true,
        DefaultPolarity::Light => false,
        DefaultPolarity::OsAuto => os_is_dark,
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
    /// Opaque RGB shell window background (equals `window_fill` unless `preserve_preset_chrome`).
    pub shell_window_fill: Color32,
    /// Opaque RGB shell sidebar background for `DisplayMode::Color` (equals `sidebar_fill` unless `preserve_preset_chrome`).
    pub shell_sidebar_fill: Color32,
    /// Shell base primary foreground color for `egui::Visuals`.
    pub shell_text_primary: Color32,
    /// Shell base secondary/weak foreground color for `egui::Visuals`.
    pub shell_text_secondary: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    /// Solved to >= 4.5:1 (WCAG 2.2 AA floor for readable muted text).
    pub text_muted: Color32,
    pub text_accent: Color32,
    pub accent: Color32,
    /// Dedicated indicator/alert accent (equals `accent` except on `Minimalist` Braun
    /// signal-orange `#E85D04`, `Retro` amber `#FFB000`, and `Jarvis` amber-gold `#FFB347`).
    pub signal_accent: Color32,
    /// Chrome accent color; softly muted toward neutral when window is unfocused.
    pub chrome_accent: Color32,
    /// True when unfocused chrome muting is currently applied.
    pub chrome_muted: bool,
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
/// Windows 7 daylight Aero glass stops (paired `CleanLight` preset).
const WIN7_AERO_WINDOW: [f32; 3] = [200.0 / 255.0, 223.0 / 255.0, 245.0 / 255.0]; // #C8DFF5
const WIN7_AERO_SIDEBAR: [f32; 3] = [230.0 / 255.0, 240.0 / 255.0, 250.0 / 255.0]; // #E6F0FA
const WIN7_AERO_HEADER_TOP: [f32; 3] = [244.0 / 255.0, 249.0 / 255.0, 254.0 / 255.0]; // #F4F9FE
const WIN7_AERO_HEADER_BOTTOM: [f32; 3] = [230.0 / 255.0, 240.0 / 255.0, 250.0 / 255.0]; // #E6F0FA (avg #EEF4FB)
const WIN7_AERO_BORDER: Color32 = Color32::from_rgb(142, 178, 214); // #8EB2D6
/// Windows Vista dark obsidian & aurora Aero stops (paired `OceanDepth` preset).
const VISTA_AERO_WINDOW: [f32; 3] = [9.0 / 255.0, 19.0 / 255.0, 24.0 / 255.0]; // #091318
const VISTA_AERO_SIDEBAR: [f32; 3] = [12.0 / 255.0, 26.0 / 255.0, 33.0 / 255.0]; // #0C1A21
const VISTA_AERO_CARD: [f32; 3] = [18.0 / 255.0, 33.0 / 255.0, 41.0 / 255.0]; // #122129
const VISTA_AERO_ACCENT: [f32; 3] = [20.0 / 255.0, 184.0 / 255.0, 166.0 / 255.0]; // #14B8A6
const VISTA_AERO_TEXT_ACCENT: [f32; 3] = [103.0 / 255.0, 232.0 / 255.0, 249.0 / 255.0]; // #67E8F9
const VISTA_AERO_HEADER_TOP: [f32; 3] = [30.0 / 255.0, 52.0 / 255.0, 60.0 / 255.0]; // #1E343C
const VISTA_AERO_HEADER_BOTTOM: [f32; 3] = [12.0 / 255.0, 24.0 / 255.0, 30.0 / 255.0]; // #0C181E
const VISTA_AERO_BORDER: Color32 = Color32::from_rgb(42, 122, 124); // #2A7A7C
/// Minimalist Swiss / Dieter Rams daylight paper & Braun signal-orange tokens.
const SWISS_PAPER: [f32; 3] = [244.0 / 255.0, 243.0 / 255.0, 239.0 / 255.0]; // #F4F3EF
const SWISS_INK: [f32; 3] = [20.0 / 255.0, 20.0 / 255.0, 20.0 / 255.0]; // #141414
const SWISS_RULE: Color32 = Color32::from_rgb(220, 218, 210); // #DCDAD2
const BRAUN_SIGNAL_ORANGE: [f32; 3] = [232.0 / 255.0, 93.0 / 255.0, 4.0 / 255.0]; // #E85D04
/// Retro vintage hardware VFD instrument deck tokens (paired `Techno` preset).
const RETRO_GUNMETAL_CHASSIS: [f32; 3] = [28.0 / 255.0, 31.0 / 255.0, 34.0 / 255.0]; // #1C1F22
const RETRO_VFD_WELL: [f32; 3] = [10.0 / 255.0, 13.0 / 255.0, 14.0 / 255.0]; // #0A0D0E
const RETRO_EMERALD: [f32; 3] = [0.0, 240.0 / 255.0, 168.0 / 255.0]; // #00F0A8
const RETRO_AMBER: [f32; 3] = [1.0, 176.0 / 255.0, 0.0]; // #FFB000
const RETRO_HEADER_TOP: [f32; 3] = [38.0 / 255.0, 42.0 / 255.0, 47.0 / 255.0]; // #262A2F
const RETRO_HEADER_BOTTOM: [f32; 3] = [23.0 / 255.0, 26.0 / 255.0, 29.0 / 255.0]; // #171A1D
const RETRO_BORDER: Color32 = Color32::from_rgb(61, 67, 73); // #3D4349
/// SteamOS Gaming Mode console slate tokens (paired `Nord` preset).
const STEAMOS_CANVAS: [f32; 3] = [14.0 / 255.0, 20.0 / 255.0, 27.0 / 255.0]; // #0E141B
const STEAMOS_NAV_BAR: [f32; 3] = [19.0 / 255.0, 28.0 / 255.0, 38.0 / 255.0]; // #131C26
const STEAMOS_TILE: [f32; 3] = [27.0 / 255.0, 40.0 / 255.0, 56.0 / 255.0]; // #1B2838
const STEAMOS_TILE_RAISED: [f32; 3] = [35.0 / 255.0, 49.0 / 255.0, 66.0 / 255.0]; // #233142
const STEAMOS_BLUE: [f32; 3] = [26.0 / 255.0, 159.0 / 255.0, 1.0]; // #1A9FFF
const STEAMOS_TEXT_BLUE: [f32; 3] = [102.0 / 255.0, 192.0 / 255.0, 244.0 / 255.0]; // #66C0F4
const STEAMOS_BORDER: Color32 = Color32::from_rgb(44, 63, 84); // #2C3F54
/// JARVIS holographic precision telemetry HUD tokens (paired `Futuristic` preset).
const JARVIS_CANVAS: [f32; 3] = [5.0 / 255.0, 10.0 / 255.0, 18.0 / 255.0]; // #050A12
const JARVIS_NAV: [f32; 3] = [7.0 / 255.0, 14.0 / 255.0, 24.0 / 255.0]; // #070E18
const JARVIS_FRAME: [f32; 3] = [10.0 / 255.0, 22.0 / 255.0, 36.0 / 255.0]; // #0A1624
const JARVIS_CYAN: [f32; 3] = [56.0 / 255.0, 232.0 / 255.0, 1.0]; // #38E8FF
const JARVIS_AMBER_GOLD: [f32; 3] = [1.0, 179.0 / 255.0, 71.0 / 255.0]; // #FFB347
const JARVIS_HEADER_TOP: [f32; 3] = [12.0 / 255.0, 26.0 / 255.0, 42.0 / 255.0]; // #0C1A2A
const JARVIS_HEADER_BOTTOM: [f32; 3] = [6.0 / 255.0, 13.0 / 255.0, 22.0 / 255.0]; // #060D16
const JARVIS_BORDER: Color32 = Color32::from_rgb(29, 75, 99); // #1D4B63
/// Anime cel-shaded cyber-anime tokens (paired `Anime` preset).
const ANIME_CANVAS: [f32; 3] = [18.0 / 255.0, 19.0 / 255.0, 28.0 / 255.0]; // #12131C
const ANIME_NAV: [f32; 3] = [22.0 / 255.0, 24.0 / 255.0, 38.0 / 255.0]; // #161826
const ANIME_PANEL: [f32; 3] = [27.0 / 255.0, 30.0 / 255.0, 46.0 / 255.0]; // #1B1E2E
const ANIME_ELEVATED: [f32; 3] = [35.0 / 255.0, 39.0 / 255.0, 59.0 / 255.0]; // #23273B
const ANIME_CYAN: [f32; 3] = [0.0, 229.0 / 255.0, 1.0]; // #00E5FF
const ANIME_CORAL: [f32; 3] = [1.0, 46.0 / 255.0, 99.0 / 255.0]; // #FF2E63
const ANIME_HEADER_TOP: [f32; 3] = [29.0 / 255.0, 33.0 / 255.0, 52.0 / 255.0]; // #1D2134
const ANIME_HEADER_BOTTOM: [f32; 3] = [18.0 / 255.0, 19.0 / 255.0, 28.0 / 255.0]; // #12131C
const ANIME_INK_BORDER: Color32 = Color32::from_rgb(8, 9, 15); // #08090F
/// Sakura daylight Japanese cherry blossom washi tokens (paired `CherryBlossom` preset).
const SAKURA_WASHI: [f32; 3] = [253.0 / 255.0, 248.0 / 255.0, 249.0 / 255.0]; // #FDF8F9
const SAKURA_SIDEBAR: [f32; 3] = [250.0 / 255.0, 239.0 / 255.0, 242.0 / 255.0]; // #FAEFF2
const SAKURA_PLUM_INK: [f32; 3] = [42.0 / 255.0, 31.0 / 255.0, 38.0 / 255.0]; // #2A1F26
const SAKURA_PINK: [f32; 3] = [223.0 / 255.0, 110.0 / 255.0, 138.0 / 255.0]; // #DF6E8A
const SAKURA_MATCHA: [f32; 3] = [94.0 / 255.0, 156.0 / 255.0, 118.0 / 255.0]; // #5E9C76
const SAKURA_BORDER: Color32 = Color32::from_rgb(238, 219, 224); // #EEDBE0
/// SteamPunk Victorian brass & clockwork iron chassis tokens (paired `Sunset` preset).
const STEAMPUNK_IRON: [f32; 3] = [28.0 / 255.0, 23.0 / 255.0, 20.0 / 255.0]; // #1C1714
const STEAMPUNK_SIDEBAR: [f32; 3] = [23.0 / 255.0, 18.0 / 255.0, 15.0 / 255.0]; // #17120F
const STEAMPUNK_CARD: [f32; 3] = [35.0 / 255.0, 28.0 / 255.0, 23.0 / 255.0]; // #231C17
const STEAMPUNK_ELEVATED: [f32; 3] = [46.0 / 255.0, 36.0 / 255.0, 28.0 / 255.0]; // #2E241C
const STEAMPUNK_BRASS: [f32; 3] = [200.0 / 255.0, 155.0 / 255.0, 84.0 / 255.0]; // #C89B54
const STEAMPUNK_AMBER_GLOW: [f32; 3] = [232.0 / 255.0, 155.0 / 255.0, 52.0 / 255.0]; // #E89B34
const STEAMPUNK_IVORY: [f32; 3] = [245.0 / 255.0, 230.0 / 255.0, 200.0 / 255.0]; // #F5E6C8
const STEAMPUNK_HEADER_TOP: [f32; 3] = [74.0 / 255.0, 53.0 / 255.0, 29.0 / 255.0]; // #4A351D
const STEAMPUNK_HEADER_BOTTOM: [f32; 3] = [41.0 / 255.0, 29.0 / 255.0, 17.0 / 255.0]; // #291D11
const STEAMPUNK_BORDER: Color32 = Color32::from_rgb(122, 92, 46); // #7A5C2E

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
    let mut accent = sat(theme_meta.accent_srgb);
    let mut text_accent_base = sat(theme_meta.text_accent_srgb);

    // Style-paired canonical surfaces (applied only in the paired preset under Color mode
    // so arbitrary theme presets keep their own hue ramp cleanly).
    let win7_paired_daylight = style == UiStyle::Windows7
        && theme_meta.id.as_str() == "clean-light"
        && display_mode == DisplayMode::Color;
    let vista_paired_aurora = style == UiStyle::WindowsVista
        && theme_meta.id.as_str() == "ocean-depth"
        && display_mode == DisplayMode::Color;
    let minimalist_paired_paper = style == UiStyle::Minimalist
        && theme_meta.id.as_str() == "minimalist"
        && display_mode == DisplayMode::Color;
    let retro_paired_vfd = style == UiStyle::Retro
        && theme_meta.id.as_str() == "techno"
        && display_mode == DisplayMode::Color;
    let steamos_paired_slate = style == UiStyle::SteamOs
        && theme_meta.id.as_str() == "nord"
        && display_mode == DisplayMode::Color;
    let jarvis_paired_hud = style == UiStyle::Jarvis
        && theme_meta.id.as_str() == "futuristic"
        && display_mode == DisplayMode::Color;
    let anime_paired_cyber = style == UiStyle::Anime
        && theme_meta.id.as_str() == "anime"
        && display_mode == DisplayMode::Color;
    let sakura_paired_washi = style == UiStyle::Sakura
        && theme_meta.id.as_str() == "cherry-blossom"
        && display_mode == DisplayMode::Color;
    let steampunk_paired_brass = style == UiStyle::SteamPunk
        && theme_meta.id.as_str() == "sunset"
        && display_mode == DisplayMode::Color;
    if win7_paired_daylight {
        window = sat(WIN7_AERO_WINDOW);
        sidebar = sat(WIN7_AERO_SIDEBAR);
        surface = [1.0, 1.0, 1.0];
    } else if vista_paired_aurora {
        window = sat(VISTA_AERO_WINDOW);
        sidebar = sat(VISTA_AERO_SIDEBAR);
        surface = sat(VISTA_AERO_CARD);
        accent = sat(VISTA_AERO_ACCENT);
        text_accent_base = sat(VISTA_AERO_TEXT_ACCENT);
    } else if minimalist_paired_paper {
        window = sat(SWISS_PAPER);
        sidebar = sat(SWISS_PAPER);
        surface = sat(SWISS_PAPER);
        accent = sat(SWISS_INK);
        text_accent_base = sat(SWISS_INK);
    } else if retro_paired_vfd {
        window = sat(RETRO_GUNMETAL_CHASSIS);
        sidebar = sat(RETRO_GUNMETAL_CHASSIS);
        surface = sat(RETRO_VFD_WELL);
        accent = sat(RETRO_EMERALD);
        text_accent_base = sat(RETRO_EMERALD);
    } else if steamos_paired_slate {
        window = sat(STEAMOS_CANVAS);
        sidebar = sat(STEAMOS_NAV_BAR);
        surface = sat(STEAMOS_TILE);
        accent = sat(STEAMOS_BLUE);
        text_accent_base = sat(STEAMOS_TEXT_BLUE);
    } else if jarvis_paired_hud {
        window = sat(JARVIS_CANVAS);
        sidebar = sat(JARVIS_NAV);
        surface = sat(JARVIS_FRAME);
        accent = sat(JARVIS_CYAN);
        text_accent_base = sat(JARVIS_CYAN);
    } else if anime_paired_cyber {
        window = sat(ANIME_CANVAS);
        sidebar = sat(ANIME_NAV);
        surface = sat(ANIME_PANEL);
        accent = sat(ANIME_CYAN);
        text_accent_base = sat(ANIME_CYAN);
    } else if sakura_paired_washi {
        window = sat(SAKURA_WASHI);
        sidebar = sat(SAKURA_SIDEBAR);
        surface = [1.0, 1.0, 1.0];
        accent = sat(SAKURA_PINK);
        text_accent_base = sat(SAKURA_PINK);
    } else if steampunk_paired_brass {
        window = sat(STEAMPUNK_IRON);
        sidebar = sat(STEAMPUNK_SIDEBAR);
        surface = sat(STEAMPUNK_CARD);
        accent = sat(STEAMPUNK_BRASS);
        text_accent_base = sat(STEAMPUNK_BRASS);
    }

    // Retro keeps phosphor on a dark CRT/VFD ground regardless of theme lightness.
    let is_retro = style == UiStyle::Retro;
    if is_retro && !retro_paired_vfd {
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
    let dim = if env.window_focused {
        0.0
    } else {
        spec.surface.unfocused_chrome_dim.clamp(0.0, 1.0)
    };
    let chrome_muted = dim > 0.0;
    let desat_to_neutral = |rgb: [f32; 3], amount: f32| -> [f32; 3] {
        let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        lerp3(rgb, [luma, luma, luma], amount)
    };
    let mut sidebar_eff = sidebar;
    let mut toolbar_eff = window;
    let mut sidebar_base_alpha = surf_alpha(-0.04);
    let mut toolbar_base_alpha = surf_alpha(-0.02);
    if chrome_muted {
        sidebar_eff = desat_to_neutral(lerp3(sidebar_eff, window, dim * 0.4), dim * 0.55);
        toolbar_eff = desat_to_neutral(toolbar_eff, dim * 0.55);
        if glass_enabled {
            sidebar_base_alpha = (sidebar_base_alpha + (1.0 - sidebar_base_alpha) * dim * 0.45)
                .clamp(wallpaper_floor, 1.0);
            toolbar_base_alpha = (toolbar_base_alpha + (1.0 - toolbar_base_alpha) * dim * 0.45)
                .clamp(wallpaper_floor, 1.0);
        }
    }
    let elevated = if minimalist_paired_paper {
        surface
    } else if steamos_paired_slate {
        sat(STEAMOS_TILE_RAISED)
    } else if retro_paired_vfd {
        RETRO_GUNMETAL_CHASSIS
    } else if anime_paired_cyber {
        sat(ANIME_ELEVATED)
    } else if steampunk_paired_brass {
        sat(STEAMPUNK_ELEVATED)
    } else {
        lerp3(surface, pole3, 0.04)
    };

    // 4. Raise alpha first, then (if needed) push fills, so the pole clears every surface.
    let (window_fill, window_alpha) =
        condition_surface(window, surf_alpha(0.0), pole, SURFACE_TARGET);
    let (sidebar_fill, sidebar_alpha) =
        condition_surface(sidebar_eff, sidebar_base_alpha, pole, SURFACE_TARGET);
    let card_base_alpha = match spec.surface.card_surface_policy {
        CardSurfacePolicy::OpaqueCards => 1.0,
        // Match shell card wash floor so Aero cards keep contrast headroom and vivid hue.
        CardSurfacePolicy::AeroGlossCards => surf_alpha(0.04).max(0.92),
    };
    let (card_fill, card_alpha) = condition_surface(surface, card_base_alpha, pole, SURFACE_TARGET);
    let (toolbar_fill, toolbar_alpha) =
        condition_surface(toolbar_eff, toolbar_base_alpha, pole, SURFACE_TARGET);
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
    let primary_base = if anime_paired_cyber {
        [1.0, 1.0, 1.0]
    } else if steampunk_paired_brass {
        STEAMPUNK_IVORY
    } else if sakura_paired_washi {
        SAKURA_PLUM_INK
    } else if pole == Color32::WHITE {
        [0.95, 0.96, 0.97]
    } else if minimalist_paired_paper {
        SWISS_INK
    } else {
        [0.08, 0.09, 0.10]
    };
    let text_primary = solve_text_contrast(primary_base, &bgs, TEXT_TARGET);
    let primary3 = to_rgb(text_primary);
    let text_secondary = solve_text_contrast(lerp3(primary3, window, 0.30), &bgs, TEXT_TARGET);
    let text_muted = solve_text_contrast(lerp3(primary3, window, 0.45), &bgs, TEXT_TARGET);
    let text_accent = solve_text_contrast(text_accent_base, &bgs, TEXT_TARGET);

    // Pills: accent background, opaque.
    let pill_bg = to_color(accent);
    let signal_accent = if style == UiStyle::Minimalist {
        to_color(sat(BRAUN_SIGNAL_ORANGE))
    } else if style == UiStyle::Retro {
        to_color(sat(RETRO_AMBER))
    } else if style == UiStyle::Jarvis {
        to_color(sat(JARVIS_AMBER_GOLD))
    } else if style == UiStyle::Anime {
        to_color(sat(ANIME_CORAL))
    } else if style == UiStyle::Sakura {
        to_color(sat(SAKURA_MATCHA))
    } else if style == UiStyle::SteamPunk {
        to_color(sat(STEAMPUNK_AMBER_GLOW))
    } else {
        pill_bg
    };
    let chrome_accent = if chrome_muted {
        let muted = desat_to_neutral(accent, (dim * 1.15).min(0.65));
        to_color(lerp3(muted, sidebar_eff, (dim * 0.45).min(0.28)))
    } else {
        pill_bg
    };
    let pill_fg = solve_text_contrast(primary_base, &[pill_bg], TEXT_TARGET);

    // Classic header band (Win7 pale ice-blue, Vista obsidian gloss, XP Luna, or elevated flat).
    let (band_top, band_bottom) = if spec.surface.luna_header_gradient {
        // Fixed Luna toolbar blue (#1C57C9 -> #12409E) with a white title.
        (LUNA_TOOLBAR_TOP, LUNA_TOOLBAR_BOTTOM)
    } else if style == UiStyle::Windows7 && pole == Color32::BLACK {
        (sat(WIN7_AERO_HEADER_TOP), sat(WIN7_AERO_HEADER_BOTTOM))
    } else if spec.surface.aero_jewel_sheen && pole == Color32::WHITE {
        (sat(VISTA_AERO_HEADER_TOP), sat(VISTA_AERO_HEADER_BOTTOM))
    } else if retro_paired_vfd {
        (sat(RETRO_HEADER_TOP), sat(RETRO_HEADER_BOTTOM))
    } else if jarvis_paired_hud {
        (sat(JARVIS_HEADER_TOP), sat(JARVIS_HEADER_BOTTOM))
    } else if anime_paired_cyber {
        (sat(ANIME_HEADER_TOP), sat(ANIME_HEADER_BOTTOM))
    } else if steampunk_paired_brass {
        (sat(STEAMPUNK_HEADER_TOP), sat(STEAMPUNK_HEADER_BOTTOM))
    } else {
        let e = to_rgb(elevated_fill);
        (e, e)
    };
    let (classic_header_bg_top, classic_header_bg_bottom, header_pole) =
        condition_band(band_top, band_bottom, SURFACE_TARGET);
    let header_base = if header_pole == Color32::WHITE {
        [0.97, 0.98, 1.0]
    } else if minimalist_paired_paper {
        SWISS_INK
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
    let focus_seed = if style == UiStyle::Minimalist {
        sat(BRAUN_SIGNAL_ORANGE)
    } else {
        accent
    };
    let candidates = [
        solve_text_contrast(focus_seed, &ring_bgs, FOCUS_TARGET),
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
    if style == UiStyle::Minimalist && min_contrast(signal_accent, &ring_bgs) >= FOCUS_TARGET {
        focus_ring = signal_accent;
    } else if style == UiStyle::SteamOs && min_contrast(Color32::WHITE, &ring_bgs) >= FOCUS_TARGET {
        focus_ring = Color32::WHITE;
    }

    // 7. Chrome colours.
    let a8 = |a: f32| (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    let border_rgb = to_color(lerp3(to_rgb(window_fill), pole3, 0.22));
    let border = if win7_paired_daylight {
        WIN7_AERO_BORDER
    } else if vista_paired_aurora {
        VISTA_AERO_BORDER
    } else if minimalist_paired_paper {
        SWISS_RULE
    } else if retro_paired_vfd {
        RETRO_BORDER
    } else if steamos_paired_slate {
        STEAMOS_BORDER
    } else if jarvis_paired_hud {
        JARVIS_BORDER
    } else if anime_paired_cyber {
        ANIME_INK_BORDER
    } else if sakura_paired_washi {
        SAKURA_BORDER
    } else if steampunk_paired_brass {
        STEAMPUNK_BORDER
    } else {
        Color32::from_rgba_unmultiplied(border_rgb.r(), border_rgb.g(), border_rgb.b(), 255)
    };
    let bevel_light =
        Color32::from_rgba_unmultiplied(255, 255, 255, a8(spec.surface.bevel_light_alpha));
    let bevel_dark = Color32::from_rgba_unmultiplied(0, 0, 0, a8(spec.surface.bevel_dark_alpha));
    let spec_base_a = if glass_enabled {
        spec.surface.top_specular_alpha
    } else {
        spec.surface.top_specular_alpha * 0.5
    };
    let specular = Color32::from_rgba_unmultiplied(
        255,
        255,
        255,
        a8(if chrome_muted {
            spec_base_a * (1.0 - dim * 0.5)
        } else {
            spec_base_a
        }),
    );

    let (shell_window_fill, shell_sidebar_fill, shell_text_primary, shell_text_secondary) =
        if spec.surface.preserve_preset_chrome {
            let trunc = |rgb: [f32; 3]| {
                Color32::from_rgb(
                    (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
                    (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
                    (rgb[2].clamp(0.0, 1.0) * 255.0) as u8,
                )
            };
            let (fg, weak) = if env.dark_mode {
                (
                    Color32::from_rgb(241, 245, 249),
                    Color32::from_rgb(194, 206, 222),
                )
            } else {
                (Color32::from_rgb(15, 23, 42), Color32::from_rgb(51, 65, 85))
            };
            (trunc(window), trunc(sidebar_eff), fg, weak)
        } else {
            (window_fill, sidebar_fill, text_primary, text_secondary)
        };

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
        shell_window_fill,
        shell_sidebar_fill,
        shell_text_primary,
        shell_text_secondary,
        text_primary,
        text_secondary,
        text_muted,
        text_accent,
        accent: pill_bg,
        signal_accent,
        chrome_accent,
        chrome_muted,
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
            ("text_muted", t.text_muted),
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
    fn legacy_ui_style_serde_aliases_and_host_default() {
        for (raw, expected) in [
            ("\"ModernGlass\"", UiStyle::NexusModern),
            ("\"Fancy\"", UiStyle::NexusModern),
            ("\"WindowsXp\"", UiStyle::Windows7),
            ("\"MacOs\"", UiStyle::MacOs27),
            ("\"KdePlasma\"", UiStyle::KdePlasma68),
            ("\"Futuristic\"", UiStyle::Jarvis),
        ] {
            let parsed: UiStyle = serde_json::from_str(raw).expect("legacy alias must parse");
            assert_eq!(parsed, expected, "alias {raw}");
        }
        for style in UiStyle::ALL {
            let json = serde_json::to_string(&style).expect("serialize");
            let back: UiStyle = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(back, style);
        }
        #[cfg(target_os = "macos")]
        assert_eq!(UiStyle::default_for_host_os(), UiStyle::MacOs27);
        #[cfg(target_os = "windows")]
        assert_eq!(UiStyle::default_for_host_os(), UiStyle::Windows11);
        #[cfg(target_os = "linux")]
        assert_eq!(UiStyle::default_for_host_os(), UiStyle::KdePlasma68);
        assert_eq!(UiStyle::default(), UiStyle::NexusModern);
    }

    #[test]
    fn style_contrast_matrix_299_combinations() {
        assert_eq!(UiStyle::ALL.len(), 13);
        assert_eq!(UiStyle::ALL.len() * CrystalGlassPreset::ALL.len(), 299);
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
        let t = resolve_surface_tokens(UiStyle::NexusModern, &meta, DisplayMode::Color, 1.0, env);
        assert!(!t.glass_enabled);
        for (_, a) in t.text_surfaces() {
            assert_eq!(a, 1.0);
        }
        let t = resolve_surface_tokens(
            UiStyle::NexusModern,
            &meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert!(t.glass_enabled);
    }

    #[test]
    fn card_surface_policy_keeps_non_aero_cards_opaque_and_aero_cards_contrast_safe() {
        let mut meta = CrystalGlassPreset::NexusDefault.metadata();
        meta.is_glass_enabled = true;
        for style in UiStyle::ALL {
            let policy = style.spec().surface.card_surface_policy;
            let expected = if matches!(style, UiStyle::Windows7 | UiStyle::WindowsVista) {
                CardSurfacePolicy::AeroGlossCards
            } else {
                CardSurfacePolicy::OpaqueCards
            };
            assert_eq!(policy, expected, "{style:?}");
            let t =
                resolve_surface_tokens(style, &meta, DisplayMode::Color, 1.0, EnvFlags::default());
            if policy == CardSurfacePolicy::OpaqueCards {
                assert_eq!(t.card_alpha, 1.0, "{style:?} must keep opaque cards");
            }
        }
        let t = resolve_surface_tokens(
            UiStyle::NexusModern,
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
        assert_eq!(UiStyle::Windows7.category(), StyleCategory::Classic);
        assert_eq!(UiStyle::WindowsVista.category(), StyleCategory::Classic);
        assert_eq!(UiStyle::SteamPunk.category(), StyleCategory::Custom);
        assert_eq!(
            InstrumentStyleOverride::Auto.resolve(UiStyle::Retro),
            InstrumentStyle::RetroVfd
        );
        assert_eq!(
            InstrumentStyleOverride::Auto.resolve(UiStyle::MacOs27),
            InstrumentStyle::Modern
        );
        assert_eq!(WorkspaceLayout::ALL.len(), 2);
    }

    #[test]
    fn surface_spec_declarative_chrome_and_shell_tokens() {
        for style in UiStyle::ALL {
            let s = style.spec().surface;
            let expected_toolbar = match style {
                UiStyle::Windows7 | UiStyle::WindowsVista => ToolbarChrome::AeroTopSheen,
                UiStyle::Minimalist => ToolbarChrome::MinimalistRule,
                UiStyle::Retro => ToolbarChrome::RetroAccentRule,
                UiStyle::Jarvis => ToolbarChrome::JarvisHudRail,
                _ => ToolbarChrome::Plain,
            };
            assert_eq!(s.toolbar_chrome, expected_toolbar, "{style:?}");
            assert_eq!(
                s.flat_nested_cards,
                matches!(style, UiStyle::NexusModern | UiStyle::Minimalist),
                "{style:?}"
            );
            assert_eq!(
                s.preserve_preset_chrome,
                style == UiStyle::NexusModern,
                "{style:?}"
            );
        }

        // Light preset under DisplayMode::Color (env.dark_mode = false) vs DisplayMode::Green (env.dark_mode = true)
        let mut light_meta = CrystalGlassPreset::NexusDefault.metadata();
        light_meta.is_dark = false;
        let light_tokens = resolve_surface_tokens(
            UiStyle::NexusModern,
            &light_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags {
                dark_mode: false,
                ..EnvFlags::default()
            },
        );
        assert_eq!(
            light_tokens.shell_text_primary,
            Color32::from_rgb(15, 23, 42)
        );
        assert_eq!(
            light_tokens.shell_text_secondary,
            Color32::from_rgb(51, 65, 85)
        );

        let green_tokens = resolve_surface_tokens(
            UiStyle::NexusModern,
            &light_meta,
            DisplayMode::Green,
            1.0,
            EnvFlags {
                dark_mode: true,
                ..EnvFlags::default()
            },
        );
        assert_eq!(
            green_tokens.shell_text_primary,
            Color32::from_rgb(241, 245, 249)
        );
        assert_eq!(
            green_tokens.shell_text_secondary,
            Color32::from_rgb(194, 206, 222)
        );

        // Non-preserve style delegates shell_* tokens straight to WCAG-solved tokens.
        let mac_tokens = resolve_surface_tokens(
            UiStyle::MacOs27,
            &light_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags {
                dark_mode: false,
                ..EnvFlags::default()
            },
        );
        assert_eq!(mac_tokens.shell_window_fill, mac_tokens.window_fill);
        assert_eq!(mac_tokens.shell_sidebar_fill, mac_tokens.sidebar_fill);
        assert_eq!(mac_tokens.shell_text_primary, mac_tokens.text_primary);
        assert_eq!(mac_tokens.shell_text_secondary, mac_tokens.text_secondary);
    }

    #[test]
    fn style_manifests_match_section_2_mapping_and_motion_invariants() {
        assert_eq!(STYLE_MANIFESTS.len(), 13);
        let expected_shells = [
            (UiStyle::MacOs27, ShellArchetype::FloatingSidebar),
            (UiStyle::NexusModern, ShellArchetype::FloatingSidebar),
            (UiStyle::Sakura, ShellArchetype::FloatingSidebar),
            (UiStyle::Windows11, ShellArchetype::DockedSidebar),
            (UiStyle::KdePlasma68, ShellArchetype::DockedSidebar),
            (UiStyle::Windows7, ShellArchetype::DockedSidebar),
            (UiStyle::WindowsVista, ShellArchetype::DockedSidebar),
            (UiStyle::Minimalist, ShellArchetype::DockedSidebar),
            (UiStyle::SteamOs, ShellArchetype::TopConsoleNav),
            (UiStyle::Jarvis, ShellArchetype::TopConsoleNav),
            (UiStyle::Retro, ShellArchetype::HardwareRack),
            (UiStyle::SteamPunk, ShellArchetype::HardwareRack),
            (UiStyle::Anime, ShellArchetype::AngledDeck),
        ];
        for (style, shell) in expected_shells {
            let m = style.manifest();
            assert_eq!(m.style, style);
            assert_eq!(style.spec().manifest, *m);
            assert_eq!(m.shell_archetype, shell, "{style:?}");
            assert_eq!(m.glass_preference, style.spec().surface.glass_preference);
            assert_eq!(
                m.card_surface_policy,
                style.spec().surface.card_surface_policy
            );
            assert_eq!(m.motion_profile.damping_ratio, 1.0, "{style:?}");
            assert!(
                m.motion_profile.popover_exit_ms < m.motion_profile.popover_enter_ms,
                "{style:?} exit must be shorter than enter"
            );
            assert!((m.motion_profile.popover_start_scale - 0.95).abs() < 1e-6);
        }
        // 8 modern styles use liquid controls; 5 classic/native styles use native widgets.
        let liquid_count = UiStyle::ALL
            .iter()
            .filter(|s| s.manifest().uses_liquid_controls)
            .count();
        assert_eq!(liquid_count, 8);
        for style in [
            UiStyle::MacOs27,
            UiStyle::Windows11,
            UiStyle::KdePlasma68,
            UiStyle::NexusModern,
            UiStyle::Sakura,
            UiStyle::SteamOs,
            UiStyle::Jarvis,
            UiStyle::Anime,
        ] {
            assert!(style.manifest().uses_liquid_controls, "{style:?}");
        }
        for style in [
            UiStyle::Retro,
            UiStyle::SteamPunk,
            UiStyle::Windows7,
            UiStyle::WindowsVista,
            UiStyle::Minimalist,
        ] {
            assert!(!style.manifest().uses_liquid_controls, "{style:?}");
        }
        // Settings entry parity.
        for style in [UiStyle::MacOs27, UiStyle::SteamOs, UiStyle::Jarvis] {
            assert_eq!(
                style.manifest().settings_entry,
                SettingsEntryStyle::IconPlusAppMenu
            );
        }
        // Specialized gauge metaphors.
        assert_eq!(
            UiStyle::WindowsVista.manifest().primary_gauge,
            GaugeMetaphor::AnalogDial
        );
        assert_eq!(
            UiStyle::SteamPunk.manifest().primary_gauge,
            GaugeMetaphor::AnalogDial
        );
        assert_eq!(
            UiStyle::Jarvis.manifest().primary_gauge,
            GaugeMetaphor::ArcRing
        );
    }

    #[test]
    fn tier1_paired_polarities_unfocused_dimming_and_precedence_ladder() {
        // Paired default polarities and presets match the studio spec.
        assert_eq!(
            UiStyle::MacOs27.manifest().default_polarity,
            DefaultPolarity::OsAuto
        );
        assert_eq!(
            UiStyle::MacOs27.manifest().paired_preset,
            CrystalGlassPreset::NexusDefault
        );
        assert_eq!(
            UiStyle::Windows11.manifest().default_polarity,
            DefaultPolarity::OsAuto
        );
        assert_eq!(
            UiStyle::Windows11.manifest().paired_preset,
            CrystalGlassPreset::NexusDefault
        );
        assert_eq!(
            UiStyle::KdePlasma68.manifest().default_polarity,
            DefaultPolarity::Dark
        );
        assert_eq!(
            UiStyle::KdePlasma68.manifest().paired_preset,
            CrystalGlassPreset::KdeBreezeDark
        );
        assert_eq!(
            UiStyle::NexusModern.manifest().default_polarity,
            DefaultPolarity::Dark
        );
        assert_eq!(
            UiStyle::NexusModern.manifest().paired_preset,
            CrystalGlassPreset::CrystalGlass
        );

        // 5-step polarity precedence ladder.
        let retro = UiStyle::Retro.manifest();
        let mac = UiStyle::MacOs27.manifest();
        let kde = UiStyle::KdePlasma68.manifest();
        let min = UiStyle::Minimalist.manifest();
        // 1. OS High Contrast overrides Retro hard floor.
        assert!(!resolve_effective_dark_mode(
            retro,
            false,
            true,
            Some(true),
            false
        ));
        // 2. Retro hard floor keeps dark over user light override.
        assert!(resolve_effective_dark_mode(
            retro,
            false,
            false,
            Some(false),
            false
        ));
        // 3. Explicit user override beats style default polarity.
        assert!(!resolve_effective_dark_mode(
            kde,
            false,
            false,
            Some(false),
            true
        ));
        assert!(resolve_effective_dark_mode(
            min,
            false,
            false,
            Some(true),
            false
        ));
        // 4. Style default polarity beats OS Auto.
        assert!(resolve_effective_dark_mode(kde, false, false, None, false));
        assert!(!resolve_effective_dark_mode(min, false, false, None, true));
        // 5. OsAuto follows OS appearance.
        assert!(resolve_effective_dark_mode(mac, false, false, None, true));
        assert!(!resolve_effective_dark_mode(mac, false, false, None, false));

        // Opaque style roster matches Precedence Rule #4.
        let opaque: Vec<UiStyle> = UiStyle::ALL
            .into_iter()
            .filter(|s| s.is_opaque_style())
            .collect();
        assert_eq!(
            opaque,
            vec![
                UiStyle::Retro,
                UiStyle::SteamOs,
                UiStyle::Anime,
                UiStyle::Minimalist,
                UiStyle::SteamPunk,
            ]
        );

        // Slug parsing round-trips cleanly.
        assert_eq!(UiStyle::from_slug("macos-27"), Some(UiStyle::MacOs27));
        assert_eq!(UiStyle::from_slug("windows11"), Some(UiStyle::Windows11));
        assert_eq!(
            UiStyle::from_slug("kde-plasma-68"),
            Some(UiStyle::KdePlasma68)
        );
        assert_eq!(
            UiStyle::from_slug("nexus-modern"),
            Some(UiStyle::NexusModern)
        );
        assert_eq!(UiStyle::from_slug("nonexistent"), None);

        // Unfocused chrome dimming keeps WCAG AA contrast across all 4 Tier-1 styles & 23 presets.
        let mut worst = f64::INFINITY;
        for style in [
            UiStyle::MacOs27,
            UiStyle::Windows11,
            UiStyle::KdePlasma68,
            UiStyle::NexusModern,
        ] {
            for preset in CrystalGlassPreset::ALL {
                let mut meta = preset.metadata();
                for glass in [false, true] {
                    meta.is_glass_enabled = glass;
                    let focused = resolve_surface_tokens(
                        style,
                        &meta,
                        DisplayMode::Color,
                        1.0,
                        EnvFlags {
                            window_focused: true,
                            ..EnvFlags::default()
                        },
                    );
                    let unfocused = resolve_surface_tokens(
                        style,
                        &meta,
                        DisplayMode::Color,
                        1.0,
                        EnvFlags {
                            window_focused: false,
                            ..EnvFlags::default()
                        },
                    );
                    assert!(!focused.chrome_muted);
                    assert!(unfocused.chrome_muted);
                    assert_eq!(focused.chrome_accent, focused.accent);
                    if style == UiStyle::MacOs27 {
                        assert_ne!(
                            unfocused.chrome_accent, focused.chrome_accent,
                            "MacOs27 unfocused window must mute chrome accent ({preset:?})"
                        );
                    }
                    assert_tokens(
                        &unfocused,
                        &format!("{style:?} x {preset:?} unfocused"),
                        &mut worst,
                    );
                }
            }
        }
        assert!(worst >= 4.5);

        // Tier-1 distinctive geometry & widget specs.
        assert!(UiStyle::MacOs27.spec().geometry.sidebar_floating);
        assert!(UiStyle::MacOs27.spec().geometry.active_pill_bleed >= 3.0);
        assert_eq!(
            UiStyle::Windows11.spec().widgets.nav_indicator,
            NavIndicatorStyle::LeftAccentPill
        );
        assert_eq!(UiStyle::Windows11.spec().geometry.card_radius, 8.0);
        assert_eq!(UiStyle::Windows11.spec().geometry.control_radius, 4.0);
        assert_eq!(
            UiStyle::KdePlasma68.spec().widgets.nav_indicator,
            NavIndicatorStyle::LeftHighlightRail
        );
        assert_eq!(
            UiStyle::KdePlasma68.spec().surface.shadow_tier,
            ShadowTier::None
        );
        assert_eq!(
            UiStyle::KdePlasma68.spec().widgets.meter_variant,
            MeterVariant::FlatStrip
        );
        assert!(UiStyle::NexusModern.spec().geometry.sidebar_floating);
    }

    #[test]
    fn batch_a_tokens_win7_vista_and_minimalist_paired_invariants() {
        // Windows 7: daylight Aero sky-blue frame, Explorer sidebar, solid white cards, ice-blue header band.
        let win7_meta = CrystalGlassPreset::CleanLight.metadata();
        let win7 = resolve_surface_tokens(
            UiStyle::Windows7,
            &win7_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(win7.card_fill, Color32::WHITE);
        assert_eq!(win7.card_alpha, 1.0);
        assert!(
            win7.window_fill.b() > win7.window_fill.r(),
            "Win7 Aero chrome must lean sky-blue: {:?}",
            win7.window_fill
        );
        assert!(
            win7.sidebar_fill.b() > win7.sidebar_fill.r(),
            "Win7 Explorer sidebar must be light sky-tinted: {:?}",
            win7.sidebar_fill
        );
        assert!(
            win7.classic_header_bg_bottom.b() > win7.classic_header_bg_bottom.r(),
            "Win7 header band must be pale ice-blue: {:?}",
            win7.classic_header_bg_bottom
        );
        assert_eq!(
            UiStyle::Windows7.spec().widgets.nav_indicator,
            NavIndicatorStyle::AeroBevelPill
        );

        // Windows Vista: dark smoked obsidian glass, aurora emerald-teal accent, ice-cyan text accent, glossy header band.
        let vista_meta = CrystalGlassPreset::OceanDepth.metadata();
        let vista = resolve_surface_tokens(
            UiStyle::WindowsVista,
            &vista_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert!(vista.glass_enabled);
        assert!(relative_luminance(vista.window_fill) < 0.03);
        assert!(relative_luminance(vista.card_fill) < 0.05);
        assert_eq!(vista.accent, Color32::from_rgb(20, 184, 166));
        assert!(vista.text_accent.g() > 180 && vista.text_accent.b() > 180);
        assert_ne!(
            vista.classic_header_bg_top, vista.classic_header_bg_bottom,
            "Vista header band must carry top-half obsidian gloss contrast"
        );
        assert_eq!(
            UiStyle::WindowsVista.manifest().primary_gauge,
            GaugeMetaphor::AnalogDial
        );
        assert_eq!(
            UiStyle::WindowsVista.spec().widgets.nav_indicator,
            NavIndicatorStyle::AeroBevelPill
        );

        // Minimalist: warm matte archival paper (#F4F3EF), zero shadow/blur/gradient, matte black ink (#141414),
        // #DCDAD2 hairline rules, Braun signal-orange (#E85D04) reserved for active dot & focus ring.
        let min_meta = CrystalGlassPreset::Minimalist.metadata();
        let min_tok = resolve_surface_tokens(
            UiStyle::Minimalist,
            &min_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        let paper = Color32::from_rgb(0xF4, 0xF3, 0xEF);
        assert_eq!(min_tok.window_fill, paper);
        assert_eq!(min_tok.sidebar_fill, paper);
        assert_eq!(min_tok.card_fill, paper);
        assert_eq!(min_tok.toolbar_fill, paper);
        assert_eq!(min_tok.classic_header_bg_top, paper);
        assert_eq!(min_tok.classic_header_bg_bottom, paper);
        assert_eq!(min_tok.border, Color32::from_rgb(0xDC, 0xDA, 0xD2));
        assert_eq!(min_tok.text_primary, Color32::from_rgb(0x14, 0x14, 0x14));
        assert_eq!(min_tok.accent, Color32::from_rgb(0x14, 0x14, 0x14));
        assert_eq!(min_tok.signal_accent, Color32::from_rgb(0xE8, 0x5D, 0x04));
        assert_eq!(min_tok.focus_ring, Color32::from_rgb(0xE8, 0x5D, 0x04));
        assert!(!min_tok.glass_enabled);
        assert_eq!(min_tok.card_alpha, 1.0);
        assert_eq!(
            UiStyle::Minimalist.spec().surface.shadow_tier,
            ShadowTier::None
        );
        assert_eq!(
            UiStyle::Minimalist.spec().surface.glass_preference,
            GlassPreference::Opaque
        );
        assert_eq!(
            UiStyle::Minimalist.spec().widgets.nav_indicator,
            NavIndicatorStyle::MinimalistDot
        );
        assert!(
            !UiStyle::Minimalist
                .spec()
                .widgets
                .nav_indicator
                .tints_active_icon()
        );
        assert!(contrast_ratio(min_tok.focus_ring, paper) >= 3.0);
        assert!(contrast_ratio(min_tok.text_muted, paper) >= 4.5);

        // Mono mode desaturates Minimalist signal_accent cleanly.
        let min_mono = resolve_surface_tokens(
            UiStyle::Minimalist,
            &min_meta,
            DisplayMode::Mono,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(min_mono.signal_accent.r(), min_mono.signal_accent.g());
        assert_eq!(min_mono.signal_accent.g(), min_mono.signal_accent.b());
    }

    #[test]
    fn batch_b_tokens_retro_steamos_and_jarvis_paired_invariants() {
        // Retro: brushed gunmetal chassis (#1C1F22), recessed VFD well (#0A0D0E),
        // emerald (#00F0A8) accent, amber (#FFB000) signal LED, opaque glass.
        let retro_meta = CrystalGlassPreset::Techno.metadata();
        let retro = resolve_surface_tokens(
            UiStyle::Retro,
            &retro_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(retro.window_fill, Color32::from_rgb(0x1C, 0x1F, 0x22));
        assert_eq!(retro.sidebar_fill, Color32::from_rgb(0x1C, 0x1F, 0x22));
        assert_eq!(retro.card_fill, Color32::from_rgb(0x0A, 0x0D, 0x0E));
        assert_eq!(retro.accent, Color32::from_rgb(0x00, 0xF0, 0xA8));
        assert_eq!(retro.signal_accent, Color32::from_rgb(0xFF, 0xB0, 0x00));
        assert_eq!(retro.border, Color32::from_rgb(0x3D, 0x43, 0x49));
        assert!(!retro.glass_enabled);
        assert_eq!(retro.card_alpha, 1.0);
        assert_eq!(
            UiStyle::Retro.spec().surface.glass_preference,
            GlassPreference::Opaque
        );
        assert_eq!(
            UiStyle::Retro.spec().widgets.nav_indicator,
            NavIndicatorStyle::RackLedButton
        );
        assert!(
            !UiStyle::Retro
                .spec()
                .widgets
                .nav_indicator
                .tints_active_icon()
        );
        assert!(contrast_ratio(retro.text_muted, retro.card_fill) >= 4.5);

        // SteamOS: navy-slate canvas (#0E141B), raised steel-blue tiles (#1B2838 / #233142),
        // Steam Blue (#1A9FFF), crisp white focus ring, opaque glass.
        let steam_meta = CrystalGlassPreset::Nord.metadata();
        let steam = resolve_surface_tokens(
            UiStyle::SteamOs,
            &steam_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(steam.window_fill, Color32::from_rgb(0x0E, 0x14, 0x1B));
        assert_eq!(steam.card_fill, Color32::from_rgb(0x1B, 0x28, 0x38));
        assert_eq!(steam.elevated_fill, Color32::from_rgb(0x23, 0x31, 0x42));
        assert_eq!(steam.accent, Color32::from_rgb(0x1A, 0x9F, 0xFF));
        assert_eq!(steam.focus_ring, Color32::WHITE);
        assert!(!steam.glass_enabled);
        assert_eq!(steam.card_alpha, 1.0);
        assert_eq!(
            UiStyle::SteamOs.spec().surface.glass_preference,
            GlassPreference::Opaque
        );
        assert!(contrast_ratio(steam.focus_ring, steam.card_fill) >= 3.0);
        assert!(contrast_ratio(steam.text_muted, steam.card_fill) >= 4.5);

        // JARVIS: obsidian-navy canvas (#050A12), tactical frames (#0A1624),
        // ice cyan (#38E8FF), warm amber-gold (#FFB347), opt-in NexusGlass + opaque cards.
        let jarvis_meta = CrystalGlassPreset::Futuristic.metadata();
        let jarvis = resolve_surface_tokens(
            UiStyle::Jarvis,
            &jarvis_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(jarvis.window_fill, Color32::from_rgb(0x05, 0x0A, 0x12));
        assert_eq!(jarvis.card_fill, Color32::from_rgb(0x0A, 0x16, 0x24));
        assert_eq!(jarvis.accent, Color32::from_rgb(0x38, 0xE8, 0xFF));
        assert_eq!(jarvis.signal_accent, Color32::from_rgb(0xFF, 0xB3, 0x47));
        assert!(jarvis.glass_enabled);
        assert_eq!(jarvis.card_alpha, 1.0);
        assert_eq!(
            UiStyle::Jarvis.manifest().primary_gauge,
            GaugeMetaphor::ArcRing
        );
        assert!(contrast_ratio(jarvis.text_muted, jarvis.card_fill) >= 4.5);

        // Mono mode desaturates Retro amber & JARVIS amber-gold cleanly.
        let retro_mono = resolve_surface_tokens(
            UiStyle::Retro,
            &retro_meta,
            DisplayMode::Mono,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(retro_mono.signal_accent.r(), retro_mono.signal_accent.g());
        let jarvis_mono = resolve_surface_tokens(
            UiStyle::Jarvis,
            &jarvis_meta,
            DisplayMode::Mono,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(jarvis_mono.signal_accent.r(), jarvis_mono.signal_accent.g());
    }

    #[test]
    fn batch_c_tokens_anime_sakura_and_steampunk_paired_invariants() {
        // Anime: deep ink-charcoal canvas (#12131C), slate panels (#1B1E2E), electric cyan (#00E5FF),
        // hot coral-magenta (#FF2E63), bright white text (#FFFFFF), opaque glass + opaque cards.
        let anime_meta = CrystalGlassPreset::Anime.metadata();
        let anime = resolve_surface_tokens(
            UiStyle::Anime,
            &anime_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(anime.window_fill, Color32::from_rgb(0x12, 0x13, 0x1C));
        assert_eq!(anime.card_fill, Color32::from_rgb(0x1B, 0x1E, 0x2E));
        assert_eq!(anime.text_primary, Color32::WHITE);
        assert_eq!(anime.accent, Color32::from_rgb(0x00, 0xE5, 0xFF));
        assert_eq!(anime.signal_accent, Color32::from_rgb(0xFF, 0x2E, 0x63));
        assert_eq!(anime.border, Color32::from_rgb(0x08, 0x09, 0x0F));
        assert!(!anime.glass_enabled);
        assert_eq!(anime.card_alpha, 1.0);
        assert_eq!(
            UiStyle::Anime.spec().surface.glass_preference,
            GlassPreference::Opaque
        );
        assert!(contrast_ratio(anime.text_primary, anime.card_fill) >= 4.5);
        assert!(contrast_ratio(anime.text_muted, anime.card_fill) >= 4.5);
        assert!(contrast_ratio(anime.focus_ring, anime.card_fill) >= 3.0);

        // Sakura: warm ivory-blush washi canvas (#FDF8F9), solid pearl cards (#FFFFFF),
        // rose-taupe hairline border (#EEDBE0), deep plum-charcoal text (#2A1F26),
        // sakura pink (#DF6E8A), matcha sage (#5E9C76), soft LiquidGlass chrome.
        let mut sakura_meta = CrystalGlassPreset::CherryBlossom.metadata();
        let sakura_solid = resolve_surface_tokens(
            UiStyle::Sakura,
            &sakura_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert!(!sakura_solid.glass_enabled);
        assert_eq!(sakura_solid.card_alpha, 1.0);
        sakura_meta.is_glass_enabled = true;
        let sakura = resolve_surface_tokens(
            UiStyle::Sakura,
            &sakura_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(sakura.window_fill, Color32::from_rgb(0xFD, 0xF8, 0xF9));
        assert_eq!(sakura.card_fill, Color32::WHITE);
        assert_eq!(sakura.border, Color32::from_rgb(0xEE, 0xDB, 0xE0));
        assert_eq!(sakura.text_primary, Color32::from_rgb(0x2A, 0x1F, 0x26));
        assert_eq!(sakura.accent, Color32::from_rgb(0xDF, 0x6E, 0x8A));
        assert_eq!(sakura.signal_accent, Color32::from_rgb(0x5E, 0x9C, 0x76));
        assert!(sakura.glass_enabled);
        assert!(
            sakura.sidebar_alpha < 1.0,
            "Sakura glass mode must keep soft frosted sidebar translucency"
        );
        assert_eq!(sakura.card_alpha, 1.0);
        assert!(contrast_ratio(sakura.text_primary, sakura.card_fill) >= 4.5);
        assert!(contrast_ratio(sakura.text_muted, sakura.card_fill) >= 4.5);
        assert!(contrast_ratio(sakura.text_secondary, sakura.window_fill) >= 4.5);
        assert!(contrast_ratio(sakura.focus_ring, sakura.card_fill) >= 3.0);

        // SteamPunk: dark wrought iron chassis (#1C1714), brushed antique brass (#C89B54),
        // warm amber filament glow (#E89B34), warm ivory engraved text (#F5E6C8), opaque glass.
        let sp_meta = CrystalGlassPreset::Sunset.metadata();
        let sp = resolve_surface_tokens(
            UiStyle::SteamPunk,
            &sp_meta,
            DisplayMode::Color,
            1.0,
            EnvFlags::default(),
        );
        assert_eq!(sp.window_fill, Color32::from_rgb(0x1C, 0x17, 0x14));
        assert_eq!(sp.card_fill, Color32::from_rgb(0x23, 0x1C, 0x17));
        assert_eq!(sp.accent, Color32::from_rgb(0xC8, 0x9B, 0x54));
        assert_eq!(sp.signal_accent, Color32::from_rgb(0xE8, 0x9B, 0x34));
        assert_eq!(sp.text_primary, Color32::from_rgb(0xF5, 0xE6, 0xC8));
        assert!(!sp.glass_enabled);
        assert_eq!(sp.card_alpha, 1.0);
        assert_eq!(
            UiStyle::SteamPunk.spec().surface.glass_preference,
            GlassPreference::Opaque
        );
        assert_eq!(
            UiStyle::SteamPunk.manifest().primary_gauge,
            GaugeMetaphor::AnalogDial
        );
        assert_eq!(
            UiStyle::SteamPunk.spec().widgets.nav_indicator,
            NavIndicatorStyle::RackLedButton
        );
        assert!(contrast_ratio(sp.text_primary, sp.card_fill) >= 4.5);
        assert!(contrast_ratio(sp.text_muted, sp.card_fill) >= 4.5);
        assert!(contrast_ratio(sp.focus_ring, sp.card_fill) >= 3.0);

        // Mono mode desaturates Batch C signal accents cleanly.
        for (style, meta) in [
            (UiStyle::Anime, &anime_meta),
            (UiStyle::Sakura, &sakura_meta),
            (UiStyle::SteamPunk, &sp_meta),
        ] {
            let mono =
                resolve_surface_tokens(style, meta, DisplayMode::Mono, 1.0, EnvFlags::default());
            assert_eq!(mono.signal_accent.r(), mono.signal_accent.g());
            assert_eq!(mono.signal_accent.g(), mono.signal_accent.b());
        }
    }
}
