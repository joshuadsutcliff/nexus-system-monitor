use crate::{BackdropFrame, GlassBackendKind, GlassConfig, GlassMaterialHint};
use raw_window_handle::{RawWindowHandle, WindowHandle};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter,
    IDXGIFactory1, IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, IsIconic, IsWindow, SetWindowDisplayAffinity, WINDOW_DISPLAY_AFFINITY,
};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND as SYS_HWND};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Controls::MARGINS;

const WDA_NONE: WINDOW_DISPLAY_AFFINITY = WINDOW_DISPLAY_AFFINITY(0x0000_0000);
const WDA_EXCLUDEFROMCAPTURE: WINDOW_DISPLAY_AFFINITY = WINDOW_DISPLAY_AFFINITY(0x0000_0011);
const CAPTURE_PAD_PX: i32 = 64;
const PERSISTENT_DUP_FAIL_THRESHOLD: u32 = 3;

#[derive(Default)]
struct CaptureShared {
    hwnd: isize,
    enabled: bool,
    freeze_behind: bool,
    is_foreground: bool,
    latest_frame: Option<Arc<BackdropFrame>>,
    capture_active: bool,
}

pub(crate) struct PlatformGlassState {
    kind: GlassBackendKind,
    shared: Arc<Mutex<CaptureShared>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    last_affinity: Option<(isize, bool)>,
}

impl PlatformGlassState {
    pub(crate) fn new() -> Self {
        Self {
            kind: GlassBackendKind::Solid,
            shared: Arc::new(Mutex::new(CaptureShared::default())),
            stop_flag: Arc::new(AtomicBool::new(false)),
            worker: None,
            last_affinity: None,
        }
    }

    pub(crate) fn kind(&self) -> GlassBackendKind {
        self.kind
    }

