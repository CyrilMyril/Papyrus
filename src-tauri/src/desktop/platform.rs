use tauri::{AppHandle, WebviewWindow};

#[cfg(not(windows))]
use crate::desktop::macos_embed;
#[cfg(windows)]
use crate::desktop::win32_embed;
use crate::models::MonitorInfo;

#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
pub struct DesktopHost(pub win32_embed::DesktopHost);

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy)]
pub struct DesktopHost;

pub fn ensure_dpi_awareness() {
    #[cfg(windows)]
    {
        win32_embed::ensure_dpi_awareness();
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    #[cfg(windows)]
    {
        win32_embed::enumerate_monitors()
    }
    #[cfg(target_os = "macos")]
    {
        macos_embed::enumerate_monitors()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        macos_embed::enumerate_monitors()
    }
}

pub fn detect_desktop_host() -> Option<DesktopHost> {
    #[cfg(windows)]
    {
        win32_embed::detect_desktop_host().map(DesktopHost)
    }
    #[cfg(target_os = "macos")]
    {
        Some(DesktopHost)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

pub fn desktop_mode_label(host: Option<&DesktopHost>) -> String {
    #[cfg(windows)]
    {
        match host.map(|h| h.0.kind) {
            Some(win32_embed::DesktopHostKind::RaisedDesktop) => {
                "windows-11-raised-desktop".to_string()
            }
            Some(win32_embed::DesktopHostKind::LegacyWorkerW) => "legacy-workerw".to_string(),
            None => "fallback".to_string(),
        }
    }
    #[cfg(target_os = "macos")]
    {
        if host.is_some() {
            "macos-desktop-window-level".to_string()
        } else {
            "fallback".to_string()
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = host;
        "fallback".to_string()
    }
}

pub fn attach_window(
    app: &AppHandle,
    win: &WebviewWindow,
    rect: (i32, i32, i32, i32),
    host: &DesktopHost,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = app;
        if let Ok(hwnd) = win.hwnd() {
            win32_embed::attach_window_to_desktop(hwnd.0 as isize, rect, host.0)?;
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let _ = host;
        macos_embed::attach_window(app, win, rect)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (app, win, rect, host);
        Ok(())
    }
}

pub fn detach_window(app: &AppHandle, win: &WebviewWindow) {
    #[cfg(windows)]
    {
        let _ = app;
        if let Ok(hwnd) = win.hwnd() {
            win32_embed::detach_window_from_desktop(hwnd.0 as isize);
        }
    }
    #[cfg(target_os = "macos")]
    {
        macos_embed::detach_window(app, win);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (app, win);
    }
}

pub fn reposition_window(
    app: &AppHandle,
    win: &WebviewWindow,
    rect: (i32, i32, i32, i32),
    host: &DesktopHost,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = app;
        if let Ok(hwnd) = win.hwnd() {
            win32_embed::reposition_window_in_desktop(hwnd.0 as isize, rect, host.0)?;
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let _ = host;
        macos_embed::reposition_window(app, win, rect)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (app, win, rect, host);
        Ok(())
    }
}

pub fn refresh_desktop_region(rect: (i32, i32, i32, i32)) {
    #[cfg(windows)]
    {
        win32_embed::refresh_desktop_region(rect);
    }
    #[cfg(not(windows))]
    {
        let _ = rect;
    }
}

pub fn refresh_system_desktop() {
    #[cfg(windows)]
    {
        win32_embed::refresh_system_desktop();
    }
}

pub fn current_shell_instance_id() -> isize {
    #[cfg(windows)]
    {
        win32_embed::current_progman_hwnd()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn rect_to_logical(rect: (i32, i32, i32, i32), scale: f64) -> (f64, f64, f64, f64) {
    #[cfg(target_os = "macos")]
    {
        let _ = scale;
        (
            rect.0 as f64,
            rect.1 as f64,
            rect.2.max(1) as f64,
            rect.3.max(1) as f64,
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        let safe_scale = if scale > 0.0 { scale } else { 1.0 };
        (
            rect.0 as f64 / safe_scale,
            rect.1 as f64 / safe_scale,
            (rect.2 as f64 / safe_scale).max(1.0),
            (rect.3 as f64 / safe_scale).max(1.0),
        )
    }
}

/// Returns the divisor to map local rect coordinates into CSS pixels for cursor events.
/// On macOS, CoreGraphics cursor locations and monitor bounds are already in logical points (1:1 with CSS pixels).
pub fn cursor_coord_scale(scale: f64) -> f64 {
    #[cfg(target_os = "macos")]
    {
        let _ = scale;
        1.0
    }
    #[cfg(not(target_os = "macos"))]
    {
        if scale > 0.0 {
            scale
        } else {
            1.0
        }
    }
}

pub fn set_render_activity_active(active: bool) {
    #[cfg(target_os = "macos")]
    {
        macos_embed::set_render_activity_active(active);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = active;
    }
}
