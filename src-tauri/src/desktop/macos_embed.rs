use tauri::{AppHandle, WebviewWindow};

use crate::models::MonitorInfo;

/// Converts CoreGraphics global top-left coordinates `(x, y, width, height)`
/// into Cocoa/AppKit bottom-left coordinates `(x, y, width, height)` using the
/// primary display's logical height.
pub fn cg_rect_to_ns_rect(rect: (i32, i32, i32, i32), primary_height: f64) -> (f64, f64, f64, f64) {
    let w = rect.2.max(1) as f64;
    let h = rect.3.max(1) as f64;
    let x = rect.0 as f64;
    let y = primary_height - (rect.1 as f64 + h);
    (x, y, w, h)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::logger;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, Encode, Encoding};
    use std::ffi::c_void;
    use std::os::raw::c_int;
    use std::sync::{mpsc, Mutex};

    const K_CG_DESKTOP_WINDOW_LEVEL_KEY: i32 = 2;

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    unsafe impl Encode for CGPoint {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    unsafe impl Encode for CGSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    unsafe impl Encode for CGRect {
        const ENCODING: Encoding =
            Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGGetActiveDisplayList(
            max_displays: u32,
            active_displays: *mut u32,
            display_count: *mut u32,
        ) -> i32;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGDisplayCopyDisplayMode(display: u32) -> *const c_void;
        fn CGDisplayModeGetPixelWidth(mode: *const c_void) -> usize;
        fn CGDisplayModeGetWidth(mode: *const c_void) -> usize;
        fn CGDisplayModeRelease(mode: *const c_void);
        fn CGDisplayIsBuiltin(display: u32) -> u32;
        fn CGWindowLevelForKey(key: i32) -> i32;
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}

    #[link(name = "Foundation", kind = "framework")]
    extern "C" {}

    extern "C" {
        fn pthread_main_np() -> c_int;
    }

    static RENDER_ACTIVITY: Mutex<usize> = Mutex::new(0);
    const NS_ACTIVITY_USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP: u64 = 0x00FF_FFFF;
    const NS_ACTIVITY_LATENCY_CRITICAL: u64 = 0xFF00_0000_0000;

    pub fn set_render_activity_active(active: bool) {
        let Ok(mut guard) = RENDER_ACTIVITY.lock() else {
            return;
        };
        if active && *guard == 0 {
            autoreleasepool(|_| unsafe {
                let Some(proc_cls) = AnyClass::get(c"NSProcessInfo") else {
                    return;
                };
                let Some(str_cls) = AnyClass::get(c"NSString") else {
                    return;
                };
                let info: Option<Retained<AnyObject>> = msg_send![proc_cls, processInfo];
                let Some(info_ref) = info else {
                    return;
                };
                let reason: Option<Retained<AnyObject>> = msg_send![
                    str_cls,
                    stringWithUTF8String: c"Papyrus live wallpaper rendering".as_ptr()
                ];
                let Some(reason_ref) = reason else {
                    return;
                };
                let opts =
                    NS_ACTIVITY_USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP | NS_ACTIVITY_LATENCY_CRITICAL;
                let token: Option<Retained<AnyObject>> = msg_send![
                    &*info_ref,
                    beginActivityWithOptions: opts,
                    reason: &*reason_ref
                ];
                if let Some(tok) = token {
                    *guard = Retained::into_raw(tok) as usize;
                    logger::log("Acquired macOS App Nap latency-critical render activity");
                }
            });
        } else if !active && *guard != 0 {
            let raw = *guard as *mut AnyObject;
            *guard = 0;
            autoreleasepool(|_| unsafe {
                if let Some(tok) = Retained::from_raw(raw) {
                    if let Some(proc_cls) = AnyClass::get(c"NSProcessInfo") {
                        let info: Option<Retained<AnyObject>> = msg_send![proc_cls, processInfo];
                        if let Some(info_ref) = info {
                            let _: () = msg_send![&*info_ref, endActivity: &*tok];
                        }
                    }
                    drop(tok);
                    logger::log("Released macOS App Nap render activity");
                }
            });
        }
    }

    fn run_on_main_sync<F, R>(app: &AppHandle, f: F) -> Result<R, String>
    where
        F: FnOnce() -> Result<R, String> + Send + 'static,
        R: Send + 'static,
    {
        if unsafe { pthread_main_np() != 0 } {
            return f();
        }
        let (tx, rx) = mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| format!("Failed dispatching to macOS main thread: {e}"))?;
        rx.recv()
            .map_err(|e| format!("Failed receiving macOS main thread result: {e}"))?
    }

    pub fn enumerate_monitors() -> Vec<MonitorInfo> {
        let mut display_ids = [0u32; 32];
        let mut count = 0u32;
        let status = unsafe {
            CGGetActiveDisplayList(
                display_ids.len() as u32,
                display_ids.as_mut_ptr(),
                &mut count,
            )
        };

        let mut list = Vec::new();
        if status == 0 && count > 0 {
            let main_id = unsafe { CGMainDisplayID() };
            let total = (count as usize).min(display_ids.len());
            let mut ext_index = 0usize;

            for &did in &display_ids[..total] {
                let bounds = unsafe { CGDisplayBounds(did) };
                let scale_factor = unsafe {
                    let mode = CGDisplayCopyDisplayMode(did);
                    if mode.is_null() {
                        1.0
                    } else {
                        let px_w = CGDisplayModeGetPixelWidth(mode) as f64;
                        let pt_w = CGDisplayModeGetWidth(mode) as f64;
                        CGDisplayModeRelease(mode);
                        if pt_w > 0.0 && px_w > 0.0 {
                            px_w / pt_w
                        } else {
                            1.0
                        }
                    }
                };

                let is_builtin = unsafe { CGDisplayIsBuiltin(did) != 0 };
                let name = if is_builtin {
                    "Built-in Display".to_string()
                } else {
                    ext_index += 1;
                    format!("External Display {ext_index}")
                };

                list.push(MonitorInfo {
                    id: format!("display_{did}"),
                    name,
                    is_primary: did == main_id,
                    x: bounds.origin.x.round() as i32,
                    y: bounds.origin.y.round() as i32,
                    width: (bounds.size.width.round() as i32).max(1),
                    height: (bounds.size.height.round() as i32).max(1),
                    scale_factor,
                });
            }
        }

        if list.is_empty() {
            list.push(MonitorInfo {
                id: "primary".into(),
                name: "Primary Display".into(),
                is_primary: true,
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
            });
        }

        list.sort_by(|a, b| b.is_primary.cmp(&a.is_primary).then(a.x.cmp(&b.x)));
        list
    }

    pub fn attach_window(
        app: &AppHandle,
        win: &WebviewWindow,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), String> {
        let primary_h = unsafe {
            let h = CGDisplayBounds(CGMainDisplayID()).size.height;
            if h > 0.0 {
                h
            } else {
                1080.0
            }
        };
        let (nx, ny, nw, nh) = cg_rect_to_ns_rect(rect, primary_h);
        let frame = CGRect {
            origin: CGPoint { x: nx, y: ny },
            size: CGSize {
                width: nw,
                height: nh,
            },
        };
        let level = unsafe { CGWindowLevelForKey(K_CG_DESKTOP_WINDOW_LEVEL_KEY) as isize };
        // NSWindowCollectionBehavior: CanJoinAllSpaces (1<<0) | Stationary (1<<4) | IgnoresCycle (1<<6)
        let behavior: usize = (1usize << 0) | (1usize << 4) | (1usize << 6);

        let win_c = win.clone();
        let label = win.label().to_string();
        run_on_main_sync(app, move || {
            let ptr = win_c
                .ns_window()
                .map_err(|e| format!("Failed retrieving NSWindow handle: {e}"))?;
            if ptr.is_null() {
                return Err("NSWindow pointer is null".to_string());
            }
            unsafe {
                let ns_win: &AnyObject = &*(ptr as *const AnyObject);
                let _: () = msg_send![ns_win, setLevel: level];
                let _: () = msg_send![ns_win, setCollectionBehavior: behavior];
                let _: () = msg_send![ns_win, setIgnoresMouseEvents: true];
                let _: () = msg_send![ns_win, setHasShadow: false];
                let _: () = msg_send![ns_win, setMovable: false];
                let _: () = msg_send![ns_win, setHidesOnDeactivate: false];
                let _: () = msg_send![ns_win, setFrame: frame, display: true];
                let _: () = msg_send![ns_win, orderFrontRegardless];
            }
            logger::log(&format!(
                "Attached macOS wallpaper window '{label}' at level={level} ns_frame=({nx}, {ny}, {nw}, {nh})"
            ));
            Ok(())
        })
    }

    pub fn reposition_window(
        app: &AppHandle,
        win: &WebviewWindow,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), String> {
        attach_window(app, win, rect)
    }

    pub fn detach_window(app: &AppHandle, win: &WebviewWindow) {
        let win_c = win.clone();
        let _ = run_on_main_sync(app, move || {
            if let Ok(ptr) = win_c.ns_window() {
                if !ptr.is_null() {
                    unsafe {
                        let ns_win: &AnyObject = &*(ptr as *const AnyObject);
                        let _: () = msg_send![ns_win, orderOut: Option::<&AnyObject>::None];
                    }
                }
            }
            Ok(())
        });
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    #[cfg(target_os = "macos")]
    {
        mac::enumerate_monitors()
    }
    #[cfg(not(target_os = "macos"))]
    {
        vec![MonitorInfo {
            id: "primary".into(),
            name: "Primary Display".into(),
            is_primary: true,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale_factor: 1.0,
        }]
    }
}

