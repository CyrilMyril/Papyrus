use crate::models::MonitorInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopHostKind {
    RaisedDesktop,
    LegacyWorkerW,
}

#[derive(Debug, Clone, Copy)]
pub struct DesktopHost {
    pub kind: DesktopHostKind,
    pub parent_hwnd: isize,
    pub insert_after_hwnd: isize,
    pub progman_hwnd: isize,
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::logger;
    use std::ffi::c_void;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        BOOL, COLORREF, ERROR_SUCCESS, GetLastError, HWND, LPARAM, POINT, RECT, SetLastError,
        WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND,
    };
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, InvalidateRect, RedrawWindow,
        ScreenToClient, HDC, HMONITOR, MONITORINFOEXW, RDW_ALLCHILDREN, RDW_ERASE,
        RDW_INVALIDATE,
    };
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForWindow,
        MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, GetClientRect, GetParent, GetWindow,
        GetWindowLongPtrW, GetWindowRect, IsWindowVisible, PostMessageW, SendMessageTimeoutW,
        SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        SystemParametersInfoW, GWL_EXSTYLE, GWL_STYLE, GW_CHILD, GW_HWNDNEXT, HWND_TOP, LWA_ALPHA,
        SMTO_NORMAL, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
        SPI_SETDESKWALLPAPER, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
        SW_SHOWNOACTIVATE, WM_MOVE, WM_SIZE, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
        WS_CLIPSIBLINGS, WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_STATICEDGE, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE,
        WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
    };

    const MONITORINFOF_PRIMARY_FLAG: u32 = 1;
    const DWM_COLOR_NONE: u32 = 0xFFFFFFFE;

    pub fn ensure_dpi_awareness() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
    }

    pub fn get_window_client_screen_rect(raw_hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe {
            let mut client_rc = RECT::default();
            if GetClientRect(hwnd, &mut client_rc).is_err() {
                return None;
            }
            let mut tl = POINT {
                x: client_rc.left,
                y: client_rc.top,
            };
            let mut br = POINT {
                x: client_rc.right,
                y: client_rc.bottom,
            };
            if !ClientToScreen(hwnd, &mut tl).as_bool() || !ClientToScreen(hwnd, &mut br).as_bool()
            {
                return None;
            }
            let w = br.x - tl.x;
            let h = br.y - tl.y;
            if w > 0 && h > 0 {
                Some((tl.x, tl.y, w, h))
            } else {
                None
            }
        }
    }

    pub fn get_window_parent(raw_hwnd: isize) -> Option<isize> {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe { GetParent(hwnd).ok().map(|h| h.0 as isize) }
    }

    pub fn get_window_scale_factor(raw_hwnd: isize) -> Option<f64> {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi > 0 {
            Some(dpi as f64 / 96.0)
        } else {
            None
        }
    }

    unsafe fn sync_webview_layout(hwnd: HWND) {
        let mut client_rc = RECT::default();
        if GetClientRect(hwnd, &mut client_rc).is_ok() {
            let cw = (client_rc.right - client_rc.left).max(1) as u32;
            let ch = (client_rc.bottom - client_rc.top).max(1) as u32;
            let lparam = (((ch & 0xFFFF) << 16) | (cw & 0xFFFF)) as isize;
            let _ = PostMessageW(hwnd, WM_SIZE, WPARAM(0), LPARAM(lparam));
        }

        let mut origin = POINT { x: 0, y: 0 };
        if ClientToScreen(hwnd, &mut origin).as_bool() {
            let lparam =
                ((((origin.y as u32) & 0xFFFF) << 16) | ((origin.x as u32) & 0xFFFF)) as isize;
            let _ = PostMessageW(hwnd, WM_MOVE, WPARAM(0), LPARAM(lparam));
        }

        let _ = RedrawWindow(
            hwnd,
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
        );
    }

    fn w_str(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn monitor_enum_cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<MonitorInfo>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
            let rc = info.monitorInfo.rcMonitor;
            let raw_name = &info.szDevice;
            let len = raw_name.iter().position(|&c| c == 0).unwrap_or(raw_name.len());
            let name = String::from_utf16_lossy(&raw_name[..len]);
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY_FLAG) != 0;

            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let scale = (dpi_x as f64) / 96.0;

            let clean_id = name
                .trim_start_matches("\\\\.\\")
                .to_ascii_lowercase()
                .replace('\\', "_");

            list.push(MonitorInfo {
                id: if clean_id.is_empty() {
                    format!("display_{}", list.len() + 1)
                } else {
                    clean_id
                },
                name: if name.is_empty() {
                    format!("Display {}", list.len() + 1)
                } else {
                    name.trim_start_matches("\\\\.\\").to_string()
                },
                is_primary,
                x: rc.left,
                y: rc.top,
                width: (rc.right - rc.left).max(1),
                height: (rc.bottom - rc.top).max(1),
                scale_factor: if scale > 0.0 { scale } else { 1.0 },
            });
        }
        true.into()
    }

    pub fn enumerate_monitors() -> Vec<MonitorInfo> {
        let mut list: Vec<MonitorInfo> = Vec::new();
        unsafe {
            let ptr = &mut list as *mut Vec<MonitorInfo> as isize;
            let _ = EnumDisplayMonitors(HDC::default(), None, Some(monitor_enum_cb), LPARAM(ptr));
        }
        list.sort_by(|a, b| b.is_primary.cmp(&a.is_primary).then(a.x.cmp(&b.x)));
        list
    }

    struct EnumDefViewState {
        workerw_owner: HWND,
    }

    unsafe extern "system" fn find_defview_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut EnumDefViewState);
        let cls = w_str("SHELLDLL_DefView");
        if let Ok(def_view) = FindWindowExW(hwnd, HWND::default(), PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !def_view.0.is_null() {
                st.workerw_owner = hwnd;
                return false.into();
            }
        }
        true.into()
    }

    pub fn current_progman_hwnd() -> isize {
        unsafe {
            let progman_cls = w_str("Progman");
            FindWindowW(PCWSTR(progman_cls.as_ptr()), PCWSTR::null())
                .map(|h| h.0 as isize)
                .unwrap_or(0)
        }
    }

    unsafe fn probe_existing_workerw_host(progman: HWND) -> Option<DesktopHost> {
        let defview_cls = w_str("SHELLDLL_DefView");
        let workerw_cls = w_str("WorkerW");

        let progman_defview =
            FindWindowExW(progman, HWND::default(), PCWSTR(defview_cls.as_ptr()), PCWSTR::null())
                .ok()
                .filter(|h| !h.0.is_null());

        let progman_workerw =
            FindWindowExW(progman, HWND::default(), PCWSTR(workerw_cls.as_ptr()), PCWSTR::null())
                .ok()
                .filter(|h| !h.0.is_null());

        if let (Some(def_view), Some(_workerw)) = (progman_defview, progman_workerw) {
            return Some(DesktopHost {
                kind: DesktopHostKind::RaisedDesktop,
                parent_hwnd: progman.0 as isize,
                insert_after_hwnd: def_view.0 as isize,
                progman_hwnd: progman.0 as isize,
            });
        }

        let mut state = EnumDefViewState {
            workerw_owner: HWND::default(),
        };
        let _ = EnumWindows(
            Some(find_defview_cb),
            LPARAM(&mut state as *mut EnumDefViewState as isize),
        );

        if !state.workerw_owner.0.is_null() {
            if let Ok(target_worker) = FindWindowExW(
                HWND::default(),
                state.workerw_owner,
                PCWSTR(workerw_cls.as_ptr()),
                PCWSTR::null(),
            ) {
                if !target_worker.0.is_null() {
                    return Some(DesktopHost {
                        kind: DesktopHostKind::LegacyWorkerW,
                        parent_hwnd: target_worker.0 as isize,
                        insert_after_hwnd: HWND_TOP.0 as isize,
                        progman_hwnd: progman.0 as isize,
                    });
                }
            }
        }

        None
    }

    pub fn detect_desktop_host() -> Option<DesktopHost> {
        unsafe {
            let progman_cls = w_str("Progman");
            let progman = FindWindowW(PCWSTR(progman_cls.as_ptr()), PCWSTR::null()).ok()?;
            if progman.0.is_null() {
                return None;
            }

            // First check without sending 0x052C so we avoid unnecessary Explorer spawns
            if let Some(host) = probe_existing_workerw_host(progman) {
                return Some(host);
            }

            let mut res: usize = 0;
            let _ = SendMessageTimeoutW(
                progman,
                0x052C,
                WPARAM(0x0D),
                LPARAM(0x1),
                SMTO_NORMAL,
                1000,
                Some(&mut res),
            );
            logger::log("Sent 0x052C (0x0D, 1) to Progman to initialize desktop WorkerW");

            if let Some(host) = probe_existing_workerw_host(progman) {
                return Some(host);
            }

            let _ = SendMessageTimeoutW(
                progman,
                0x052C,
                WPARAM(0),
                LPARAM(0),
                SMTO_NORMAL,
                1000,
                Some(&mut res),
            );
            logger::log("Sent 0x052C (0, 0) to Progman to initialize desktop WorkerW");

            if let Some(host) = probe_existing_workerw_host(progman) {
                return Some(host);
            }

            // Fallback: attach directly behind Progman's SHELLDLL_DefView if present
            let defview_cls = w_str("SHELLDLL_DefView");
            let progman_defview = FindWindowExW(
                progman,
                HWND::default(),
                PCWSTR(defview_cls.as_ptr()),
                PCWSTR::null(),
            )
            .ok()
            .filter(|h| !h.0.is_null());

            progman_defview.map(|def_view| DesktopHost {
                kind: DesktopHostKind::RaisedDesktop,
                parent_hwnd: progman.0 as isize,
                insert_after_hwnd: def_view.0 as isize,
                progman_hwnd: progman.0 as isize,
            })
        }
    }

    pub fn is_window_properly_embedded(raw_hwnd: isize, host: DesktopHost) -> bool {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let expected_parent = HWND(host.parent_hwnd as *mut c_void);
        unsafe {
            let Ok(actual_parent) = GetParent(hwnd) else {
                return false;
            };
            if actual_parent != expected_parent {
                return false;
            }
            match host.kind {
                DesktopHostKind::RaisedDesktop => {
                    let workerw_cls = w_str("WorkerW");
                    let progman_workerw = FindWindowExW(
                        expected_parent,
                        HWND::default(),
                        PCWSTR(workerw_cls.as_ptr()),
                        PCWSTR::null(),
                    )
                    .ok()
                    .filter(|h| !h.0.is_null())
                    .map(|h| h.0 as isize);

                    let mut children = Vec::new();
                    let mut child = GetWindow(expected_parent, GW_CHILD).unwrap_or_default();
                    while !child.0.is_null() {
                        children.push(child.0 as isize);
                        child = GetWindow(child, GW_HWNDNEXT).unwrap_or_default();
                    }

                    super::is_raised_desktop_z_order_valid(
                        &children,
                        raw_hwnd,
                        host.insert_after_hwnd,
                        progman_workerw,
                    )
                }
                DesktopHostKind::LegacyWorkerW => IsWindowVisible(expected_parent).as_bool(),
            }
        }
    }

    pub fn attach_window(
        raw_hwnd: isize,
        rect: (i32, i32, i32, i32),
        host: DesktopHost,
    ) -> Result<(), String> {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let parent = HWND(host.parent_hwnd as *mut c_void);
        let insert_after = HWND(host.insert_after_hwnd as *mut c_void);

        unsafe {
            // Strip every window chrome/border style cleanly before parenting
            let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            style &= !(WS_POPUP.0
                | WS_CAPTION.0
                | WS_THICKFRAME.0
                | WS_BORDER.0
                | WS_DLGFRAME.0
                | WS_MINIMIZEBOX.0
                | WS_MAXIMIZEBOX.0
                | WS_SYSMENU.0);
            style |= WS_CHILD.0 | WS_VISIBLE.0 | WS_CLIPCHILDREN.0 | WS_CLIPSIBLINGS.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);

            let mut ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            ex_style &= !(WS_EX_APPWINDOW.0
                | WS_EX_DLGMODALFRAME.0
                | WS_EX_CLIENTEDGE.0
                | WS_EX_STATICEDGE.0
                | WS_EX_WINDOWEDGE.0);
            ex_style |= WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0;
            if host.kind == DesktopHostKind::RaisedDesktop {
                ex_style |= WS_EX_LAYERED.0;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize);

            // Disable Windows 11 rounded corners and 1px DWM accent/white border
            let corner_pref = DWMWCP_DONOTROUND.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_pref as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let border_none = DWM_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border_none as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );

            if host.kind == DesktopHostKind::RaisedDesktop {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
                    .map_err(|e| format!("SetLayeredWindowAttributes failed: {e}"))?;
            }

            // CRITICAL: SetParent returns NULL (projected as Err in windows 0.58) when previous parent was NULL!
            SetLastError(ERROR_SUCCESS);
            let prev = SetParent(hwnd, parent);
            if prev.is_err() {
                let err = GetLastError();
                if err != ERROR_SUCCESS {
                    let msg = format!("SetParent failed with Win32 error: {:?}", err);
                    logger::log(&msg);
                    return Err(msg);
                }
            }

            let actual_parent = GetParent(hwnd).unwrap_or_default();
            logger::log(&format!(
                "Attached hwnd=0x{:X} to parent=0x{:X} (verified=0x{:X}) kind={:?} rect={:?}",
                raw_hwnd, host.parent_hwnd, actual_parent.0 as isize, host.kind, rect
            ));

            position_inside_parent(hwnd, parent, insert_after, rect)?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            sync_webview_layout(hwnd);
            Ok(())
        }
    }

    pub fn detach_window(raw_hwnd: isize) {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
            SetLastError(ERROR_SUCCESS);
            let _ = SetParent(hwnd, HWND::default());
        }
    }

    pub fn reposition_window(
        raw_hwnd: isize,
        rect: (i32, i32, i32, i32),
        host: DesktopHost,
    ) -> Result<(), String> {
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let parent = HWND(host.parent_hwnd as *mut c_void);
        let insert_after = HWND(host.insert_after_hwnd as *mut c_void);
        unsafe {
            let actual_parent = GetParent(hwnd).unwrap_or_default();
            if actual_parent != parent {
                return attach_window(raw_hwnd, rect, host);
            }
            position_inside_parent(hwnd, parent, insert_after, rect)?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            sync_webview_layout(hwnd);
            Ok(())
        }
    }

    unsafe fn position_inside_parent(
        hwnd: HWND,
        parent: HWND,
        insert_after: HWND,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), String> {
        let mut pt = POINT {
            x: rect.0,
            y: rect.1,
        };
        let (rel_x, rel_y) = if ScreenToClient(parent, &mut pt).as_bool() {
            (pt.x, pt.y)
        } else {
            let mut parent_rc = RECT::default();
            GetWindowRect(parent, &mut parent_rc)
                .map_err(|e| format!("GetWindowRect(parent) failed: {e}"))?;
            (rect.0 - parent_rc.left, rect.1 - parent_rc.top)
        };

        SetWindowPos(
            hwnd,
            insert_after,
            rel_x,
            rel_y,
            rect.2.max(1),
            rect.3.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        )
        .map_err(|e| format!("SetWindowPos failed: {e}"))
    }

    pub fn refresh_desktop_region(rect: (i32, i32, i32, i32)) {
        unsafe {
            let cls = w_str("Progman");
            if let Ok(progman) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !progman.0.is_null() {
                    let mut pt = POINT {
                        x: rect.0,
                        y: rect.1,
                    };
                    let (rx, ry) = if ScreenToClient(progman, &mut pt).as_bool() {
                        (pt.x, pt.y)
                    } else {
                        let mut prc = RECT::default();
                        let _ = GetWindowRect(progman, &mut prc);
                        (rect.0 - prc.left, rect.1 - prc.top)
                    };
                    let client_rect = RECT {
                        left: rx,
                        top: ry,
                        right: rx + rect.2.max(1),
                        bottom: ry + rect.3.max(1),
                    };
                    let _ = InvalidateRect(progman, Some(&client_rect), true);
                    let _ = RedrawWindow(
                        progman,
                        Some(&client_rect),
                        None,
                        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                    );
                }
            }
        }
    }

    pub fn refresh_system_desktop() {
        unsafe {
            let mut path_buf = [0u16; 512];
            if SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                path_buf.len() as u32,
                Some(path_buf.as_mut_ptr() as *mut c_void),
                Default::default(),
            )
            .is_ok()
            {
                let _ = SystemParametersInfoW(
                    SPI_SETDESKWALLPAPER,
                    0,
                    Some(path_buf.as_ptr() as *mut c_void),
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                );
            }
            let cls = w_str("Progman");
            if let Ok(progman) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                let _ = InvalidateRect(progman, None, true);
            }
            let _ = PWSTR::null();
        }
    }
}

