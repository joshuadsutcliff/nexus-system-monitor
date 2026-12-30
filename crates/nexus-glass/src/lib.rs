#[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
mod linux_probe;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod other;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
use macos::{
    PlatformGlassState, os_prefers_reduced_transparency as platform_prefers_reduced_transparency,
};
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use other::{
    PlatformGlassState, os_prefers_reduced_transparency as platform_prefers_reduced_transparency,
};
#[cfg(target_os = "windows")]
use windows::{
    PlatformGlassState, os_prefers_reduced_transparency as platform_prefers_reduced_transparency,
};

/// Queries the native OS Reduced Transparency accessibility setting.
///
/// - macOS: reads `NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency`.
/// - Windows: reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\EnableTransparency`
///   (`0` means reduced transparency).
/// - Linux / other: reads bounded desktop config files (`kwinrc`, `xfwm4.xml`) and
///   optional `NEXUS_REDUCED_TRANSPARENCY` env override, failing open to `false`.
pub fn os_prefers_reduced_transparency() -> bool {
    platform_prefers_reduced_transparency()
}

/// Active platform backdrop implementation backing a Nexus window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GlassBackendKind {
    MacOsLiquidGlass,
    MacOsVibrancy,
    WindowsDwmAcrylic,
    WindowsCapture,
    LinuxCompositor,
    #[default]
    Solid,
}

impl GlassBackendKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::MacOsLiquidGlass => "macOS NexusGlass (NSGlassEffectView)",
            Self::MacOsVibrancy => "macOS NexusGlass (Vibrancy)",
            Self::WindowsDwmAcrylic => "Windows NexusGlass (DWM Acrylic)",
            Self::WindowsCapture => "Windows NexusGlass (DXGI Capture)",
            Self::LinuxCompositor => "Linux Compositor NexusGlass",
            Self::Solid => "Solid",
        }
    }
}

/// User-facing NexusGlass tuning parameters (`0..=100` sliders + freeze-behind flag).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NexusGlassParams {
    pub frost: u8,
    pub tint: u8,
    pub refraction: u8,
    pub saturation: u8,
    pub surface_wash: u8,
    pub freeze_behind: bool,
}

impl NexusGlassParams {
    pub const DEFAULT_FROST: u8 = 52;
    pub const DEFAULT_TINT: u8 = 50;
    pub const DEFAULT_REFRACTION: u8 = 67;
    pub const DEFAULT_SATURATION: u8 = 62;
    pub const DEFAULT_SURFACE_WASH: u8 = 50;
    pub const DEFAULT_FREEZE_BEHIND: bool = false;

    pub fn reset_defaults(&mut self) {
        *self = Self::default();
    }

    pub fn clamped(self) -> Self {
        Self {
            frost: self.frost.min(100),
            tint: self.tint.min(100),
            refraction: self.refraction.min(100),
            saturation: self.saturation.min(100),
            surface_wash: self.surface_wash.min(100),
            freeze_behind: self.freeze_behind,
        }
    }
}

impl Default for NexusGlassParams {
    fn default() -> Self {
        Self {
            frost: Self::DEFAULT_FROST,
            tint: Self::DEFAULT_TINT,
            refraction: Self::DEFAULT_REFRACTION,
            saturation: Self::DEFAULT_SATURATION,
            surface_wash: Self::DEFAULT_SURFACE_WASH,
            freeze_behind: Self::DEFAULT_FREEZE_BEHIND,
        }
    }
}

/// Preferred native material family for the backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GlassMaterialHint {
    /// Backend default material.
    #[default]
    Default,
    /// Sidebar-style material (macOS Sidebar, Windows Mica).
    Sidebar,
    /// HUD-style material (macOS HudWindow, Windows Acrylic).
    HudWindow,
    /// No translucent backdrop.
    Opaque,
}

