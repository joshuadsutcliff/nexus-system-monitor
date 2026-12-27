use crate::{BackdropFrame, GlassBackendKind, GlassConfig, GlassMaterialHint};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameVibrantDark,
    NSAppearanceNameVibrantLight, NSAutoresizingMaskOptions, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::MainThreadMarker;
use raw_window_handle::{RawWindowHandle, WindowHandle};
use std::sync::Arc;

/// Queries AppKit's native `NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency`.
/// Returns `false` if `NSWorkspace` is unavailable or does not respond to the selector.
pub(crate) fn os_prefers_reduced_transparency() -> bool {
    let Some(cls) = AnyClass::get("NSWorkspace") else {
        return false;
    };
    // SAFETY: `NSWorkspace.sharedWorkspace` is a documented AppKit singleton and
    // `accessibilityDisplayShouldReduceTransparency` returns a `BOOL`. Null and
    // selector checks guard every message send.
    unsafe {
        let workspace: *mut AnyObject = msg_send![cls, sharedWorkspace];
        if workspace.is_null() {
            return false;
        }
        let responds: Bool = msg_send![
            workspace,
            respondsToSelector: sel!(accessibilityDisplayShouldReduceTransparency)
        ];
        if !responds.as_bool() {
            return false;
        }
        let reduced: Bool = msg_send![workspace, accessibilityDisplayShouldReduceTransparency];
        reduced.as_bool()
    }
}

pub(crate) fn effective_glass_enabled(
    enabled: bool,
    material_hint: GlassMaterialHint,
    reduced_transparency: bool,
) -> bool {
    enabled && material_hint != GlassMaterialHint::Opaque && !reduced_transparency
}

pub(crate) struct PlatformGlassState {
    kind: GlassBackendKind,
    backdrop_view: Option<Retained<NSView>>,
    is_liquid_glass: bool,
}