pub fn ensure_dpi_awareness() {
    #[cfg(windows)]
    {
        win::ensure_dpi_awareness();
    }
}

pub fn get_window_client_screen_rect(raw_hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    {
        win::get_window_client_screen_rect(raw_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = raw_hwnd;
        None
    }
}

pub fn is_raised_desktop_z_order_valid(
    children_top_to_bottom: &[isize],
    target_hwnd: isize,
    defview_hwnd: isize,
    workerw_hwnd: Option<isize>,
) -> bool {
    let Some(ww) = workerw_hwnd else {
        return false;
    };
    let Some(def_idx) = children_top_to_bottom.iter().position(|&h| h == defview_hwnd) else {
        return false;
    };
    let Some(target_idx) = children_top_to_bottom.iter().position(|&h| h == target_hwnd) else {
        return false;
    };
    let Some(ww_idx) = children_top_to_bottom.iter().position(|&h| h == ww) else {
        return false;
    };
    def_idx < target_idx && target_idx < ww_idx
}

pub fn is_window_properly_embedded(raw_hwnd: isize, host: DesktopHost) -> bool {
    #[cfg(windows)]
    {
        win::is_window_properly_embedded(raw_hwnd, host)
    }
    #[cfg(not(windows))]
    {
        let _ = (raw_hwnd, host);
        true
    }
}

pub fn get_window_parent(raw_hwnd: isize) -> Option<isize> {
    #[cfg(windows)]
    {
        win::get_window_parent(raw_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = raw_hwnd;
        None
    }
}

pub fn get_window_scale_factor(raw_hwnd: isize) -> Option<f64> {
    #[cfg(windows)]
    {
        win::get_window_scale_factor(raw_hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = raw_hwnd;
        None
    }
}

pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    #[cfg(windows)]
    {
        win::enumerate_monitors()
    }
    #[cfg(not(windows))]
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

pub fn current_progman_hwnd() -> isize {
    #[cfg(windows)]
    {
        win::current_progman_hwnd()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn detect_desktop_host() -> Option<DesktopHost> {
    #[cfg(windows)]
    {
        win::detect_desktop_host()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn attach_window_to_desktop(
    raw_hwnd: isize,
    rect: (i32, i32, i32, i32),
    host: DesktopHost,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::attach_window(raw_hwnd, rect, host)
    }
    #[cfg(not(windows))]
    {
        let _ = (raw_hwnd, rect, host);
        Ok(())
    }
}

pub fn detach_window_from_desktop(raw_hwnd: isize) {
    #[cfg(windows)]
    {
        win::detach_window(raw_hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = raw_hwnd;
    }
}

pub fn reposition_window_in_desktop(
    raw_hwnd: isize,
    rect: (i32, i32, i32, i32),
    host: DesktopHost,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::reposition_window(raw_hwnd, rect, host)
    }
    #[cfg(not(windows))]
    {
        let _ = (raw_hwnd, rect, host);
        Ok(())
    }
}

pub fn refresh_desktop_region(rect: (i32, i32, i32, i32)) {
    #[cfg(windows)]
    {
        win::refresh_desktop_region(rect);
    }
    #[cfg(not(windows))]
    {
        let _ = rect;
    }
}

pub fn refresh_system_desktop() {
    #[cfg(windows)]
    {
        win::refresh_system_desktop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_at_least_one_valid_monitor() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty(), "Expected at least one monitor");
        for m in monitors {
            assert!(m.width > 0 && m.height > 0);
            assert!(m.scale_factor > 0.0);
        }
    }

    #[test]
    fn desktop_host_detection_does_not_panic() {
        let _host = detect_desktop_host();
    }

    #[test]
    fn raised_desktop_z_order_validation_requires_workerw_behind_target_and_defview_in_front() {
        let defview = 0x10142;
        let papyrus1 = 0xB069A;
        let papyrus2 = 0xB069B;
        let workerw = 0x4045C;

        // Valid single-window and multi-monitor orderings: [SHELLDLL_DefView, Papyrus..., WorkerW]
        assert!(is_raised_desktop_z_order_valid(
            &[defview, papyrus1, workerw],
            papyrus1,
            defview,
            Some(workerw)
        ));
        assert!(is_raised_desktop_z_order_valid(
            &[defview, papyrus1, papyrus2, workerw],
            papyrus1,
            defview,
            Some(workerw)
        ));
        assert!(is_raised_desktop_z_order_valid(
            &[defview, papyrus1, papyrus2, workerw],
            papyrus2,
            defview,
            Some(workerw)
        ));

        // Fresh Windows 11 26H2 boot before 0x052C: WorkerW does not exist
        assert!(!is_raised_desktop_z_order_valid(
            &[defview, papyrus1],
            papyrus1,
            defview,
            None
        ));

        // WorkerW spawned above Papyrus (occluding the wallpaper)
        assert!(!is_raised_desktop_z_order_valid(
            &[defview, workerw, papyrus1],
            papyrus1,
            defview,
            Some(workerw)
        ));

        // Papyrus placed above SHELLDLL_DefView (covering desktop icons)
        assert!(!is_raised_desktop_z_order_valid(
            &[papyrus1, defview, workerw],
            papyrus1,
            defview,
            Some(workerw)
        ));
    }
}