/// Per-window glass configuration passed to [`GlassWindowController::apply_config`].
///
/// `corner_radius` overrides the radius argument of `apply` when `Some`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlassConfig {
    pub corner_radius: Option<f32>,
    pub material_hint: GlassMaterialHint,
}

impl GlassConfig {
    /// Effective corner radius: the config override, else `fallback`.
    pub fn effective_radius(&self, fallback: f64) -> f64 {
        self.corner_radius.map_or(fallback, f64::from)
    }
}

use std::sync::Arc;

/// Captured behind-window desktop pixels (`BGRA8`) plus UV mapping into the padded crop texture.
#[derive(Debug, Clone, PartialEq)]
pub struct BackdropFrame {
    pub width: u32,
    pub height: u32,
    pub uv_rect: [f32; 4],
    pub revision: u64,
    pub bgra: Vec<u8>,
}

/// Safe cross-platform controller managing the native backdrop layer for a window.
pub struct GlassWindowController {
    inner: PlatformGlassState,
}

impl Default for GlassWindowController {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassWindowController {
    pub fn new() -> Self {
        Self {
            inner: PlatformGlassState::new(),
        }
    }

    pub fn apply(
        &mut self,
        handle: raw_window_handle::WindowHandle<'_>,
        enabled: bool,
        dark_mode: bool,
        corner_radius: f64,
    ) -> GlassBackendKind {
        self.apply_config(
            handle,
            enabled,
            dark_mode,
            corner_radius,
            &GlassConfig::default(),
        )
    }

    pub fn apply_config(
        &mut self,
        handle: raw_window_handle::WindowHandle<'_>,
        enabled: bool,
        dark_mode: bool,
        corner_radius: f64,
        config: &GlassConfig,
    ) -> GlassBackendKind {
        self.inner
            .apply(handle, enabled, dark_mode, corner_radius, config)
    }

    pub fn poll_backdrop_frame(
        &mut self,
        handle: raw_window_handle::WindowHandle<'_>,
        enabled: bool,
        freeze_behind: bool,
        is_foreground: bool,
    ) -> Option<Arc<BackdropFrame>> {
        self.inner
            .poll_backdrop_frame(handle, enabled, freeze_behind, is_foreground)
    }

    pub fn shutdown(&mut self) {
        self.inner.shutdown();
    }

    pub fn kind(&self) -> GlassBackendKind {
        self.inner.kind()
    }
}

impl Drop for GlassWindowController {
    fn drop(&mut self) {
        self.inner.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nexusglass_params_defaults_and_reset() {
        let mut p = NexusGlassParams::default();
        assert_eq!(
            (
                p.frost,
                p.tint,
                p.refraction,
                p.saturation,
                p.surface_wash,
                p.freeze_behind
            ),
            (52, 50, 67, 62, 50, false)
        );
        p.frost = 99;
        p.freeze_behind = true;
        p.reset_defaults();
        assert_eq!(p, NexusGlassParams::default());
    }

    #[test]
    fn glass_config_defaults_and_radius_override() {
        let c = GlassConfig::default();
        assert_eq!(c.material_hint, GlassMaterialHint::Default);
        assert_eq!(c.effective_radius(10.0), 10.0);
        let c = GlassConfig {
            corner_radius: Some(4.0),
            ..GlassConfig::default()
        };
        assert_eq!(c.effective_radius(10.0), 4.0);
    }

    #[test]
    fn backend_kind_labels_are_non_empty() {
        for kind in [
            GlassBackendKind::MacOsLiquidGlass,
            GlassBackendKind::MacOsVibrancy,
            GlassBackendKind::WindowsDwmAcrylic,
            GlassBackendKind::WindowsCapture,
            GlassBackendKind::LinuxCompositor,
            GlassBackendKind::Solid,
        ] {
            assert!(!kind.label().is_empty());
        }
        assert_eq!(GlassWindowController::new().kind(), GlassBackendKind::Solid);
    }
}
