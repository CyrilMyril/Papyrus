use std::collections::HashSet;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

use crate::desktop::WallpaperManager;
use crate::logger;
use crate::models::MonitorInfo;
use crate::state::AppState;

#[derive(Debug, Default)]
struct PowerGuardSnapshot {
    on_battery: bool,
    locked_or_screensaver: bool,
    covered_monitors: HashSet<String>,
    global_cover_reason: Option<String>,
    cover_reason: Option<String>,
    #[cfg(windows)]
    primary_maximized: bool,
    #[cfg(windows)]
    secondary_maximized: bool,
}

/// Evaluates whether any zoomed (maximized) window covers the primary or any secondary monitor.
pub fn evaluate_maximized_monitors(
    windows: &[((i32, i32, i32, i32), bool)],
    monitors: &[MonitorInfo],
) -> (bool, bool) {
    let mut primary_max = false;
    let mut secondary_max = false;
    for (rect, is_zoomed) in windows {
        if !*is_zoomed {
            continue;
        }
        for m in monitors {
            let (covers_full, overlaps_mostly) = window_covers_monitor(*rect, m);
            if covers_full || overlaps_mostly {
                if m.is_primary {
                    primary_max = true;
                } else {
                    secondary_max = true;
                }
            }
        }
    }
    (primary_max, secondary_max)
}

/// Checks whether a window rect `(left, top, right, bottom)` covers a monitor fullscreen
/// or overlaps at least 85% of the monitor's area.
pub fn window_covers_monitor(win_rc: (i32, i32, i32, i32), m: &MonitorInfo) -> (bool, bool) {
    let (l, t, r, b) = win_rc;
    let covers_full =
        l <= m.x + 1 && t <= m.y + 1 && r >= m.x + m.width - 1 && b >= m.y + m.height - 1;
    let overlaps_mostly = {
        let ix1 = l.max(m.x);
        let iy1 = t.max(m.y);
        let ix2 = r.min(m.x + m.width);
        let iy2 = b.min(m.y + m.height);
        let area = ((ix2 - ix1).max(0) as i64) * ((iy2 - iy1).max(0) as i64);
        let mon_area = (m.width as i64) * (m.height as i64);
        mon_area > 0 && (area * 100 / mon_area) >= 85
    };
    (covers_full, overlaps_mostly)
}

/// Computes the exact union area (in square pixels/points) and combined bounding box
/// `(min_l, min_t, max_r, max_b)` of `(left, top, right, bottom)` window rectangles clipped
/// to monitor `m`. Ignores tiny clipped slivers (< 40px wide or tall) so cross-monitor
/// overhang or helper overlays cannot spoof edge coverage.
pub fn clipped_union_coverage(
    rects: &[(i32, i32, i32, i32)],
    m: &MonitorInfo,
) -> (i64, Option<(i32, i32, i32, i32)>) {
    let mx1 = m.x;
    let my1 = m.y;
    let mx2 = m.x + m.width;
    let my2 = m.y + m.height;

    let mut clipped: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut min_l = i32::MAX;
    let mut min_t = i32::MAX;
    let mut max_r = i32::MIN;
    let mut max_b = i32::MIN;

    for &(l, t, r, b) in rects {
        let x1 = l.max(mx1);
        let y1 = t.max(my1);
        let x2 = r.min(mx2);
        let y2 = b.min(my2);
        if x2 - x1 < 40 || y2 - y1 < 40 {
            continue;
        }
        min_l = min_l.min(x1);
        min_t = min_t.min(y1);
        max_r = max_r.max(x2);
        max_b = max_b.max(y2);
        clipped.push((x1, y1, x2, y2));
    }

    if clipped.is_empty() {
        return (0, None);
    }

    let mut xs: Vec<i32> = Vec::with_capacity(clipped.len() * 2);
    for &(x1, _, x2, _) in &clipped {
        xs.push(x1);
        xs.push(x2);
    }
    xs.sort_unstable();
    xs.dedup();

    let mut union_area: i64 = 0;
    let mut ys: Vec<(i32, i32)> = Vec::with_capacity(clipped.len());

    for seg in xs.windows(2) {
        let sx1 = seg[0];
        let sx2 = seg[1];
        let dx = (sx2 - sx1) as i64;
        if dx <= 0 {
            continue;
        }

        ys.clear();
        for &(x1, y1, x2, y2) in &clipped {
            if x1 <= sx1 && x2 >= sx2 {
                ys.push((y1, y2));
            }
        }
        if ys.is_empty() {
            continue;
        }
        ys.sort_unstable();

        let mut covered_y: i64 = 0;
        let (mut cur_s, mut cur_e) = ys[0];
        for &(s, e) in &ys[1..] {
            if s <= cur_e {
                cur_e = cur_e.max(e);
            } else {
                covered_y += (cur_e - cur_s) as i64;
                cur_s = s;
                cur_e = e;
            }
        }
        covered_y += (cur_e - cur_s) as i64;
        union_area += dx * covered_y;
    }

    (union_area, Some((min_l, min_t, max_r, max_b)))
}

