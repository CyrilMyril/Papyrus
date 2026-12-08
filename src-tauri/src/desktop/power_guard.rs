use std::collections::HashSet;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

use crate::desktop::WallpaperManager;
use crate::models::MonitorInfo;
use crate::state::AppState;

#[derive(Debug, Default)]
struct PowerGuardSnapshot {
    on_battery: bool,
    locked_or_screensaver: bool,
    covered_monitors: HashSet<String>,
    global_cover_reason: Option<String>,
}

#[cfg(windows)]
fn inspect_windows_environment(
    monitors: &[MonitorInfo],
    pause_on_fullscreen: bool,
    pause_on_maximized: bool,
    pause_on_lock: bool,
    pause_per_monitor: bool,
) -> PowerGuardSnapshot {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HANDLE, HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_ACCESS_FLAGS, UOI_NAME,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, IsZoomed, SystemParametersInfoW, SPI_GETSCREENSAVERRUNNING,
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

        if pause_on_fullscreen || pause_on_maximized {
            let fg: HWND = GetForegroundWindow();
            if !fg.0.is_null() && IsWindowVisible(fg).as_bool() && !IsIconic(fg).as_bool() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(fg, Some(&mut pid));
                let own_pid = std::process::id();

                let mut cls_buf = [0u16; 64];
                let len = GetClassNameW(fg, &mut cls_buf);
                let cls = if len > 0 {
                    String::from_utf16_lossy(&cls_buf[..len as usize])
                } else {
                    String::new()
                };

                let is_shell = matches!(
                    cls.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "SHELLDLL_DefView"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                );

                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(
                    fg,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut u32 as *mut c_void,
                    std::mem::size_of::<u32>() as u32,
                );

                if pid != own_pid && !is_shell && cloaked == 0 {
                    let mut rc = RECT::default();
                    if GetWindowRect(fg, &mut rc).is_ok() {
                        let is_zoomed = IsZoomed(fg).as_bool();
                        for m in monitors {
                            let covers_full = rc.left <= m.x + 2
                                && rc.top <= m.y + 2
                                && rc.right >= m.x + m.width - 2
                                && rc.bottom >= m.y + m.height - 2;
                            let overlaps_mostly = {
                                let ix1 = rc.left.max(m.x);
                                let iy1 = rc.top.max(m.y);
                                let ix2 = rc.right.min(m.x + m.width);
                                let iy2 = rc.bottom.min(m.y + m.height);
                                let area =
                                    ((ix2 - ix1).max(0) as i64) * ((iy2 - iy1).max(0) as i64);
                                let mon_area = (m.width as i64) * (m.height as i64);
                                mon_area > 0 && (area * 100 / mon_area) >= 85
                            };

                            if (pause_on_fullscreen && covers_full)
                                || (pause_on_maximized && is_zoomed && overlaps_mostly)
                            {
                                if pause_per_monitor {
                                    snap.covered_monitors.insert(m.id.clone());
                                } else {
                                    snap.global_cover_reason = Some(if covers_full {
                                        "Fullscreen app active".to_string()
                                    } else {
                                        "Maximized window active".to_string()
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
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
) -> PowerGuardSnapshot {
    PowerGuardSnapshot::default()
}

pub fn spawn_power_guard(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut last_global_reason: Option<String> = None;
        let mut last_monitors: HashSet<String> = HashSet::new();
        let mut last_battery = false;

        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if state.quitting.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }

            let has_active = state
                .active_windows
                .lock()
                .map(|m| !m.is_empty())
                .unwrap_or(false);
            if !has_active {
                continue;
            }

            let settings = state
                .settings
                .read()
                .map(|s| s.clone())
                .unwrap_or_default();
            let monitors = state
                .monitors
                .read()
                .map(|m| m.clone())
                .unwrap_or_default();

            let snap = inspect_windows_environment(
                &monitors,
                settings.pause_on_fullscreen,
                settings.pause_on_maximized,
                settings.pause_on_lock,
                settings.pause_per_monitor,
            );

            let global_reason = if snap.locked_or_screensaver {
                Some("Workstation locked".to_string())
            } else if settings.pause_on_battery && snap.on_battery {
                Some("Running on battery".to_string())
            } else {
                snap.global_cover_reason
            };

            let changed = global_reason != last_global_reason
                || snap.covered_monitors != last_monitors
                || snap.on_battery != last_battery;

            if changed {
                last_global_reason = global_reason.clone();
                last_monitors = snap.covered_monitors.clone();
                last_battery = snap.on_battery;

                state
                    .on_battery
                    .store(snap.on_battery, std::sync::atomic::Ordering::Relaxed);
                if let Ok(mut gr) = state.global_pause_reason.write() {
                    *gr = global_reason;
                }
                if let Ok(mut pm) = state.paused_monitors.write() {
                    *pm = snap.covered_monitors;
                }

                WallpaperManager::sync_pause_states(&app, &state);
                let _ = app.emit("papyrus://runtime-status", state.runtime_status());
            }
        }
    });
}
