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

/// Mapped cursor coordinates relative to a target wallpaper window's live client rect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MappedCursor {
    pub local_phys_x: i32,
    pub local_phys_y: i32,
    pub width: i32,
    pub height: i32,
    pub css_x: i32,
    pub css_y: i32,
    pub norm_x: f64,
    pub norm_y: f64,
    pub buttons: u32,
    pub inside: bool,
}

/// Maps physical screen cursor coordinates onto a window's client rect and scale factor.
/// Clamps out-of-bounds coordinates and masks button presses to 0 when the cursor is outside the rect.
pub fn map_cursor_to_rect(
    px: i32,
    py: i32,
    buttons: u32,
    rect: (i32, i32, i32, i32),
    scale: f64,
) -> MappedCursor {
    let (rx, ry, rw, rh) = rect;
    let rw = rw.max(1);
    let rh = rh.max(1);
    let inside = px >= rx && px < rx + rw && py >= ry && py < ry + rh;
    let local_phys_x = (px - rx).clamp(0, rw);
    let local_phys_y = (py - ry).clamp(0, rh);
    let effective_buttons = if inside { buttons } else { 0 };
    let safe_scale = if scale > 0.0 { scale } else { 1.0 };
    let css_x = (local_phys_x as f64 / safe_scale).round() as i32;
    let css_y = (local_phys_y as f64 / safe_scale).round() as i32;
    let norm_x = (local_phys_x as f64 / rw as f64).clamp(0.0, 1.0);
    let norm_y = (local_phys_y as f64 / rh as f64).clamp(0.0, 1.0);

    MappedCursor {
        local_phys_x,
        local_phys_y,
        width: rw,
        height: rh,
        css_x,
        css_y,
        norm_x,
        norm_y,
        buttons: effective_buttons,
        inside,
    }
}

pub fn spawn_cursor_worker(app: AppHandle, state: Arc<AppState>) {
    std::thread::Builder::new()
        .name("papyrus-cursor".into())
        .spawn(move || {
            let mut last_sent: HashMap<String, (i32, i32, i32, i32, u32)> = HashMap::new();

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
                        for (label, fallback_rect, fallback_scale, _) in &active_targets {
                            let Some(win) = app.get_webview_window(label) else {
                                continue;
                            };

                            #[cfg(windows)]
                            let (live_rect, live_scale) = {
                                let hwnd_opt = win.hwnd().ok().map(|h| h.0 as isize);
                                let rect = hwnd_opt
                                    .and_then(crate::desktop::win32_embed::get_window_client_screen_rect)
                                    .unwrap_or(*fallback_rect);
                                let scale = hwnd_opt
                                    .and_then(crate::desktop::win32_embed::get_window_scale_factor)
                                    .unwrap_or(*fallback_scale);
                                (rect, scale)
                            };
                            #[cfg(not(windows))]
                            let (live_rect, live_scale) = (*fallback_rect, *fallback_scale);

                            let mapped =
                                map_cursor_to_rect(px, py, buttons, live_rect, live_scale);
                            let key = (
                                mapped.local_phys_x,
                                mapped.local_phys_y,
                                mapped.width,
                                mapped.height,
                                mapped.buttons,
                            );
                            if last_sent.get(label) == Some(&key) {
                                continue;
                            }
                            last_sent.insert(label.clone(), key);

                            let js = format!(
                                "window.__papyrusCursor&&window.__papyrusCursor({{x:{},y:{},normX:{:.6},normY:{:.6},buttons:{}}});",
                                mapped.css_x,
                                mapped.css_y,
                                mapped.norm_x,
                                mapped.norm_y,
                                mapped.buttons
                            );
                            let _ = win.eval(&js);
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

    #[test]
    fn maps_cursor_across_primary_portrait_and_span_rects() {
        let primary = map_cursor_to_rect(1280, 720, 1, (0, 0, 2560, 1440), 1.25);
        assert!(primary.inside);
        assert_eq!(primary.css_x, 1024);
        assert_eq!(primary.css_y, 576);
        assert!((primary.norm_x - 0.5).abs() < 1e-6);
        assert!((primary.norm_y - 0.5).abs() < 1e-6);
        assert_eq!(primary.buttons, 1);

        let portrait = map_cursor_to_rect(3100, -100, 1, (2560, -233, 1080, 1920), 1.0);
        assert!(portrait.inside);
        assert_eq!(portrait.local_phys_x, 540);
        assert_eq!(portrait.local_phys_y, 133);
        assert_eq!(portrait.css_x, 540);
        assert_eq!(portrait.css_y, 133);
        assert!((portrait.norm_x - 0.5).abs() < 1e-6);
        assert!((portrait.norm_y - (133.0 / 1920.0)).abs() < 1e-6);

        let span = map_cursor_to_rect(1280, 720, 1, (0, -233, 3640, 1920), 1.0);
        assert!(span.inside);
        assert_eq!(span.local_phys_y, 953);
        assert!((span.norm_y - (953.0 / 1920.0)).abs() < 1e-6);
    }

    #[test]
    fn maps_cursor_against_shifted_live_rect_without_vertical_offset() {
        // Simulates a window whose live client origin shifted up to y = -233
        let shifted = map_cursor_to_rect(1000, 500, 1, (0, -233, 2560, 1440), 1.0);
        assert!(shifted.inside);
        assert_eq!(shifted.local_phys_x, 1000);
        assert_eq!(shifted.local_phys_y, 733);
        assert_eq!(shifted.css_y, 733);
    }

    #[test]
    fn masks_buttons_when_cursor_is_outside_window_rect() {
        let outside = map_cursor_to_rect(3000, 500, 1, (0, 0, 2560, 1440), 1.0);
        assert!(!outside.inside);
        assert_eq!(outside.buttons, 0);
        assert_eq!(outside.local_phys_x, 2560);
        assert!((outside.norm_x - 1.0).abs() < 1e-6);
    }
}