/// Evaluates all visible top-level windows against the current monitor list.
/// Returns `(covered_monitors, global_cover_reason, cover_reason_label)`.
pub fn evaluate_monitor_coverage(
    windows: &[((i32, i32, i32, i32), bool)],
    monitors: &[MonitorInfo],
    pause_on_fullscreen: bool,
    pause_on_maximized: bool,
    pause_per_monitor: bool,
) -> (HashSet<String>, Option<String>, Option<String>) {
    let mut covered_monitors = HashSet::new();
    let mut any_fullscreen = false;
    let mut any_maximized = false;
    let rects: Vec<(i32, i32, i32, i32)> = windows.iter().map(|(rc, _)| *rc).collect();

    for m in monitors {
        let mut single_full = false;
        let mut single_max = false;
        for (rect, is_zoomed) in windows {
            let (covers_full, overlaps_mostly) = window_covers_monitor(*rect, m);
            if covers_full {
                single_full = true;
            }
            if *is_zoomed && overlaps_mostly {
                single_max = true;
            }
        }

        let (union_area, bounds) = clipped_union_coverage(&rects, m);
        let mon_area = (m.width.max(1) as i64) * (m.height.max(1) as i64);
        let union_pct = (union_area * 100) / mon_area;
        let combined_full = bounds.is_some_and(|(ul, ut, ur, ub)| {
            ul <= m.x + 4
                && ut <= m.y + 4
                && ur >= m.x + m.width - 4
                && ub >= m.y + m.height - 4
                && union_pct >= 90
        });
        let combined_max = union_pct >= 85;

        let trig_full = pause_on_fullscreen && (single_full || combined_full);
        let trig_max = pause_on_maximized && (single_max || combined_max);

        if trig_full || trig_max {
            if trig_full {
                any_fullscreen = true;
            } else {
                any_maximized = true;
            }
            covered_monitors.insert(m.id.clone());
        }
    }

    let cover_reason_label = if any_fullscreen {
        Some("Fullscreen app active".to_string())
    } else if any_maximized {
        Some("Maximized window active".to_string())
    } else {
        None
    };

    if !pause_per_monitor && !covered_monitors.is_empty() {
        covered_monitors.clear();
        return (
            covered_monitors,
            cover_reason_label.clone(),
            cover_reason_label,
        );
    }

    (covered_monitors, None, cover_reason_label)
}

/// Classifies whether a macOS window rect `(x, y, width, height)` covers a monitor
/// as fullscreen or mostly overlapping (e.g., zoomed/maximized).
pub fn classify_macos_window_coverage(
    win_rect: (i32, i32, i32, i32),
    m: &MonitorInfo,
) -> (bool, bool) {
    let wx1 = win_rect.0;
    let wy1 = win_rect.1;
    let wx2 = win_rect.0 + win_rect.2.max(0);
    let wy2 = win_rect.1 + win_rect.3.max(0);

    let ix1 = wx1.max(m.x);
    let iy1 = wy1.max(m.y);
    let ix2 = wx2.min(m.x + m.width);
    let iy2 = wy2.min(m.y + m.height);

    let area = ((ix2 - ix1).max(0) as i64) * ((iy2 - iy1).max(0) as i64);
    let mon_area = (m.width.max(1) as i64) * (m.height.max(1) as i64);
    let overlap_pct = (area * 100) / mon_area;

    let covers_full = wx1 <= m.x + 4
        && wx2 >= m.x + m.width - 4
        && wy1 <= m.y + 44
        && wy2 >= m.y + m.height - 4
        && overlap_pct >= 93;
    let overlaps_mostly = overlap_pct >= 80;
    (covers_full, overlaps_mostly)
}

/// Evaluates all visible macOS top-level windows `(x, y, width, height)` against the monitor list.
/// Returns `(covered_monitors, global_cover_reason, cover_reason_label)`.
pub fn evaluate_macos_monitor_coverage(
    windows: &[(i32, i32, i32, i32)],
    monitors: &[MonitorInfo],
    pause_on_fullscreen: bool,
    pause_on_maximized: bool,
    pause_per_monitor: bool,
) -> (HashSet<String>, Option<String>, Option<String>) {
    let mut covered_monitors = HashSet::new();
    let mut any_fullscreen = false;
    let mut any_maximized = false;
    let rects: Vec<(i32, i32, i32, i32)> = windows
        .iter()
        .map(|&(x, y, w, h)| (x, y, x + w.max(0), y + h.max(0)))
        .collect();

    for m in monitors {
        let mut single_full = false;
        let mut single_max = false;
        for win_rect in windows {
            let (covers_full, overlaps_mostly) = classify_macos_window_coverage(*win_rect, m);
            if covers_full {
                single_full = true;
            }
            if overlaps_mostly {
                single_max = true;
            }
        }

        let (union_area, bounds) = clipped_union_coverage(&rects, m);
        let mon_area = (m.width.max(1) as i64) * (m.height.max(1) as i64);
        let union_pct = (union_area * 100) / mon_area;
        let combined_full = bounds.is_some_and(|(ul, ut, ur, ub)| {
            ul <= m.x + 4
                && ur >= m.x + m.width - 4
                && ut <= m.y + 44
                && ub >= m.y + m.height - 4
                && union_pct >= 90
        });
        let combined_max = union_pct >= 80;

        let trig_full = pause_on_fullscreen && (single_full || combined_full);
        let trig_max = pause_on_maximized && (single_max || combined_max);

        if trig_full || trig_max {
            if trig_full {
                any_fullscreen = true;
            } else {
                any_maximized = true;
            }
            covered_monitors.insert(m.id.clone());
        }
    }

    let cover_reason_label = if any_fullscreen {
        Some("Fullscreen app active".to_string())
    } else if any_maximized {
        Some("Maximized window active".to_string())
    } else {
        None
    };

    if !pause_per_monitor && !covered_monitors.is_empty() {
        covered_monitors.clear();
        return (
            covered_monitors,
            cover_reason_label.clone(),
            cover_reason_label,
        );
    }

    (covered_monitors, None, cover_reason_label)
}