    pub(crate) fn apply(
        &mut self,
        handle: WindowHandle<'_>,
        enabled: bool,
        dark_mode: bool,
        corner_radius: f64,
        config: &GlassConfig,
    ) -> GlassBackendKind {
        let corner_radius = config.effective_radius(corner_radius);
        let enabled = enabled && config.material_hint != GlassMaterialHint::Opaque;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            self.kind = GlassBackendKind::Solid;
            return self.kind;
        };
        let hwnd_val = win32.hwnd.get();
        let hwnd = hwnd_val as SYS_HWND;
        let dark: i32 = i32::from(dark_mode);
        let backdrop: i32 = if !enabled {
            DWMSBT_NONE
        } else {
            match config.material_hint {
                GlassMaterialHint::Sidebar => DWMSBT_MAINWINDOW,
                _ => DWMSBT_TRANSIENTWINDOW,
            }
        };
        let corner_pref: i32 = if corner_radius <= 0.0 {
            DWMWCP_DONOTROUND
        } else if corner_radius < 6.0 {
            DWMWCP_ROUNDSMALL
        } else {
            DWMWCP_ROUND
        };
        // SAFETY: `hwnd` is borrowed from a valid `WindowHandle<'_>` and attribute payloads are
        // stack-allocated 32-bit integers / `MARGINS` matching DWM API expectations.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                (&raw const backdrop).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner_pref).cast(),
                std::mem::size_of::<i32>() as u32,
            );
            let border_color: u32 = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const border_color).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &raw const margins);
        }

        let (capture_active, freeze_behind) = {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.hwnd = hwnd_val;
            s.enabled = enabled;
            if !enabled {
                s.latest_frame = None;
                s.capture_active = false;
            }
            (
                s.capture_active && s.latest_frame.is_some(),
                s.freeze_behind,
            )
        };

        // Keep `WDA_EXCLUDEFROMCAPTURE` only while live DXGI capture is active.
        // Once Freeze Behind holds a captured backdrop frame, clear the affinity
        // so screenshots (Snipping Tool, PrintScreen) capture the glass window.
        self.sync_affinity(hwnd_val, enabled && !(freeze_behind && capture_active));

        if enabled {
            self.ensure_worker_started();
        }

        self.kind = if !enabled {
            GlassBackendKind::Solid
        } else if capture_active {
            GlassBackendKind::WindowsCapture
        } else {
            GlassBackendKind::WindowsDwmAcrylic
        };
        self.kind
    }

    pub(crate) fn poll_backdrop_frame(
        &mut self,
        handle: WindowHandle<'_>,
        enabled: bool,
        freeze_behind: bool,
        is_foreground: bool,
    ) -> Option<Arc<BackdropFrame>> {
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            self.kind = GlassBackendKind::Solid;
            return None;
        };
        let hwnd_val = win32.hwnd.get();

        if enabled {
            self.ensure_worker_started();
        }

        let frame = {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.hwnd = hwnd_val;
            s.enabled = enabled;
            s.freeze_behind = freeze_behind;
            s.is_foreground = is_foreground;
            if !enabled {
                s.latest_frame = None;
                s.capture_active = false;
                None
            } else if s.capture_active {
                s.latest_frame.clone()
            } else {
                None
            }
        };

        // Clear `WDA_EXCLUDEFROMCAPTURE` once Freeze Behind has a clean frame
        // so screenshots work while NexusGlass stays visible.
        self.sync_affinity(hwnd_val, enabled && !(freeze_behind && frame.is_some()));

        self.kind = if !enabled {
            GlassBackendKind::Solid
        } else if frame.is_some() {
            GlassBackendKind::WindowsCapture
        } else {
            GlassBackendKind::WindowsDwmAcrylic
        };
        frame
    }

    pub(crate) fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        if let Some((hwnd_val, true)) = self.last_affinity.take() {
            set_window_display_affinity(hwnd_val, false);
        }
        let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        s.enabled = false;
        s.latest_frame = None;
        s.capture_active = false;
    }

    fn sync_affinity(&mut self, hwnd_val: isize, exclude: bool) {
        if self.last_affinity == Some((hwnd_val, exclude)) {
            return;
        }
        if let Some((prev_hwnd, true)) = self.last_affinity
            && prev_hwnd != hwnd_val
        {
            set_window_display_affinity(prev_hwnd, false);
        }
        set_window_display_affinity(hwnd_val, exclude);
        self.last_affinity = Some((hwnd_val, exclude));
    }

    fn ensure_worker_started(&mut self) {
        if self.worker.is_some() {
            return;
        }
        self.stop_flag.store(false, Ordering::Release);
        let shared = Arc::clone(&self.shared);
        let stop = Arc::clone(&self.stop_flag);
        if let Ok(handle) = thread::Builder::new()
            .name("nexus-glass-cap".to_string())
            .spawn(move || capture_loop(shared, stop))
        {
            self.worker = Some(handle);
        }
    }
}

fn set_window_display_affinity(hwnd_val: isize, exclude: bool) {
    if hwnd_val == 0 {
        return;
    }
    let hwnd = HWND(hwnd_val as *mut c_void);
    let affinity = if exclude {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: `hwnd` is a valid Win32 HWND in this process.
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = SetWindowDisplayAffinity(hwnd, affinity);
        }
    }
}

fn sleep_interruptible(stop: &AtomicBool, dur: Duration) {
    let step = Duration::from_millis(16);
    let mut remaining = dur;
    while !remaining.is_zero() && !stop.load(Ordering::Acquire) {
        let chunk = remaining.min(step);
        thread::sleep(chunk);
        remaining = remaining.saturating_sub(chunk);
    }
}

type MonitorKey = (isize, i32, i32, i32, i32);

struct MonitorDupl {
    mon_key: MonitorKey,
    mon_rect: RECT,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dup: IDXGIOutputDuplication,
    last_desktop: Option<ID3D11Texture2D>,
    last_desktop_size: (u32, u32),
    staging: Option<ID3D11Texture2D>,
    staging_size: (u32, u32),
    has_image: bool,
}

