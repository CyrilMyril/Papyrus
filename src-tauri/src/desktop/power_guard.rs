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
    primary_maximized: bool,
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

    for (rect, is_zoomed) in windows {
        for m in monitors {
            let (covers_full, overlaps_mostly) = window_covers_monitor(*rect, m);
            let trig_full = pause_on_fullscreen && covers_full;
            let trig_max = pause_on_maximized && *is_zoomed && overlaps_mostly;

            if trig_full || trig_max {
                if trig_full {
                    any_fullscreen = true;
                } else {
                    any_maximized = true;
                }
                covered_monitors.insert(m.id.clone());
            }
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
        EnumWindows, FindWindowExW, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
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
fn inspect_windows_environment(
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

#[cfg(not(windows))]
fn inspect_windows_environment(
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
        let mut last_primary_max = false;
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
            let watch_taskbar =
                settings.taskbar.enabled && settings.taskbar.maximized_override_enabled;

            if !has_active && !watch_taskbar {
                continue;
            }

            let monitors = state
                .monitors
                .read()
                .map(|m| m.clone())
                .unwrap_or_default();

            let snap = inspect_windows_environment(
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
}