#[cfg(windows)]
fn collect_top_level_windows(skip_own_pid: bool) -> Vec<((i32, i32, i32, i32), bool)> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetLayeredWindowAttributes, GetWindowLongPtrW,
        GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE,
        LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    struct EnumWindowsCoverageState {
        own_pid: u32,
        skip_own_pid: bool,
        windows: Vec<((i32, i32, i32, i32), bool)>,
    }

    fn w_str(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn enum_windows_coverage_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut EnumWindowsCoverageState);

        let mut cls_buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut cls_buf);
        let cls = if len > 0 {
            String::from_utf16_lossy(&cls_buf[..len as usize])
        } else {
            String::new()
        };

        // Stop at the desktop host in Z-order so windows behind the desktop (e.g. Win + D) are ignored.
        if cls == "Progman" {
            return false.into();
        }
        if cls == "WorkerW" {
            let defview_cls = w_str("SHELLDLL_DefView");
            if let Ok(def_view) = FindWindowExW(
                hwnd,
                HWND::default(),
                PCWSTR(defview_cls.as_ptr()),
                PCWSTR::null(),
            ) {
                if !def_view.0.is_null() {
                    return false.into();
                }
            }
            return true.into();
        }

        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return true.into();
        }

        if st.skip_own_pid {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == st.own_pid {
                return true.into();
            }
        }

        let is_shell = matches!(
            cls.as_str(),
            "SHELLDLL_DefView"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "EdgeUiInputTopWndClass"
                | "Shell_InputSwitchTopLevelWindow"
                | "TaskListThumbnailWnd"
                | "NotifyIconOverflowWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "XamlExplorerHostIslandWindow"
                | "MultitaskingViewFrame"
                | "ForegroundStaging"
                | "DummyDWMListenerWindow"
                | "MSCTFIME UI"
                | "IME"
        );
        if is_shell {
            return true.into();
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0)) != 0 {
            return true.into();
        }
        if (ex_style & WS_EX_LAYERED.0) != 0 {
            let mut alpha = 255u8;
            let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags)).is_ok()
                && (flags.0 & LWA_ALPHA.0) != 0
                && alpha == 0
            {
                return true.into();
            }
        }

        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return true.into();
        }

        let mut rc = RECT::default();
        let mut ext_rc = RECT::default();
        let got_rect = if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rc as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            && ext_rc.right > ext_rc.left
            && ext_rc.bottom > ext_rc.top
        {
            rc = ext_rc;
            true
        } else {
            GetWindowRect(hwnd, &mut rc).is_ok()
        };

        if got_rect {
            let is_zoomed = IsZoomed(hwnd).as_bool();
            st.windows
                .push(((rc.left, rc.top, rc.right, rc.bottom), is_zoomed));
        }

        true.into()
    }

    let mut enum_state = EnumWindowsCoverageState {
        own_pid: std::process::id(),
        skip_own_pid,
        windows: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_coverage_cb),
            LPARAM(&mut enum_state as *mut EnumWindowsCoverageState as isize),
        );
    }
    enum_state.windows
}

pub fn detect_maximized_monitors(monitors: &[MonitorInfo]) -> (bool, bool) {
    #[cfg(windows)]
    {
        let windows = collect_top_level_windows(false);
        evaluate_maximized_monitors(&windows, monitors)
    }
    #[cfg(not(windows))]
    {
        let _ = monitors;
        (false, false)
    }
}

#[cfg(windows)]
fn inspect_environment(
    monitors: &[MonitorInfo],
    pause_on_fullscreen: bool,
    pause_on_maximized: bool,
    pause_on_lock: bool,
    pause_per_monitor: bool,
    check_taskbar_maximized: bool,
) -> PowerGuardSnapshot {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HANDLE};
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_ACCESS_FLAGS, UOI_NAME,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, SystemParametersInfoW, SPI_GETSCREENSAVERRUNNING,
    };

    let mut snap = PowerGuardSnapshot::default();

    unsafe {
        let mut pwr = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut pwr).is_ok() {
            // ACLineStatus == 0 means strictly running on battery (255 = unknown, 1 = AC)
            snap.on_battery = pwr.ACLineStatus == 0;
        }

        if pause_on_lock {
            let mut ss_running = 0i32;
            let _ = SystemParametersInfoW(
                SPI_GETSCREENSAVERRUNNING,
                0,
                Some(&mut ss_running as *mut i32 as *mut c_void),
                Default::default(),
            );
            let desktop_locked = match OpenInputDesktop(
                Default::default(),
                false,
                DESKTOP_ACCESS_FLAGS(0x0001),
            ) {
                Ok(h) => {
                    let mut name_buf = [0u16; 128];
                    let mut needed = 0u32;
                    let is_locked = if GetUserObjectInformationW(
                        HANDLE(h.0),
                        UOI_NAME,
                        Some(name_buf.as_mut_ptr() as *mut c_void),
                        (name_buf.len() * std::mem::size_of::<u16>()) as u32,
                        Some(&mut needed),
                    )
                    .is_ok()
                    {
                        let len = name_buf
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(name_buf.len());
                        let name = String::from_utf16_lossy(&name_buf[..len]);
                        !name.eq_ignore_ascii_case("Default")
                    } else {
                        false
                    };
                    let _ = CloseDesktop(h);
                    is_locked
                }
                Err(_) => {
                    let err = GetLastError();
                    if err == ERROR_ACCESS_DENIED {
                        GetForegroundWindow().0.is_null()
                    } else {
                        true
                    }
                }
            };
            snap.locked_or_screensaver = ss_running != 0 || desktop_locked;
        }
    }

    if pause_on_fullscreen || pause_on_maximized {
        let windows = collect_top_level_windows(true);
        let (covered, global_reason, cover_reason) = evaluate_monitor_coverage(
            &windows,
            monitors,
            pause_on_fullscreen,
            pause_on_maximized,
            pause_per_monitor,
        );
        snap.covered_monitors = covered;
        snap.global_cover_reason = global_reason;
        snap.cover_reason = cover_reason;
    }

    if check_taskbar_maximized {
        // Include all normal top-level windows (including Papyrus main window) so maximizing any app adapts the taskbar
        let all_windows = collect_top_level_windows(false);
        let (p_max, s_max) = evaluate_maximized_monitors(&all_windows, monitors);
        snap.primary_maximized = p_max;
        snap.secondary_maximized = s_max;
    }

    snap
}