fn rect_contains(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn rect_intersection_area(a: RECT, b: RECT) -> i64 {
    let w = (a.right.min(b.right) - a.left.max(b.left)).max(0) as i64;
    let h = (a.bottom.min(b.bottom) - a.top.max(b.top)).max(0) as i64;
    w * h
}

/// Queries window client area in virtual-desktop screen coordinates `(left, top, width, height)`.
///
/// # Safety
/// `hwnd` must be a valid Win32 window handle.
unsafe fn query_client_screen_rect(hwnd: HWND) -> Option<(i32, i32, u32, u32)> {
    let mut cr = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut cr) }.is_err() {
        return None;
    }
    let mut tl = POINT { x: 0, y: 0 };
    let mut br = POINT {
        x: cr.right,
        y: cr.bottom,
    };
    if !unsafe { ClientToScreen(hwnd, &mut tl) }.as_bool()
        || !unsafe { ClientToScreen(hwnd, &mut br) }.as_bool()
    {
        return None;
    }
    let w = br.x - tl.x;
    let h = br.y - tl.y;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some((tl.x, tl.y, w as u32, h as u32))
}

unsafe fn create_dupl_for_window(win_rect: (i32, i32, u32, u32)) -> Option<MonitorDupl> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let cx = win_rect.0 + (win_rect.2 as i32) / 2;
    let cy = win_rect.1 + (win_rect.3 as i32) / 2;
    let win_box = RECT {
        left: win_rect.0,
        top: win_rect.1,
        right: win_rect.0 + win_rect.2 as i32,
        bottom: win_rect.1 + win_rect.3 as i32,
    };

    let mut chosen = None;
    let mut best_area = 0i64;
    let mut adapter_idx = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(adapter_idx) } {
        let mut output_idx = 0u32;
        while let Ok(output) = unsafe { adapter.EnumOutputs(output_idx) } {
            if let Ok(desc) = unsafe { output.GetDesc() } {
                let r = desc.DesktopCoordinates;
                let key: MonitorKey = (desc.Monitor.0 as isize, r.left, r.top, r.right, r.bottom);
                if rect_contains(r, cx, cy) {
                    chosen = Some((adapter.clone(), output, r, key));
                    break;
                }
                let area = rect_intersection_area(r, win_box);
                if area > best_area || chosen.is_none() {
                    best_area = area;
                    chosen = Some((adapter.clone(), output, r, key));
                }
            }
            output_idx += 1;
        }
        if let Some((_, _, r, _)) = chosen
            && rect_contains(r, cx, cy)
        {
            break;
        }
        adapter_idx += 1;
    }

    let (adapter1, output, mon_rect, mon_key) = chosen?;
    let adapter: IDXGIAdapter = adapter1.cast().ok()?;
    let (device, ctx) = unsafe { create_d3d11_device(&adapter) }?;

    let dup = if let Ok(out5) = output.cast::<IDXGIOutput5>()
        && let Ok(d) = unsafe { out5.DuplicateOutput1(&device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]) }
    {
        d
    } else {
        let out1: IDXGIOutput1 = output.cast().ok()?;
        unsafe { out1.DuplicateOutput(&device) }.ok()?
    };

    Some(MonitorDupl {
        mon_key,
        mon_rect,
        device,
        ctx,
        dup,
        last_desktop: None,
        last_desktop_size: (0, 0),
        staging: None,
        staging_size: (0, 0),
        has_image: false,
    })
}

unsafe fn create_d3d11_device(
    adapter: &IDXGIAdapter,
) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let mut dev = None;
    let mut ctx = None;
    if unsafe {
        D3D11CreateDevice(
            Some(adapter),
            D3D_DRIVER_TYPE_UNKNOWN,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
    }
    .is_ok()
        && let (Some(d), Some(c)) = (dev, ctx)
    {
        return Some((d, c));
    }

    let mut dev = None;
    let mut ctx = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
    }
    .ok()?;
    match (dev, ctx) {
        (Some(d), Some(c)) => Some((d, c)),
        _ => None,
    }
}

