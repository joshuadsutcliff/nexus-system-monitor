use std::ffi::CString;
use std::mem;
use std::sync::Mutex;

use objc2::encode::Encode;
use objc2::ffi;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, NSString, ns_string};

static REOPEN_CALLBACK: Mutex<Option<Box<dyn Fn() + Send + Sync>>> = Mutex::new(None);
static SETTINGS_CALLBACK: Mutex<Option<Box<dyn Fn() + Send + Sync>>> = Mutex::new(None);

type ReopenFn = extern "C" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool;
type MenuActionFn = extern "C" fn(*mut AnyObject, Sel, *mut AnyObject);

extern "C" fn handle_application_reopen(
    _this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
    _has_visible_windows: Bool,
) -> Bool {
    if let Ok(guard) = REOPEN_CALLBACK.lock()
        && let Some(cb) = guard.as_ref()
    {
        cb();
    }
    Bool::YES
}

extern "C" fn handle_open_settings(_this: *mut AnyObject, _cmd: Sel, _sender: *mut AnyObject) {
    if let Ok(guard) = SETTINGS_CALLBACK.lock()
        && let Some(cb) = guard.as_ref()
    {
        cb();
    }
}

fn make_menu_item(
    mtm: MainThreadMarker,
    title: &NSString,
    selector: Option<Sel>,
    key: &NSString,
    masks: Option<NSEventModifierFlags>,
) -> Retained<NSMenuItem> {
    // SAFETY: `mtm.alloc()` allocates a fresh `NSMenuItem` initialized immediately via
    // `initWithTitle:action:keyEquivalent:` with valid Foundation strings and optional selector.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), title, selector, key)
    };
    if let Some(masks) = masks {
        item.setKeyEquivalentModifierMask(masks);
    }
    item
}

/// Installs the standard macOS application menu bar titled `"Nexus System Monitor"` when
/// `winit`'s default menu is disabled via `with_default_menu(false)`.
pub fn install_macos_app_menu() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let menubar = NSMenu::new(mtm);
    let app_menu_item = NSMenuItem::new(mtm);
    menubar.addItem(&app_menu_item);

    let app_menu = NSMenu::new(mtm);
    let empty_key = ns_string!("");

    let about_item = make_menu_item(
        mtm,
        ns_string!("About Nexus System Monitor"),
        Some(sel!(orderFrontStandardAboutPanel:)),
        empty_key,
        None,
    );
    let sep_about = NSMenuItem::separatorItem(mtm);
    let settings_item = make_menu_item(
        mtm,
        ns_string!("Settings..."),
        Some(sel!(nexusOpenSettings:)),
        ns_string!(","),
        Some(NSEventModifierFlags::NSEventModifierFlagCommand),
    );
    let sep_top = NSMenuItem::separatorItem(mtm);

    let services_menu = NSMenu::new(mtm);
    let services_item = make_menu_item(mtm, ns_string!("Services"), None, empty_key, None);
    services_item.setSubmenu(Some(&services_menu));

    let sep_mid = NSMenuItem::separatorItem(mtm);
    let hide_item = make_menu_item(
        mtm,
        ns_string!("Hide Nexus System Monitor"),
        Some(sel!(hide:)),
        ns_string!("h"),
        None,
    );
    let hide_others_item = make_menu_item(
        mtm,
        ns_string!("Hide Others"),
        Some(sel!(hideOtherApplications:)),
        ns_string!("h"),
        Some(
            NSEventModifierFlags::NSEventModifierFlagOption
                | NSEventModifierFlags::NSEventModifierFlagCommand,
        ),
    );
    let show_all_item = make_menu_item(
        mtm,
        ns_string!("Show All"),
        Some(sel!(unhideAllApplications:)),
        empty_key,
        None,
    );
    let sep_bot = NSMenuItem::separatorItem(mtm);
    let quit_item = make_menu_item(
        mtm,
        ns_string!("Quit Nexus System Monitor"),
        Some(sel!(terminate:)),
        ns_string!("q"),
        None,
    );

    app_menu.addItem(&about_item);
    app_menu.addItem(&sep_about);
    app_menu.addItem(&settings_item);
    app_menu.addItem(&sep_top);
    app_menu.addItem(&services_item);
    app_menu.addItem(&sep_mid);
    app_menu.addItem(&hide_item);
    app_menu.addItem(&hide_others_item);
    app_menu.addItem(&show_all_item);
    app_menu.addItem(&sep_bot);
    app_menu.addItem(&quit_item);
    app_menu_item.setSubmenu(Some(&app_menu));

    // SAFETY: `services_menu` is a freshly constructed `NSMenu` on the main thread.
    unsafe { app.setServicesMenu(Some(&services_menu)) };
    app.setMainMenu(Some(&menubar));
}