#[cfg(target_os = "macos")]
mod mac_power {
    use super::*;
    use std::ffi::{c_void, CStr};
    use std::os::raw::c_char;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CF_NUMBER_SINT64_TYPE: isize = 4;
    const K_CF_NUMBER_FLOAT64_TYPE: isize = 6;
    const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_AND_EXCLUDE_DESKTOP: u32 = (1 << 0) | (1 << 4);

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    struct CfOwned(*const c_void);
    impl Drop for CfOwned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn cf_str(s: &CStr) -> CfOwned {
        CfOwned(unsafe {
            CFStringCreateWithCString(std::ptr::null(), s.as_ptr(), K_CF_STRING_ENCODING_UTF8)
        })
    }

    fn cf_string_to_string(ptr: *const c_void) -> Option<String> {
        if ptr.is_null() || unsafe { CFGetTypeID(ptr) != CFStringGetTypeID() } {
            return None;
        }
        let mut buf = [0i8; 256];
        let ok = unsafe {
            CFStringGetCString(
                ptr,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if !ok {
            return None;
        }
        let cstr = unsafe { CStr::from_ptr(buf.as_ptr()) };
        Some(cstr.to_string_lossy().into_owned())
    }

    fn cf_bool_or_nonzero(ptr: *const c_void) -> bool {
        if ptr.is_null() {
            return false;
        }
        unsafe {
            let tid = CFGetTypeID(ptr);
            if tid == CFBooleanGetTypeID() {
                return CFBooleanGetValue(ptr);
            }
            if tid == CFNumberGetTypeID() {
                let mut val: i64 = 0;
                if CFNumberGetValue(
                    ptr,
                    K_CF_NUMBER_SINT64_TYPE,
                    &mut val as *mut i64 as *mut c_void,
                ) {
                    return val != 0;
                }
            }
        }
        false
    }

    fn cf_number_i64(ptr: *const c_void) -> Option<i64> {
        if ptr.is_null() || unsafe { CFGetTypeID(ptr) != CFNumberGetTypeID() } {
            return None;
        }
        let mut val: i64 = 0;
        let ok = unsafe {
            CFNumberGetValue(
                ptr,
                K_CF_NUMBER_SINT64_TYPE,
                &mut val as *mut i64 as *mut c_void,
            )
        };
        ok.then_some(val)
    }

    fn cf_number_f64(ptr: *const c_void) -> Option<f64> {
        if ptr.is_null() || unsafe { CFGetTypeID(ptr) != CFNumberGetTypeID() } {
            return None;
        }
        let mut val: f64 = 0.0;
        let ok = unsafe {
            CFNumberGetValue(
                ptr,
                K_CF_NUMBER_FLOAT64_TYPE,
                &mut val as *mut f64 as *mut c_void,
            )
        };
        ok.then_some(val)
    }

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGSessionCopyCurrentDictionary() -> *const c_void;
        fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
        fn CGRectMakeWithDictionaryRepresentation(dict: *const c_void, rect: *mut CGRect) -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFBooleanGetValue(boolean: *const c_void) -> bool;
        fn CFStringGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFArrayGetCount(the_array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
        fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> bool;
        fn CFNumberGetValue(
            number: *const c_void,
            the_type: isize,
            value_ptr: *mut c_void,
        ) -> bool;
    }

    pub fn inspect_environment(
        monitors: &[MonitorInfo],
        pause_on_fullscreen: bool,
        pause_on_maximized: bool,
        pause_on_lock: bool,
        pause_per_monitor: bool,
    ) -> PowerGuardSnapshot {
        let mut snap = PowerGuardSnapshot::default();

        // Battery state via IOKit (IOPSGetProvidingPowerSourceType follows Get rule: do NOT release it)
        let pwr_info = CfOwned(unsafe { IOPSCopyPowerSourcesInfo() });
        if !pwr_info.0.is_null() {
            let source_type_ptr = unsafe { IOPSGetProvidingPowerSourceType(pwr_info.0) };
            if let Some(source_type) = cf_string_to_string(source_type_ptr) {
                snap.on_battery = source_type == "Battery Power";
            }
        }

        // Screen lock / screensaver detection
        if pause_on_lock {
            let session_dict = CfOwned(unsafe { CGSessionCopyCurrentDictionary() });
            if !session_dict.0.is_null() {
                let k_locked = cf_str(c"CGSSessionScreenIsLocked");
                let k_ss = cf_str(c"CGSSessionScreenSaverIsRunning");
                let locked =
                    cf_bool_or_nonzero(unsafe { CFDictionaryGetValue(session_dict.0, k_locked.0) });
                let ss =
                    cf_bool_or_nonzero(unsafe { CFDictionaryGetValue(session_dict.0, k_ss.0) });
                snap.locked_or_screensaver = locked || ss;
            }
        }

        // On-screen window inspection for screensaver or fullscreen/maximized coverage
        if pause_on_lock || pause_on_fullscreen || pause_on_maximized {
            let mut candidate_rects = Vec::new();
            let list = CfOwned(unsafe {
                CGWindowListCopyWindowInfo(K_CG_WINDOW_LIST_OPTION_ON_SCREEN_AND_EXCLUDE_DESKTOP, 0)
            });
            if !list.0.is_null() {
                let k_layer = cf_str(c"kCGWindowLayer");
                let k_alpha = cf_str(c"kCGWindowAlpha");
                let k_owner_pid = cf_str(c"kCGWindowOwnerPID");
                let k_owner_name = cf_str(c"kCGWindowOwnerName");
                let k_bounds = cf_str(c"kCGWindowBounds");

                let own_pid = std::process::id() as i64;
                let count = unsafe { CFArrayGetCount(list.0) };

                for idx in 0..count {
                    let dict = unsafe { CFArrayGetValueAtIndex(list.0, idx) };
                    if dict.is_null() {
                        continue;
                    }
                    let owner =
                        cf_string_to_string(unsafe { CFDictionaryGetValue(dict, k_owner_name.0) })
                            .unwrap_or_default();

                    if pause_on_lock && owner == "ScreenSaverEngine" {
                        snap.locked_or_screensaver = true;
                        continue;
                    }

                    if !(pause_on_fullscreen || pause_on_maximized) {
                        continue;
                    }

                    let layer =
                        cf_number_i64(unsafe { CFDictionaryGetValue(dict, k_layer.0) }).unwrap_or(0);
                    if layer != 0 {
                        continue;
                    }
                    let alpha = cf_number_f64(unsafe { CFDictionaryGetValue(dict, k_alpha.0) })
                        .unwrap_or(1.0);
                    if alpha <= 0.0 {
                        continue;
                    }
                    let pid = cf_number_i64(unsafe { CFDictionaryGetValue(dict, k_owner_pid.0) })
                        .unwrap_or(0);
                    if pid == own_pid {
                        continue;
                    }
                    if matches!(
                        owner.as_str(),
                        "Window Server"
                            | "Dock"
                            | "Control Center"
                            | "Notification Center"
                            | "Wallpaper"
                            | "Spotlight"
                            | "SystemUIServer"
                            | "Finder"
                    ) {
                        continue;
                    }

                    let bounds_dict = unsafe { CFDictionaryGetValue(dict, k_bounds.0) };
                    if bounds_dict.is_null() {
                        continue;
                    }
                    let mut rc = CGRect::default();
                    if !unsafe { CGRectMakeWithDictionaryRepresentation(bounds_dict, &mut rc) } {
                        continue;
                    }
                    candidate_rects.push((
                        rc.origin.x.round() as i32,
                        rc.origin.y.round() as i32,
                        rc.size.width.round() as i32,
                        rc.size.height.round() as i32,
                    ));
                }
            }

            if pause_on_fullscreen || pause_on_maximized {
                let (covered, global_reason, cover_reason) = evaluate_macos_monitor_coverage(
                    &candidate_rects,
                    monitors,
                    pause_on_fullscreen,
                    pause_on_maximized,
                    pause_per_monitor,
                );
                snap.covered_monitors = covered;
                snap.global_cover_reason = global_reason;
                snap.cover_reason = cover_reason;
            }
        }

        snap
    }
}

#[cfg(target_os = "macos")]
fn inspect_environment(
    monitors: &[MonitorInfo],
    pause_on_fullscreen: bool,
    pause_on_maximized: bool,
    pause_on_lock: bool,
    pause_per_monitor: bool,
    _check_taskbar_maximized: bool,
) -> PowerGuardSnapshot {
    mac_power::inspect_environment(
        monitors,
        pause_on_fullscreen,
        pause_on_maximized,
        pause_on_lock,
        pause_per_monitor,
    )
}

#[cfg(not(any(windows, target_os = "macos")))]
fn inspect_environment(
    _monitors: &[MonitorInfo],
    _pause_on_fullscreen: bool,
    _pause_on_maximized: bool,
    _pause_on_lock: bool,
    _pause_per_monitor: bool,
    _check_taskbar_maximized: bool,
) -> PowerGuardSnapshot {
    PowerGuardSnapshot::default()
}

pub fn spawn_power_guard(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut last_global_reason: Option<String> = None;
        let mut last_cover_reason: Option<String> = None;
        let mut last_monitors: HashSet<String> = HashSet::new();
        let mut last_battery = false;
        #[cfg(windows)]
        let mut last_primary_max = false;
        #[cfg(windows)]
        let mut last_secondary_max = false;

        loop {
            tokio::time::sleep(std::time::Duration::from_millis(450)).await;
            if state.quitting.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }

            let settings = state
                .settings
                .read()
                .map(|s| s.clone())
                .unwrap_or_default();
            let has_active = state
                .active_windows
                .lock()
                .map(|m| !m.is_empty())
                .unwrap_or(false);
            let watch_taskbar = cfg!(windows)
                && settings.taskbar.enabled
                && settings.taskbar.maximized_override_enabled;

            if !has_active && !watch_taskbar {
                continue;
            }

            let monitors = state
                .monitors
                .read()
                .map(|m| m.clone())
                .unwrap_or_default();

            let snap = inspect_environment(
                &monitors,
                has_active && settings.pause_on_fullscreen,
                has_active && settings.pause_on_maximized,
                has_active && settings.pause_on_lock,
                settings.pause_per_monitor,
                watch_taskbar,
            );

            if has_active {
                let global_reason = if snap.locked_or_screensaver {
                    Some("Workstation locked".to_string())
                } else if settings.pause_on_battery && snap.on_battery {
                    Some("Running on battery".to_string())
                } else {
                    snap.global_cover_reason
                };

                let changed = global_reason != last_global_reason
                    || snap.cover_reason != last_cover_reason
                    || snap.covered_monitors != last_monitors
                    || snap.on_battery != last_battery;

                if changed {
                    last_global_reason = global_reason.clone();
                    last_cover_reason = snap.cover_reason.clone();
                    last_monitors = snap.covered_monitors.clone();
                    last_battery = snap.on_battery;

                    logger::log(&format!(
                        "PowerGuard state changed: global_reason={:?} cover_reason={:?} covered_monitors={:?} on_battery={}",
                        global_reason, snap.cover_reason, snap.covered_monitors, snap.on_battery
                    ));

                    state
                        .on_battery
                        .store(snap.on_battery, std::sync::atomic::Ordering::Relaxed);
                    if let Ok(mut gr) = state.global_pause_reason.write() {
                        *gr = global_reason;
                    }
                    if let Ok(mut cr) = state.per_monitor_pause_reason.write() {
                        *cr = snap.cover_reason;
                    }
                    if let Ok(mut pm) = state.paused_monitors.write() {
                        *pm = snap.covered_monitors;
                    }

                    WallpaperManager::sync_pause_states(&app, &state);
                    let _ = app.emit("papyrus://runtime-status", state.runtime_status());
                }
            }

            #[cfg(windows)]
            if snap.primary_maximized != last_primary_max
                || snap.secondary_maximized != last_secondary_max
            {
                last_primary_max = snap.primary_maximized;
                last_secondary_max = snap.secondary_maximized;
                state.taskbar_primary_maximized.store(
                    snap.primary_maximized,
                    std::sync::atomic::Ordering::Relaxed,
                );
                state.taskbar_secondary_maximized.store(
                    snap.secondary_maximized,
                    std::sync::atomic::Ordering::Relaxed,
                );
                if watch_taskbar {
                    logger::log(&format!(
                        "Taskbar maximized state changed: primary={} secondary={}",
                        snap.primary_maximized, snap.secondary_maximized
                    ));
                    let app_t = app.clone();
                    let st_t = Arc::clone(&state);
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        crate::desktop::taskbar::sync_taskbar(&app_t, &st_t, None);
                    })
                    .await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo {
                id: "display2".into(),
                name: "DISPLAY2".into(),
                is_primary: true,
                x: 0,
                y: 0,
                width: 2560,
                height: 1440,
                scale_factor: 1.25,
            },
            MonitorInfo {
                id: "display1".into(),
                name: "DISPLAY1".into(),
                is_primary: false,
                x: 2560,
                y: -233,
                width: 1080,
                height: 1920,
                scale_factor: 1.0,
            },
        ]
    }