pub fn attach_window(
    app: &AppHandle,
    win: &WebviewWindow,
    rect: (i32, i32, i32, i32),
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::attach_window(app, win, rect)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, win, rect);
        Ok(())
    }
}

pub fn reposition_window(
    app: &AppHandle,
    win: &WebviewWindow,
    rect: (i32, i32, i32, i32),
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::reposition_window(app, win, rect)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, win, rect);
        Ok(())
    }
}

pub fn detach_window(app: &AppHandle, win: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        mac::detach_window(app, win);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, win);
    }
}

pub fn set_render_activity_active(active: bool) {
    #[cfg(target_os = "macos")]
    {
        mac::set_render_activity_active(active);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_cg_global_rects_to_appkit_coordinates() {
        // Primary display (0, 0, 1440, 900) with primary_height = 900 -> (0, 0, 1440, 900)
        assert_eq!(
            cg_rect_to_ns_rect((0, 0, 1440, 900), 900.0),
            (0.0, 0.0, 1440.0, 900.0)
        );

        // Side-by-side external display to the right of primary: (1440, 0, 2560, 1440)
        // Bottom edge is at CG y=1440 -> AppKit y = 900 - 1440 = -540
        assert_eq!(
            cg_rect_to_ns_rect((1440, 0, 2560, 1440), 900.0),
            (1440.0, -540.0, 2560.0, 1440.0)
        );

        // Stacked external display directly above primary: (0, -1080, 1920, 1080)
        // Bottom edge is at CG y=0 -> AppKit y = 900 - 0 = 900
        assert_eq!(
            cg_rect_to_ns_rect((0, -1080, 1920, 1080), 900.0),
            (0.0, 900.0, 1920.0, 1080.0)
        );

        // Spanned rect across primary (1440x900) + right monitor (1920x1080): (0, 0, 3360, 1080)
        assert_eq!(
            cg_rect_to_ns_rect((0, 0, 3360, 1080), 900.0),
            (0.0, -180.0, 3360.0, 1080.0)
        );
    }
}
