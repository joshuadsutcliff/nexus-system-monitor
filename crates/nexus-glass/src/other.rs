use crate::{BackdropFrame, GlassBackendKind};
use raw_window_handle::WindowHandle;
use std::sync::Arc;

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
        _corner_radius: f64,
    ) -> GlassBackendKind {
        self.kind = if enabled {
            GlassBackendKind::LinuxCompositor
        } else {
            GlassBackendKind::Solid
        };
        self.kind
    }
}