    #[test]
    fn fullscreen_on_one_of_two_monitors_covers_only_that_monitor() {
        let mons = test_monitors();
        let windows = vec![((0, 0, 2560, 1440), true)];
        let (covered, global, reason) =
            evaluate_monitor_coverage(&windows, &mons, true, false, true);

        assert_eq!(covered.len(), 1);
        assert!(covered.contains("display2"));
        assert_eq!(global, None);
        assert_eq!(reason.as_deref(), Some("Fullscreen app active"));
    }

    #[test]
    fn fullscreen_on_both_monitors_simultaneously_covers_both() {
        let mons = test_monitors();
        let windows = vec![
            ((0, 0, 2560, 1440), false),
            ((2560, -233, 3640, 1687), false),
        ];
        let (covered, global, reason) =
            evaluate_monitor_coverage(&windows, &mons, true, false, true);

        assert_eq!(covered.len(), 2);
        assert!(covered.contains("display2"));
        assert!(covered.contains("display1"));
        assert_eq!(global, None);
        assert_eq!(reason.as_deref(), Some("Fullscreen app active"));
    }

    #[test]
    fn fullscreen_without_per_monitor_sets_global_reason() {
        let mons = test_monitors();
        let windows = vec![((2560, -233, 3640, 1687), false)];
        let (covered, global, reason) =
            evaluate_monitor_coverage(&windows, &mons, true, false, false);

        assert!(covered.is_empty());
        assert_eq!(global.as_deref(), Some("Fullscreen app active"));
        assert_eq!(reason.as_deref(), Some("Fullscreen app active"));
    }

