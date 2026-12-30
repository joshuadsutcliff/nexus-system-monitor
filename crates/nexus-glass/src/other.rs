use crate::{BackdropFrame, GlassBackendKind, GlassConfig, GlassMaterialHint};
use raw_window_handle::WindowHandle;
use std::sync::Arc;

pub(crate) fn os_prefers_reduced_transparency() -> bool {
    crate::linux_probe::os_prefers_reduced_transparency()
}

pub(crate) struct PlatformGlassState {
    kind: GlassBackendKind,
}

impl PlatformGlassState {
    pub(crate) fn new() -> Self {
        Self {
            kind: GlassBackendKind::Solid,
        }
    }

    pub(crate) fn kind(&self) -> GlassBackendKind {
        self.kind
    }

    pub(crate) fn poll_backdrop_frame(
        &mut self,
        _handle: WindowHandle<'_>,
        _enabled: bool,
        _freeze_behind: bool,
        _is_foreground: bool,
    ) -> Option<Arc<BackdropFrame>> {
        None
    }

    pub(crate) fn shutdown(&mut self) {}

    pub(crate) fn apply(
        &mut self,
        _handle: WindowHandle<'_>,
        enabled: bool,
        _dark_mode: bool,
        corner_radius: f64,
        config: &GlassConfig,
    ) -> GlassBackendKind {
        // No native backdrop API here; the compositor owns blur and rounding. Read both
        // fields so the configuration is observed (and not dead) on this target.
        let _radius = config.effective_radius(corner_radius);
        let translucent = config.material_hint != GlassMaterialHint::Opaque;
        self.kind = if enabled && translucent {
            GlassBackendKind::LinuxCompositor
        } else {
            GlassBackendKind::Solid
        };
        self.kind
    }
}