/// Registers `applicationShouldHandleReopen:hasVisibleWindows:` on `winit`'s
/// `WinitApplicationDelegate` class without replacing `NSApplication.delegate`, and refreshes
/// AppKit's delegate selector cache so Dock clicks invoke `on_reopen`.
pub fn install_macos_reopen_handler(on_reopen: Box<dyn Fn() + Send + Sync + 'static>) {
    if let Ok(mut guard) = REOPEN_CALLBACK.lock() {
        *guard = Some(on_reopen);
    }

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: `app` is the shared `NSApplication` on the main thread, and `delegate` is retained immediately.
    let Some(delegate) = (unsafe { app.delegate() }) else {
        return;
    };

    let sel = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
    // SAFETY: `delegate` is a valid Objective-C object conforming to `NSApplicationDelegate`,
    // so querying `-class` and `-respondsToSelector:` on the main thread is valid.
    let (cls, already_responds): (&AnyClass, Bool) = unsafe {
        (
            msg_send![&*delegate, class],
            msg_send![&*delegate, respondsToSelector: sel],
        )
    };
    if !already_responds.as_bool() {
        let encoding = format!(
            "{}{}{}{}{}",
            Bool::ENCODING,
            <*mut AnyObject>::ENCODING,
            Sel::ENCODING,
            <*mut AnyObject>::ENCODING,
            Bool::ENCODING
        );
        if let Ok(c_types) = CString::new(encoding) {
            // SAFETY: `handle_application_reopen` matches the Objective-C signature
            // `-(BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)flag`,
            // and `cls` is `WinitApplicationDelegate` retrieved on the main thread.
            unsafe {
                let imp: Imp = mem::transmute::<ReopenFn, Imp>(handle_application_reopen);
                let _ = ffi::class_addMethod(
                    (cls as *const AnyClass)
                        .cast_mut()
                        .cast::<ffi::objc_class>(),
                    sel.as_ptr(),
                    Some(imp),
                    c_types.as_ptr(),
                );
            }
        }
    }

    // Refresh AppKit's cached delegate selector flags while keeping `delegate` strongly retained.
    app.setDelegate(None);
    app.setDelegate(Some(&*delegate));
}

/// Registers `nexusOpenSettings:` on `winit`'s `WinitApplicationDelegate` class so the native
/// macOS App menu `Settings...` (`Cmd+,`) item invokes `on_settings`.
pub fn install_macos_settings_handler(on_settings: Box<dyn Fn() + Send + Sync + 'static>) {
    if let Ok(mut guard) = SETTINGS_CALLBACK.lock() {
        *guard = Some(on_settings);
    }

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: `app` is the shared `NSApplication` on the main thread, and `delegate` is retained immediately.
    let Some(delegate) = (unsafe { app.delegate() }) else {
        return;
    };

    let sel = sel!(nexusOpenSettings:);
    // SAFETY: `delegate` is a valid Objective-C object conforming to `NSApplicationDelegate`,
    // so querying `-class` and `-respondsToSelector:` on the main thread is valid.
    let (cls, already_responds): (&AnyClass, Bool) = unsafe {
        (
            msg_send![&*delegate, class],
            msg_send![&*delegate, respondsToSelector: sel],
        )
    };
    if !already_responds.as_bool() {
        let encoding = format!(
            "v{}{}{}",
            <*mut AnyObject>::ENCODING,
            Sel::ENCODING,
            <*mut AnyObject>::ENCODING,
        );
        if let Ok(c_types) = CString::new(encoding) {
            // SAFETY: `handle_open_settings` matches the Objective-C signature
            // `-(void)nexusOpenSettings:(id)sender`, and `cls` is `WinitApplicationDelegate`
            // retrieved on the main thread.
            unsafe {
                let imp: Imp = mem::transmute::<MenuActionFn, Imp>(handle_open_settings);
                let _ = ffi::class_addMethod(
                    (cls as *const AnyClass)
                        .cast_mut()
                        .cast::<ffi::objc_class>(),
                    sel.as_ptr(),
                    Some(imp),
                    c_types.as_ptr(),
                );
            }
        }
    }

    // Refresh AppKit's cached delegate selector flags while keeping `delegate` strongly retained.
    app.setDelegate(None);
    app.setDelegate(Some(&*delegate));
}