    #[test]
    fn maximized_window_respects_pause_on_maximized_toggle() {
        let mons = test_monitors();
        // Leaves 48px taskbar uncovered at bottom
        let windows = vec![((0, 0, 2560, 1392), true)];

        let (covered_off, global_off, reason_off) =
            evaluate_monitor_coverage(&windows, &mons, true, false, true);
        assert!(covered_off.is_empty());
        assert_eq!(global_off, None);
        assert_eq!(reason_off, None);

        let (covered_on, global_on, reason_on) =
            evaluate_monitor_coverage(&windows, &mons, true, true, true);
        assert_eq!(covered_on.len(), 1);
        assert!(covered_on.contains("display2"));
        assert_eq!(global_on, None);
        assert_eq!(reason_on.as_deref(), Some("Maximized window active"));
    }

    #[test]
    fn maximized_monitors_distinguishes_primary_and_secondary() {
        let mons = test_monitors();
        assert_eq!(evaluate_maximized_monitors(&[], &mons), (false, false));

        // Non-zoomed window covering primary is ignored for maximized state
        assert_eq!(
            evaluate_maximized_monitors(&[((0, 0, 2560, 1400), false)], &mons),
            (false, false)
        );

        // Zoomed on primary only
        assert_eq!(
            evaluate_maximized_monitors(&[((0, 0, 2560, 1392), true)], &mons),
            (true, false)
        );

        // Zoomed on secondary only
        assert_eq!(
            evaluate_maximized_monitors(&[((2560, -233, 3640, 1639), true)], &mons),
            (false, true)
        );

        // Zoomed on both
        assert_eq!(
            evaluate_maximized_monitors(
                &[
                    ((0, 0, 2560, 1392), true),
                    ((2560, -233, 3640, 1639), true),
                ],
                &mons
            ),
            (true, true)
        );
    }