fn ensure_default_texture(
    device: &ID3D11Device,
    slot: &mut Option<ID3D11Texture2D>,
    slot_size: &mut (u32, u32),
    width: u32,
    height: u32,
) -> Option<ID3D11Texture2D> {
    if slot.is_none() || *slot_size != (width, height) {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: 0,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        if unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.is_err() {
            return None;
        }
        *slot = tex;
        *slot_size = (width, height);
    }
    slot.clone()
}

fn ensure_staging_texture(
    device: &ID3D11Device,
    slot: &mut Option<ID3D11Texture2D>,
    slot_size: &mut (u32, u32),
    width: u32,
    height: u32,
) -> Option<ID3D11Texture2D> {
    if slot.is_none() || *slot_size != (width, height) {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut tex = None;
        if unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.is_err() {
            return None;
        }
        *slot = tex;
        *slot_size = (width, height);
    }
    slot.clone()
}

fn capture_loop(shared: Arc<Mutex<CaptureShared>>, stop: Arc<AtomicBool>) {
    let mut dupl: Option<MonitorDupl> = None;
    let mut last_rect: Option<(i32, i32, u32, u32)> = None;
    let mut last_mon_key: Option<MonitorKey> = None;
    let mut has_published_frame = false;
    let mut dup_failures: u32 = 0;
    let mut revision: u64 = 0;

    while !stop.load(Ordering::Acquire) {
        let (hwnd_val, enabled, freeze_behind, is_foreground) = {
            let s = shared.lock().unwrap_or_else(|e| e.into_inner());
            (s.hwnd, s.enabled, s.freeze_behind, s.is_foreground)
        };

        if !enabled || hwnd_val == 0 {
            dupl = None;
            last_rect = None;
            last_mon_key = None;
            has_published_frame = false;
            dup_failures = 0;
            sleep_interruptible(&stop, Duration::from_millis(80));
            continue;
        }

        let hwnd = HWND(hwnd_val as *mut c_void);
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } || unsafe { IsIconic(hwnd).as_bool() } {
            sleep_interruptible(&stop, Duration::from_millis(80));
            continue;
        }

        let Some(cur_rect) = (unsafe { query_client_screen_rect(hwnd) }) else {
            sleep_interruptible(&stop, Duration::from_millis(80));
            continue;
        };

        let cx = cur_rect.0 + (cur_rect.2 as i32) / 2;
        let cy = cur_rect.1 + (cur_rect.3 as i32) / 2;
        if let Some(active) = dupl.as_ref()
            && !rect_contains(active.mon_rect, cx, cy)
        {
            dupl = None;
        }

        if dupl.is_none() {
            match unsafe { create_dupl_for_window(cur_rect) } {
                Some(created) => {
                    dupl = Some(created);
                    dup_failures = 0;
                }
                None => {
                    dup_failures = dup_failures.saturating_add(1);
                    if dup_failures >= PERSISTENT_DUP_FAIL_THRESHOLD {
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        s.capture_active = false;
                        s.latest_frame = None;
                        has_published_frame = false;
                    }
                    let backoff = if dup_failures >= PERSISTENT_DUP_FAIL_THRESHOLD {
                        Duration::from_millis(1000)
                    } else {
                        Duration::from_millis(200)
                    };
                    sleep_interruptible(&stop, backoff);
                    continue;
                }
            }
        }

        let Some(slot) = dupl.as_mut() else {
            continue;
        };

        // When Freeze Behind is enabled and we already have a clean backdrop frame,
        // hold it without recapturing (WDA_EXCLUDEFROMCAPTURE is cleared so
        // screenshots capture the glass window without feedback).
        if freeze_behind && has_published_frame {
            sleep_interruptible(&stop, Duration::from_millis(80));
            continue;
        }

        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut desktop_res: Option<IDXGIResource> = None;
        let acquire_res = unsafe {
            slot.dup
                .AcquireNextFrame(16, &mut frame_info, &mut desktop_res)
        };

        match acquire_res {
            Ok(()) => {
                let mut got_new_image = false;
                let mut unsupported_format = false;
                if (!slot.has_image || frame_info.LastPresentTime != 0)
                    && let Some(res) = desktop_res
                    && let Ok(tex) = res.cast::<ID3D11Texture2D>()
                {
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    unsafe { tex.GetDesc(&mut desc) };
                    if desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM
                        || desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
                    {
                        if let Some(dst) = ensure_default_texture(
                            &slot.device,
                            &mut slot.last_desktop,
                            &mut slot.last_desktop_size,
                            desc.Width,
                            desc.Height,
                        ) {
                            unsafe { slot.ctx.CopyResource(&dst, &tex) };
                            slot.has_image = true;
                            got_new_image = true;
                        }
                    } else {
                        unsupported_format = true;
                    }
                }
                let _ = unsafe { slot.dup.ReleaseFrame() };

                if unsupported_format {
                    dupl = None;
                    dup_failures = dup_failures.saturating_add(1);
                    if dup_failures >= PERSISTENT_DUP_FAIL_THRESHOLD {
                        let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                        s.capture_active = false;
                        s.latest_frame = None;
                        has_published_frame = false;
                    }
                    sleep_interruptible(&stop, Duration::from_millis(200));
                    continue;
                }

                if !got_new_image
                    && last_rect == Some(cur_rect)
                    && last_mon_key == Some(slot.mon_key)
                    && has_published_frame
                {
                    let nap = if is_foreground { 16 } else { 50 };
                    sleep_interruptible(&stop, Duration::from_millis(nap));
                    continue;
                }
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                if (last_rect == Some(cur_rect)
                    && last_mon_key == Some(slot.mon_key)
                    && has_published_frame)
                    || !slot.has_image
                {
                    let nap = if is_foreground { 16 } else { 50 };
                    sleep_interruptible(&stop, Duration::from_millis(nap));
                    continue;
                }
                // Window moved/resized over a static desktop: fall through to re-crop `last_desktop`.
            }
            Err(_) => {
                dupl = None;
                dup_failures = dup_failures.saturating_add(1);
                if dup_failures >= PERSISTENT_DUP_FAIL_THRESHOLD {
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    s.capture_active = false;
                    s.latest_frame = None;
                    has_published_frame = false;
                }
                sleep_interruptible(&stop, Duration::from_millis(100));
                continue;
            }
        }

        let Some(ref last_desktop) = slot.last_desktop else {
            continue;
        };
        let (tex_w, tex_h) = slot.last_desktop_size;
        if tex_w == 0 || tex_h == 0 {
            continue;
        }

        let (cur_left, cur_top, cur_w, cur_h) = cur_rect;
        let cur_right = cur_left.saturating_add(cur_w as i32);
        let cur_bottom = cur_top.saturating_add(cur_h as i32);
        let mon_left = slot.mon_rect.left;
        let mon_top = slot.mon_rect.top;
        let mon_right = slot.mon_rect.right;
        let mon_bottom = slot.mon_rect.bottom;

        let crop_left = cur_left.saturating_sub(CAPTURE_PAD_PX).max(mon_left);
        let crop_top = cur_top.saturating_sub(CAPTURE_PAD_PX).max(mon_top);
        let crop_right = cur_right.saturating_add(CAPTURE_PAD_PX).min(mon_right);
        let crop_bottom = cur_bottom.saturating_add(CAPTURE_PAD_PX).min(mon_bottom);

        let src_left = (crop_left - mon_left).clamp(0, tex_w as i32) as u32;
        let src_top = (crop_top - mon_top).clamp(0, tex_h as i32) as u32;
        let src_right = (crop_right - mon_left).clamp(0, tex_w as i32) as u32;
        let src_bottom = (crop_bottom - mon_top).clamp(0, tex_h as i32) as u32;
        if src_right <= src_left || src_bottom <= src_top {
            sleep_interruptible(&stop, Duration::from_millis(32));
            continue;
        }

        let actual_crop_left = mon_left + src_left as i32;
        let actual_crop_top = mon_top + src_top as i32;
        let crop_w = src_right - src_left;
        let crop_h = src_bottom - src_top;

        let Some(staging) = ensure_staging_texture(
            &slot.device,
            &mut slot.staging,
            &mut slot.staging_size,
            crop_w,
            crop_h,
        ) else {
            sleep_interruptible(&stop, Duration::from_millis(32));
            continue;
        };

        let src_box = D3D11_BOX {
            left: src_left,
            top: src_top,
            front: 0,
            right: src_right,
            bottom: src_bottom,
            back: 1,
        };
        unsafe {
            slot.ctx
                .CopySubresourceRegion(&staging, 0, 0, 0, 0, last_desktop, 0, Some(&src_box));
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        if unsafe {
            slot.ctx
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .is_err()
        {
            sleep_interruptible(&stop, Duration::from_millis(16));
            continue;
        }

        let row_bytes = (crop_w as usize) * 4;
        let mut bgra = vec![0u8; row_bytes * (crop_h as usize)];
        let pitch = mapped.RowPitch as usize;
        let src_ptr = mapped.pData.cast::<u8>();
        if !src_ptr.is_null() && pitch >= row_bytes {
            // SAFETY: `mapped.pData` points to `crop_h` rows of stride `pitch >= row_bytes`.
            unsafe {
                for y in 0..(crop_h as usize) {
                    std::ptr::copy_nonoverlapping(
                        src_ptr.add(y * pitch),
                        bgra.as_mut_ptr().add(y * row_bytes),
                        row_bytes,
                    );
                }
            }
        }
        unsafe { slot.ctx.Unmap(&staging, 0) };

        let uv_rect = [
            (cur_left - actual_crop_left) as f32 / crop_w as f32,
            (cur_top - actual_crop_top) as f32 / crop_h as f32,
            cur_w as f32 / crop_w as f32,
            cur_h as f32 / crop_h as f32,
        ];

        revision = revision.wrapping_add(1);
        let frame = Arc::new(BackdropFrame {
            width: crop_w,
            height: crop_h,
            uv_rect,
            revision,
            bgra,
        });

        {
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            if s.enabled {
                s.latest_frame = Some(frame);
                s.capture_active = true;
            }
        }

        last_rect = Some(cur_rect);
        last_mon_key = Some(slot.mon_key);
        has_published_frame = true;
        dup_failures = 0;

        if !is_foreground {
            sleep_interruptible(&stop, Duration::from_millis(33));
        }
    }
}

const REDUCED_TRANSPARENCY_CACHE_TTL: Duration = Duration::from_secs(1);

static REDUCED_TRANSPARENCY_CACHE: OnceLock<Mutex<Option<(Instant, bool)>>> = OnceLock::new();

fn encode_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn query_enable_transparency_registry() -> Option<u32> {
    let subkey = encode_wide_nul(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value_name = encode_wide_nul("EnableTransparency");
    let mut data: u32 = 0;
    let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: `subkey` and `value_name` are NUL-terminated UTF-16 buffers, `data` is a
    // stack-allocated `u32` whose byte size is passed in `data_len`, and `RegGetValueW`
    // queries `HKEY_CURRENT_USER` without opening a handle that needs closing.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast(),
            &raw mut data_len,
        )
    };
    if status == ERROR_SUCCESS && data_len as usize == std::mem::size_of::<u32>() {
        Some(data)
    } else {
        None
    }
}

pub(crate) fn os_prefers_reduced_transparency() -> bool {
    let now = Instant::now();
    let cache = REDUCED_TRANSPARENCY_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((checked_at, cached)) = *guard
            && now.saturating_duration_since(checked_at) < REDUCED_TRANSPARENCY_CACHE_TTL
        {
            return cached;
        }
    }
    // `EnableTransparency == 0` indicates Windows Transparency Effects are disabled.
    // Fail open to `false` if the registry value is absent or unreadable.
    let reduced = matches!(query_enable_transparency_registry(), Some(0));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some((now, reduced));
    reduced
}