impl PlatformGlassState {
    pub(crate) fn new() -> Self {
        Self {
            kind: GlassBackendKind::Solid,
            backdrop_view: None,
            is_liquid_glass: false,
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
        handle: WindowHandle<'_>,
        enabled: bool,
        dark_mode: bool,
        corner_radius: f64,
        config: &GlassConfig,
    ) -> GlassBackendKind {
        let corner_radius = config.effective_radius(corner_radius);
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            self.kind = GlassBackendKind::Solid;
            return self.kind;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return self.kind;
        };
        // `Opaque` or OS Reduced Transparency disables vibrancy and swaps to a solid surface.
        let enabled = effective_glass_enabled(
            enabled,
            config.material_hint,
            os_prefers_reduced_transparency(),
        );

        // SAFETY: `appkit.ns_view` is a valid non-null `NSView` pointer for the duration of
        // `WindowHandle<'_>` borrow on the AppKit main thread.
        let ns_view: &NSView = unsafe { &*appkit.ns_view.as_ptr().cast::<NSView>() };
        let ns_window = ns_view.window();

        if !enabled {
            if let Some(view) = self.backdrop_view.take() {
                view.setHidden(true);
                // SAFETY: Removing our own backdrop view on the AppKit main thread.
                unsafe { view.removeFromSuperview() };
            }
            self.is_liquid_glass = false;
            if let Some(win) = ns_window {
                win.setHasShadow(true);
            }
            self.kind = GlassBackendKind::Solid;
            return self.kind;
        }

        // Attach the backdrop view to `ns_view.superview()` (`NSThemeFrame`) behind `ns_view`
        // (never inside `WinitView` itself).
        // SAFETY: `superview` returns an optional retained `NSView` on the main thread.
        let Some(superview) = (unsafe { ns_view.superview() }) else {
            self.kind = GlassBackendKind::Solid;
            return self.kind;
        };

        if self.backdrop_view.is_none() {
            let bounds = superview.bounds();
            if let Some(glass_cls) = AnyClass::get("NSGlassEffectView") {
                // SAFETY: `NSGlassEffectView` is an `NSView` subclass on macOS 26+.
                // `alloc` + `initWithFrame:` returns a +1 retained instance.
                let raw_alloc: *mut AnyObject = unsafe { msg_send![glass_cls, alloc] };
                let raw_view: *mut NSView = unsafe { msg_send![raw_alloc, initWithFrame: bounds] };
                if let Some(view) = unsafe { Retained::from_raw(raw_view) } {
                    self.backdrop_view = Some(view);
                    self.is_liquid_glass = true;
                }
            }

            if self.backdrop_view.is_none() {
                // SAFETY: Allocating and configuring `NSVisualEffectView` on the main thread.
                let vev = unsafe {
                    let v = NSVisualEffectView::initWithFrame(mtm.alloc(), bounds);
                    v.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
                    v.setMaterial(NSVisualEffectMaterial::Sidebar);
                    v.setState(NSVisualEffectState::FollowsWindowActiveState);
                    v
                };
                self.backdrop_view = Some(Retained::into_super(vev));
                self.is_liquid_glass = false;
            }
        }

        let Some(view) = self.backdrop_view.as_ref() else {
            self.kind = GlassBackendKind::Solid;
            return self.kind;
        };

        if !self.is_liquid_glass {
            let material = match config.material_hint {
                GlassMaterialHint::HudWindow => NSVisualEffectMaterial::HUDWindow,
                _ => NSVisualEffectMaterial::Sidebar,
            };
            // SAFETY: When `is_liquid_glass` is false the view was created above as an
            // `NSVisualEffectView`, so the cast is valid; main-thread property set.
            unsafe {
                let vev: &NSVisualEffectView =
                    &*Retained::as_ptr(view).cast::<NSVisualEffectView>();
                vev.setMaterial(material);
            }
        }

        let bounds = superview.bounds();
        // SAFETY: Setting frame, autoresizing mask, and appearance on our AppKit view on main thread.
        unsafe {
            view.setFrame(bounds);
            view.setAutoresizingMask(
                NSAutoresizingMaskOptions::NSViewWidthSizable
                    | NSAutoresizingMaskOptions::NSViewHeightSizable,
            );
        }
        view.setHidden(false);

        let appearance_name = unsafe {
            if dark_mode {
                NSAppearanceNameVibrantDark
            } else {
                NSAppearanceNameVibrantLight
            }
        };
        if let Some(appearance) = NSAppearance::appearanceNamed(appearance_name) {
            // SAFETY: Valid `NSAppearance` reference passed to `NSAppearanceCustomization::setAppearance:`.
            unsafe { view.setAppearance(Some(&appearance)) };
        }

        if self.is_liquid_glass {
            if corner_radius > 0.0 {
                // SAFETY: Guarded by `respondsToSelector:` for macOS 26 `NSGlassEffectView`.
                let responds: Bool =
                    unsafe { msg_send![&**view, respondsToSelector: sel!(setCornerRadius:)] };
                if responds.as_bool() {
                    // SAFETY: Selector verified above.
                    unsafe {
                        let _: () = msg_send![&**view, setCornerRadius: corner_radius];
                    }
                }
            }
            if let Some(win) = ns_window {
                win.setHasShadow(false);
            }
            self.kind = GlassBackendKind::MacOsLiquidGlass;
        } else {
            if let Some(win) = ns_window {
                win.setHasShadow(true);
            }
            self.kind = GlassBackendKind::MacOsVibrancy;
        }

        // SAFETY: Checking current superview pointer identity and positioning below `ns_view`.
        let already_attached = unsafe { view.superview() }
            .is_some_and(|sv| std::ptr::eq(Retained::as_ptr(&sv), Retained::as_ptr(&superview)));
        if !already_attached {
            // SAFETY: `superview` is `NSThemeFrame` and `ns_view` is its direct child.
            unsafe {
                superview.addSubview_positioned_relativeTo(
                    view,
                    NSWindowOrderingMode::NSWindowBelow,
                    Some(ns_view),
                );
            }
        }

        self.kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_transparency_forces_solid_fallback() {
        assert!(effective_glass_enabled(
            true,
            GlassMaterialHint::Default,
            false
        ));
        assert!(!effective_glass_enabled(
            true,
            GlassMaterialHint::Default,
            true
        ));
        assert!(!effective_glass_enabled(
            true,
            GlassMaterialHint::Opaque,
            false
        ));
        assert!(!effective_glass_enabled(
            false,
            GlassMaterialHint::Sidebar,
            false
        ));
    }

    #[test]
    fn os_reduced_transparency_probe_succeeds() {
        let _ = os_prefers_reduced_transparency();
    }
}