    fn sample_macos_monitor() -> MonitorInfo {
        MonitorInfo {
            id: "display_1".into(),
            name: "Built-in Display".into(),
            is_primary: true,
            x: 0,
            y: 0,
            width: 1512,
            height: 982,
            scale_factor: 2.0,
        }
    }

    #[test]
    fn classifies_standard_notched_maximized_and_small_windows() {
        let m = sample_macos_monitor();

        // Standard fullscreen matching display bounds
        assert_eq!(
            classify_macos_window_coverage((0, 0, 1512, 982), &m),
            (true, true)
        );

        // Notched MacBook fullscreen space starting below the 38px notch/menu bar
        assert_eq!(
            classify_macos_window_coverage((0, 38, 1512, 944), &m),
            (true, true)
        );

        // Zoomed / maximized window covering >= 80% (e.g. 90% width, below menu bar, above Dock)
        assert_eq!(
            classify_macos_window_coverage((0, 25, 1450, 880), &m),
            (false, true)
        );

        // Small floating window
        assert_eq!(
            classify_macos_window_coverage((200, 200, 600, 400), &m),
            (false, false)
        );
    }

    #[test]
    fn macos_monitor_coverage_sets_cover_reason_and_respects_per_monitor_mode() {
        let mons = vec![
            sample_macos_monitor(),
            MonitorInfo {
                id: "display_2".into(),
                name: "External Display 1".into(),
                is_primary: false,
                x: 1512,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
            },
        ];

        // Fullscreen on external display only in per-monitor mode
        let (covered, global, reason) = evaluate_macos_monitor_coverage(
            &[(1512, 0, 1920, 1080)],
            &mons,
            true,
            false,
            true,
        );
        assert_eq!(covered.len(), 1);
        assert!(covered.contains("display_2"));
        assert_eq!(global, None);
        assert_eq!(reason.as_deref(), Some("Fullscreen app active"));

        // Global pause mode (per-monitor = false) clears covered_monitors and populates global_reason
        let (covered_g, global_g, reason_g) = evaluate_macos_monitor_coverage(
            &[(0, 25, 1450, 880)],
            &mons,
            true,
            true,
            false,
        );
        assert!(covered_g.is_empty());
        assert_eq!(global_g.as_deref(), Some("Maximized window active"));
        assert_eq!(reason_g.as_deref(), Some("Maximized window active"));

        // Fullscreen label takes priority over maximized when both exist across monitors
        let (covered_both, _, reason_both) = evaluate_macos_monitor_coverage(
            &[(0, 25, 1450, 880), (1512, 0, 1920, 1080)],
            &mons,
            true,
            true,
            true,
        );
        assert_eq!(covered_both.len(), 2);
        assert_eq!(reason_both.as_deref(), Some("Fullscreen app active"));
    }

    #[test]
    fn windows_split_view_full_screen_triggers_fullscreen_pause() {
        let mons = test_monitors();
        // Two non-zoomed side-by-side windows covering 0..2560 x 0..1440 with a 12px center gap
        let windows = vec![((0, 0, 1274, 1440), false), ((1286, 0, 2560, 1440), false)];
        let (covered, global, reason) =
            evaluate_monitor_coverage(&windows, &mons, true, false, true);

        assert_eq!(covered.len(), 1);
        assert!(covered.contains("display2"));
        assert_eq!(global, None);
        assert_eq!(reason.as_deref(), Some("Fullscreen app active"));
    }

