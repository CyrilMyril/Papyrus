use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

#[cfg(windows)]
fn poll_cursor_state() -> Option<(i32, i32, u32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let mut buttons = 0u32;
        if (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 {
            buttons |= 1;
        }
        if (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0 {
            buttons |= 2;
        }
        if (GetAsyncKeyState(VK_MBUTTON.0 as i32) as u16 & 0x8000) != 0 {
            buttons |= 4;
        }
        Some((pt.x, pt.y, buttons))
    }
}

#[cfg(windows)]
fn is_desktop_focused_for_cursor() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return true;
        }
        let mut buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut buf);
        if len <= 0 {
            return true;
        }
        let cls = String::from_utf16_lossy(&buf[..len as usize]);
        matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

#[cfg(not(windows))]
fn poll_cursor_state() -> Option<(i32, i32, u32)> {
    None
}

#[cfg(not(windows))]
fn is_desktop_focused_for_cursor() -> bool {
    true
}

/// Parks the cursor worker cleanly until notified, quitting, or timeout expires.
/// Unconditionally clears any stale wake flag before waiting so pausing never busy-spins.
pub fn park_cursor_worker(state: &AppState, wait_dur: Duration) {
    if state.quitting.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let (lock, cvar) = &*state.cursor_wake;
    if let Ok(mut woken) = lock.lock() {
        *woken = false;
        let deadline = Instant::now() + wait_dur;
        while !*woken && !state.quitting.load(std::sync::atomic::Ordering::Relaxed) {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let remaining = deadline - now;
            match cvar.wait_timeout(woken, remaining) {
                Ok((guard, timeout_res)) => {
                    woken = guard;
                    if *woken || timeout_res.timed_out() {
                        *woken = false;
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
}

pub fn spawn_cursor_worker(app: AppHandle, state: Arc<AppState>) {
    std::thread::Builder::new()
        .name("papyrus-cursor".into())
        .spawn(move || {
            let mut last_sent: HashMap<String, (i32, i32, u32)> = HashMap::new();

            loop {
                if state.quitting.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }

                let (global_tracking, only_desktop, global_fps) = state
                    .settings
                    .read()
                    .map(|s| {
                        (
                            s.cursor_tracking_global,
                            s.cursor_only_on_desktop,
                            s.global_fps_cap,
                        )
                    })
                    .unwrap_or((true, false, 60));

                let active_targets: Vec<(String, (i32, i32, i32, i32), f64, u32)> = state
                    .active_windows
                    .lock()
                    .map(|map| {
                        map.values()
                            .filter(|w| w.ready && !w.paused && w.cursor_enabled)
                            .map(|w| {
                                let fps = if w.effective_fps == 0 {
                                    60
                                } else {
                                    w.effective_fps.min(60)
                                };
                                (w.window_label.clone(), w.rect, w.scale_factor, fps)
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                if !global_tracking || active_targets.is_empty() {
                    last_sent.clear();
                    park_cursor_worker(&state, Duration::from_secs(2));
                    continue;
                }

                let max_fps = active_targets
                    .iter()
                    .map(|t| t.3)
                    .max()
                    .unwrap_or(if global_fps == 0 { 60 } else { global_fps.min(60) })
                    .max(10);
                let interval = Duration::from_millis((1000 / max_fps as u64).max(16));
                let tick_start = Instant::now();

                if !only_desktop || is_desktop_focused_for_cursor() {
                    if let Some((px, py, buttons)) = poll_cursor_state() {
                        for (label, rect, scale, _) in &active_targets {
                            let (rx, ry, rw, rh) = *rect;
                            let local_phys_x = (px - rx).clamp(0, rw.max(1));
                            let local_phys_y = (py - ry).clamp(0, rh.max(1));

                            if let Some(prev) = last_sent.get(label) {
                                if *prev == (local_phys_x, local_phys_y, buttons) {
                                    continue;
                                }
                            }
                            last_sent.insert(label.clone(), (local_phys_x, local_phys_y, buttons));

                            let scale = if *scale > 0.0 { *scale } else { 1.0 };
                            let css_x = (local_phys_x as f64 / scale).round() as i32;
                            let css_y = (local_phys_y as f64 / scale).round() as i32;
                            let norm_x = (local_phys_x as f64 / rw.max(1) as f64).clamp(0.0, 1.0);
                            let norm_y = (local_phys_y as f64 / rh.max(1) as f64).clamp(0.0, 1.0);

                            if let Some(win) = app.get_webview_window(label) {
                                let js = format!(
                                    "window.__papyrusCursor&&window.__papyrusCursor({{x:{css_x},y:{css_y},normX:{norm_x:.4},normY:{norm_y:.4},buttons:{buttons}}});"
                                );
                                let _ = win.eval(&js);
                            }
                        }
                    }
                }

                let elapsed = tick_start.elapsed();
                if elapsed < interval {
                    std::thread::sleep(interval - elapsed);
                }
            }
        })
        .expect("Failed to spawn cursor worker thread");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppSettings, SensorSnapshot};
    use std::path::PathBuf;

    #[test]
    fn park_cursor_worker_clears_stale_wake_and_sleeps_without_spinning() {
        let state = AppState::new(
            PathBuf::from("."),
            vec![],
            AppSettings::default(),
            SensorSnapshot::default(),
            vec![],
            "tok".into(),
        );
        // Simulate notify_cursor_worker() fired right before pausing
        state.notify_cursor_worker();
        let start = Instant::now();
        park_cursor_worker(&state, Duration::from_millis(80));
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_millis(60),
            "Expected cursor worker to sleep instead of busy-spinning, elapsed={elapsed:?}"
        );
    }
}