    #[test]
    fn windows_split_view_above_taskbar_triggers_maximized_pause() {
        let mons = test_monitors();
        // Two snapped non-zoomed windows above 48px taskbar
        let windows = vec![((0, 0, 1280, 1392), false), ((1280, 0, 2560, 1392), false)];

        let (covered_off, global_off, reason_off) =
            evaluate_monitor_coverage(&windows, &mons, true, false, true);
        assert!(covered_off.is_empty());
        assert_eq!(global_off, None);
        assert_eq!(reason_off, None);

        let (covered_on, global_on, reason_on) =
            evaluate_monitor_coverage(&windows, &mons, true, true, true);
        assert_eq!(covered_on.len(), 1);
        assert!(covered_on.contains("display2"));
        assert_eq!(global_on, None);
        assert_eq!(reason_on.as_deref(), Some("Maximized window active"));
    }

    #[test]
    fn windows_portrait_vertical_split_and_three_pane_snap() {
        let mons = test_monitors();
        // Top + bottom split covering full portrait secondary monitor display1
        let portrait_split = vec![
            ((2560, -233, 3640, 727), false),
            ((2560, 727, 3640, 1687), false),
        ];
        let (covered_p, global_p, reason_p) =
            evaluate_monitor_coverage(&portrait_split, &mons, true, false, true);
        assert_eq!(covered_p.len(), 1);
        assert!(covered_p.contains("display1"));
        assert_eq!(global_p, None);
        assert_eq!(reason_p.as_deref(), Some("Fullscreen app active"));

        // Three-pane snap above taskbar on primary monitor display2
        let three_pane = vec![
            ((0, 0, 1280, 1392), false),
            ((1280, 0, 2560, 696), false),
            ((1280, 696, 2560, 1392), false),
        ];
        let (covered_3, global_3, reason_3) =
            evaluate_monitor_coverage(&three_pane, &mons, true, true, true);
        assert_eq!(covered_3.len(), 1);
        assert!(covered_3.contains("display2"));
        assert_eq!(global_3, None);
        assert_eq!(reason_3.as_deref(), Some("Maximized window active"));
    }

    #[test]
    fn overlapping_half_windows_and_opposite_corner_windows_do_not_false_trigger() {
        let mons = test_monitors();
        // Two stacked windows sharing the left half (50% union area)
        let stacked_half = vec![((0, 0, 1280, 1440), false), ((0, 0, 1280, 1440), false)];
        let (covered_half, _, reason_half) =
            evaluate_monitor_coverage(&stacked_half, &mons, true, true, true);
        assert!(covered_half.is_empty());
        assert_eq!(reason_half, None);

        // Two small corner windows touching all 4 outer edges (< 10% union area)
        let corners_win = vec![((0, 0, 300, 200), false), ((2260, 1240, 2560, 1440), false)];
        let (covered_c_win, _, reason_c_win) =
            evaluate_monitor_coverage(&corners_win, &mons, true, true, true);
        assert!(covered_c_win.is_empty());
        assert_eq!(reason_c_win, None);

        let mac_mon = vec![sample_macos_monitor()];
        // Stacked left-half windows on macOS
        let (covered_mac_half, _, reason_mac_half) =
            evaluate_macos_monitor_coverage(&[(0, 38, 756, 944), (0, 38, 756, 944)], &mac_mon, true, true, true);
        assert!(covered_mac_half.is_empty());
        assert_eq!(reason_mac_half, None);

        // Opposite corner windows touching outer edges on macOS
        let (covered_c_mac, _, reason_c_mac) = evaluate_macos_monitor_coverage(
            &[(0, 38, 220, 180), (1292, 802, 220, 180)],
            &mac_mon,
            true,
            true,
            true,
        );
        assert!(covered_c_mac.is_empty());
        assert_eq!(reason_c_mac, None);
    }

    #[test]
    fn macos_native_split_view_triggers_fullscreen_pause() {
        let mons = vec![sample_macos_monitor()];
        // Notched MacBook 1512x982 with 38px top notch and 12px Split View divider
        let split_windows = vec![(0, 38, 750, 944), (762, 38, 750, 944)];
        let (covered, global, reason) =
            evaluate_macos_monitor_coverage(&split_windows, &mons, true, false, true);

        assert_eq!(covered.len(), 1);
        assert!(covered.contains("display_1"));
        assert_eq!(global, None);
        assert_eq!(reason.as_deref(), Some("Fullscreen app active"));
    }

    #[test]
    fn macos_tiled_split_view_above_dock_triggers_maximized_pause() {
        let mons = vec![sample_macos_monitor()];
        // Two desktop-tiled windows below menu bar and above ~70px Dock
        let tiled = vec![(0, 25, 752, 887), (760, 25, 752, 887)];

        let (covered_off, global_off, reason_off) =
            evaluate_macos_monitor_coverage(&tiled, &mons, true, false, true);
        assert!(covered_off.is_empty());
        assert_eq!(global_off, None);
        assert_eq!(reason_off, None);

        let (covered_on, global_on, reason_on) =
            evaluate_macos_monitor_coverage(&tiled, &mons, true, true, true);
        assert_eq!(covered_on.len(), 1);
        assert!(covered_on.contains("display_1"));
        assert_eq!(global_on, None);
        assert_eq!(reason_on.as_deref(), Some("Maximized window active"));
    }
}
