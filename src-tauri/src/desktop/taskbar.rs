use std::sync::Arc;
use tauri::AppHandle;

use crate::models::{
    normalize_side_margin_pct, TaskbarLayout, TaskbarSettings, TaskbarStatus, TaskbarStyle,
};
use crate::state::AppState;

const PACKET_MAGIC_REQ: u32 = 0x5054_4231;
const PACKET_MAGIC_ACK: u32 = 0x5054_4232;
const PACKET_VERSION: u32 = 4;

pub const CMD_APPLY: u32 = 1;
pub const CMD_RESTORE: u32 = 2;
pub const CMD_PING: u32 = 3;
pub const CMD_UNLOAD: u32 = 4;

fn style_code(s: TaskbarStyle) -> u8 {
    match s {
        TaskbarStyle::Default => 0,
        TaskbarStyle::Solid => 1,
        TaskbarStyle::Acrylic => 2,
        TaskbarStyle::Blur => 3,
        TaskbarStyle::Transparent => 4,
    }
}

fn layout_code(l: TaskbarLayout) -> u8 {
    match l {
        TaskbarLayout::FullWidth => 0,
        TaskbarLayout::SplitDock => 1,
        TaskbarLayout::CompactBar => 2,
    }
}

pub fn parse_hex_rgb(hex: &str) -> (u8, u8, u8) {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return (r, g, b);
        }
    }
    (24, 22, 20)
}

pub fn encode_config_packet(
    settings: &TaskbarSettings,
    command: u32,
    host_pid: u32,
    primary_max: bool,
    secondary_max: bool,
) -> [u8; 40] {
    let mut buf = [0u8; 40];
    buf[0..4].copy_from_slice(&PACKET_MAGIC_REQ.to_le_bytes());
    buf[4..8].copy_from_slice(&PACKET_VERSION.to_le_bytes());
    buf[8..12].copy_from_slice(&command.to_le_bytes());
    buf[12..16].copy_from_slice(&host_pid.to_le_bytes());

    let (r, g, b) = parse_hex_rgb(&settings.tint_color);
    let opacity_u8 = (settings.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;

    buf[16] = u8::from(settings.enabled);
    buf[17] = style_code(settings.style);
    buf[18] = layout_code(settings.layout);
    buf[19] = u8::from(settings.show_border);
    buf[20] = u8::from(settings.apply_to_secondary);
    buf[21] = r;
    buf[22] = g;
    buf[23] = b;
    buf[24] = opacity_u8;
    buf[25] = settings.corner_radius.min(24) as u8;
    buf[26] = settings.bottom_margin.min(12) as u8;
    buf[27] = normalize_side_margin_pct(settings.side_margin) as u8;
    buf[28] = settings.dock_padding.clamp(4, 24) as u8;
    buf[29] = u8::from(settings.maximized_override_enabled);
    buf[30] = style_code(settings.maximized_style);
    buf[31] = u8::from(settings.maximized_full_width);
    buf[32] = u8::from(primary_max);
    buf[33] = u8::from(secondary_max);
    buf
}

pub fn decode_ack_packet(bytes: &[u8]) -> Option<(u32, u32, u32, u32)> {
    if bytes.len() < 20 {
        return None;
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    if magic != PACKET_MAGIC_ACK {
        return None;
    }
    let status = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let tracked = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let primary = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let secondary = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    Some((status, tracked, primary, secondary))
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::logger;
    use std::ffi::c_void;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use tauri::Emitter;
    use windows::core::{s, w, GUID, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{GetLastError, ERROR_FILE_NOT_FOUND, HWND};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Pipes::CallNamedPipeW;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

    const PIPE_NAME: PCWSTR = w!("\\\\.\\pipe\\PapyrusTaskbarTap_v4");
    const PIPE_NAME_V3: PCWSTR = w!("\\\\.\\pipe\\PapyrusTaskbarTap_v3");
    const PIPE_NAME_V2: PCWSTR = w!("\\\\.\\pipe\\PapyrusTaskbarTap_v2");
    const PIPE_NAME_V1: PCWSTR = w!("\\\\.\\pipe\\PapyrusTaskbarTap");

    // {AB6F9E74-CD50-424B-BE81-5F740C3D9066}
    const CLSID_PAPYRUS_TASKBAR_TAP: GUID = GUID::from_values(
        0xab6f_9e74,
        0xcd50,
        0x424b,
        [0xbe, 0x81, 0x5f, 0x74, 0x0c, 0x3d, 0x90, 0x66],
    );

    static SYNC_MUTEX: Mutex<()> = Mutex::new(());
    static LEGACY_CLEANED_UP: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    fn send_legacy_handoff(pipe: PCWSTR, proto_version: u32, cmd: u32) {
        let mut pkt = [0u8; 40];
        pkt[0..4].copy_from_slice(&PACKET_MAGIC_REQ.to_le_bytes());
        pkt[4..8].copy_from_slice(&proto_version.to_le_bytes());
        pkt[8..12].copy_from_slice(&cmd.to_le_bytes());
        pkt[12..16].copy_from_slice(&std::process::id().to_le_bytes());
        let mut resp = [0u8; 20];
        let mut bytes_read = 0u32;
        let _ = unsafe {
            CallNamedPipeW(
                pipe,
                Some(pkt.as_ptr() as *const c_void),
                pkt.len() as u32,
                Some(resp.as_mut_ptr() as *mut c_void),
                resp.len() as u32,
                &mut bytes_read,
                150,
            )
        };
    }

    fn restore_legacy_taps_if_loaded() {
        if LEGACY_CLEANED_UP.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        send_legacy_handoff(PIPE_NAME_V1, 1, CMD_RESTORE);
        send_legacy_handoff(PIPE_NAME_V2, 2, CMD_UNLOAD);
        send_legacy_handoff(PIPE_NAME_V3, 3, CMD_UNLOAD);
    }

    type InitXamlDiagnosticsExFn = unsafe extern "system" fn(
        end_point_name: PCWSTR,
        pid: u32,
        wsz_dll_xaml_diagnostics: PCWSTR,
        wsz_tap_dll_name: PCWSTR,
        tap_clsid: *const GUID,
        wsz_initialization_data: PCWSTR,
    ) -> HRESULT;

    fn fnv1a_64(bytes: &[u8]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    fn resolve_tap_dll_source(resource_dir: Option<&Path>) -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Some(res) = resource_dir {
            candidates.push(res.join("resources").join("papyrus_taskbar_tap.dll"));
            candidates.push(res.join("papyrus_taskbar_tap.dll"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("resources").join("papyrus_taskbar_tap.dll"));
                candidates.push(dir.join("papyrus_taskbar_tap.dll"));
            }
        }
        let manifest_dll = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("papyrus_taskbar_tap.dll");
        candidates.push(manifest_dll);

        candidates.into_iter().find(|p| p.is_file())
    }

    fn stage_tap_dll(data_dir: &Path, source: &Path) -> Result<PathBuf, String> {
        let src_bytes = fs::read(source)
            .map_err(|e| format!("Failed reading taskbar TAP DLL '{}': {e}", source.display()))?;
        let hash = fnv1a_64(&src_bytes);

        let stage_dir = data_dir.join("taskbar");
        fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("Failed creating taskbar staging dir: {e}"))?;

        let primary_dest = stage_dir.join("papyrus_taskbar_tap.dll");
        if primary_dest.is_file() {
            if let Ok(existing) = fs::read(&primary_dest) {
                if fnv1a_64(&existing) == hash {
                    return Ok(primary_dest);
                }
            }
        }

        if fs::write(&primary_dest, &src_bytes).is_ok() {
            return Ok(primary_dest);
        }

        // Explorer may still hold an open mapping to the primary filename; stage versioned copy.
        let versioned = stage_dir.join(format!("papyrus_taskbar_tap_{hash:016x}.dll"));
        if !versioned.is_file() {
            fs::write(&versioned, &src_bytes)
                .map_err(|e| format!("Failed staging taskbar TAP DLL: {e}"))?;
        }
        Ok(versioned)
    }

    pub fn send_packet(packet: &[u8; 40]) -> Result<(u32, u32, u32, u32), u32> {
        let mut resp = [0u8; 20];
        let mut bytes_read = 0u32;
        let ok = unsafe {
            CallNamedPipeW(
                PIPE_NAME,
                Some(packet.as_ptr() as *const c_void),
                packet.len() as u32,
                Some(resp.as_mut_ptr() as *mut c_void),
                resp.len() as u32,
                &mut bytes_read,
                1500,
            )
        };
        if !ok.as_bool() {
            let err = unsafe { GetLastError().0 };
            return Err(err);
        }
        decode_ack_packet(&resp[..bytes_read as usize]).ok_or(13u32)
    }

    fn find_explorer_tray_pid() -> Option<u32> {
        let tray = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
        if tray == HWND::default() {
            return None;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(tray, Some(&mut pid));
        }
        (pid != 0).then_some(pid)
    }

    fn inject_tap_dll(dll_path: &Path) -> Result<(), String> {
        let explorer_pid = find_explorer_tray_pid()
            .ok_or_else(|| "Windows Explorer taskbar window was not found.".to_string())?;

        let h_xaml = unsafe { LoadLibraryW(w!("Windows.UI.Xaml.dll")) }
            .map_err(|e| format!("Failed loading Windows.UI.Xaml.dll: {e}"))?;

        let proc_addr = unsafe { GetProcAddress(h_xaml, s!("InitializeXamlDiagnosticsEx")) }
            .ok_or_else(|| "InitializeXamlDiagnosticsEx export not found in Windows.UI.Xaml.dll".to_string())?;
        let init_fn: InitXamlDiagnosticsExFn = unsafe { std::mem::transmute(proc_addr) };

        let dll_wide: Vec<u16> = dll_path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let init_data_str = format!("pid={}", std::process::id());
        let init_data_wide: Vec<u16> = init_data_str
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let mut last_hr = HRESULT(0);
        let mut succeeded = false;
        for idx in 1..=16 {
            let endpoint_str = format!("VisualDiagConnection{idx}");
            let endpoint_wide: Vec<u16> = endpoint_str
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let hr = unsafe {
                init_fn(
                    PCWSTR(endpoint_wide.as_ptr()),
                    explorer_pid,
                    PCWSTR::null(),
                    PCWSTR(dll_wide.as_ptr()),
                    &CLSID_PAPYRUS_TASKBAR_TAP,
                    PCWSTR(init_data_wide.as_ptr()),
                )
            };
            last_hr = hr;
            if hr.is_ok() {
                logger::log(&format!(
                    "Taskbar TAP injected via {endpoint_str} into explorer.exe (pid={explorer_pid})"
                ));
                succeeded = true;
                break;
            }
        }

        if !succeeded {
            let code = last_hr.0 as u32;
            let hint = if code == 0x8007_0490 {
                "Another taskbar customization tool (e.g. TranslucentTB or Windhawk) may already own XAML Diagnostics."
            } else {
                "Windows Explorer rejected XAML Diagnostics attachment."
            };
            return Err(format!(
                "XAML Diagnostics unavailable (0x{code:08X}). {hint}"
            ));
        }

        // Wait up to 1500ms for the in-process Named Pipe server to bind
        let ping = encode_config_packet(
            &TaskbarSettings::default(),
            CMD_PING,
            std::process::id(),
            false,
            false,
        );
        for _ in 0..20 {
            if send_packet(&ping).is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(75));
        }

        Err("Taskbar TAP loaded into Explorer but pipe handshake timed out.".to_string())
    }

    pub fn sync_taskbar_impl(
        app: &AppHandle,
        state: &Arc<AppState>,
        override_settings: Option<&TaskbarSettings>,
    ) -> TaskbarStatus {
        let _guard = SYNC_MUTEX.lock().ok();
        restore_legacy_taps_if_loaded();

        let tb = match override_settings {
            Some(s) => s.clone(),
            None => state
                .settings
                .read()
                .map(|s| s.taskbar.clone())
                .unwrap_or_default(),
        };

        let (primary_max, secondary_max) = if tb.enabled && tb.maximized_override_enabled {
            let mons = state
                .monitors
                .read()
                .map(|m| m.clone())
                .unwrap_or_default();
            let (p, s) = crate::desktop::power_guard::detect_maximized_monitors(&mons);
            state
                .taskbar_primary_maximized
                .store(p, std::sync::atomic::Ordering::Relaxed);
            state
                .taskbar_secondary_maximized
                .store(s, std::sync::atomic::Ordering::Relaxed);
            (p, s)
        } else {
            (
                state
                    .taskbar_primary_maximized
                    .load(std::sync::atomic::Ordering::Relaxed),
                state
                    .taskbar_secondary_maximized
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
        };
        let pid = std::process::id();

        let status = if !tb.enabled {
            let pkt = encode_config_packet(&tb, CMD_RESTORE, pid, primary_max, secondary_max);
            let _ = send_packet(&pkt);
            TaskbarStatus {
                active: false,
                connected: false,
                tracked_frames: 0,
                message: None,
            }
        } else {
            let pkt = encode_config_packet(&tb, CMD_APPLY, pid, primary_max, secondary_max);
            let mut result = send_packet(&pkt);

            if let Err(err) = result {
                if err == ERROR_FILE_NOT_FOUND.0 {
                    let res_dir = state
                        .taskbar_resource_dir
                        .read()
                        .ok()
                        .and_then(|g| g.clone());
                    match resolve_tap_dll_source(res_dir.as_deref()) {
                        None => {
                            result = Err(u32::MAX);
                            logger::log("Taskbar TAP DLL not found in resources or manifest");
                        }
                        Some(src) => match stage_tap_dll(&state.data_dir, &src) {
                            Err(e) => {
                                logger::log(&e);
                                let st = TaskbarStatus {
                                    active: false,
                                    connected: false,
                                    tracked_frames: 0,
                                    message: Some(e),
                                };
                                update_and_emit(app, state, &st);
                                return st;
                            }
                            Ok(staged) => {
                                if let Err(inject_err) = inject_tap_dll(&staged) {
                                    logger::log(&format!("Taskbar TAP inject error: {inject_err}"));
                                    let st = TaskbarStatus {
                                        active: false,
                                        connected: false,
                                        tracked_frames: 0,
                                        message: Some(inject_err),
                                    };
                                    update_and_emit(app, state, &st);
                                    return st;
                                }
                                result = send_packet(&pkt);
                            }
                        },
                    }
                }
            }

            match result {
                Ok((_, tracked, _, _)) => TaskbarStatus {
                    active: true,
                    connected: true,
                    tracked_frames: tracked,
                    message: None,
                },
                Err(u32::MAX) => TaskbarStatus {
                    active: false,
                    connected: false,
                    tracked_frames: 0,
                    message: Some("Taskbar styling helper DLL missing from installation.".to_string()),
                },
                Err(code) => TaskbarStatus {
                    active: false,
                    connected: false,
                    tracked_frames: 0,
                    message: Some(format!("Taskbar communication failed (Win32 error {code}).")),
                },
            }
        };

        update_and_emit(app, state, &status);
        status
    }

    pub fn restore_default_impl(_state: &Arc<AppState>) {
        let pkt = encode_config_packet(
            &TaskbarSettings::default(),
            CMD_RESTORE,
            std::process::id(),
            false,
            false,
        );
        let _ = send_packet(&pkt);
    }

    fn update_and_emit(app: &AppHandle, state: &Arc<AppState>, status: &TaskbarStatus) {
        if let Ok(mut guard) = state.taskbar_status.write() {
            if *guard == *status {
                return;
            }
            *guard = status.clone();
        }
        let _ = app.emit("papyrus://runtime-status", state.runtime_status());
    }
}

pub fn sync_taskbar(
    app: &AppHandle,
    state: &Arc<AppState>,
    override_settings: Option<&TaskbarSettings>,
) -> TaskbarStatus {
    #[cfg(windows)]
    {
        return imp::sync_taskbar_impl(app, state, override_settings);
    }

    #[cfg(not(windows))]
    {
        let _ = (app, state, override_settings);
        TaskbarStatus {
            active: false,
            connected: false,
            tracked_frames: 0,
            message: Some("Taskbar customization is supported only on Windows.".to_string()),
        }
    }
}

pub fn restore_default(state: &Arc<AppState>) {
    #[cfg(windows)]
    imp::restore_default_impl(state);
    #[cfg(not(windows))]
    let _ = state;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_rgb_parser_handles_valid_and_fallback() {
        assert_eq!(parse_hex_rgb("#FF8800"), (255, 136, 0));
        assert_eq!(parse_hex_rgb("0f172a"), (15, 23, 42));
        assert_eq!(parse_hex_rgb("bad"), (24, 22, 20));
        assert_eq!(parse_hex_rgb("#ZZZZZZ"), (24, 22, 20));
    }

    #[test]
    fn binary_packet_encoding_and_ack_decoding_roundtrip() {
        let mut s = TaskbarSettings::default();
        s.enabled = true;
        s.style = TaskbarStyle::Blur;
        s.layout = TaskbarLayout::SplitDock;
        s.tint_color = "#123456".into();
        s.opacity = 0.5;
        s.corner_radius = 18;
        s.bottom_margin = 6;
        s.side_margin = 14;
        s.dock_padding = 14;
        s.show_border = false;
        s.apply_to_secondary = true;
        s.maximized_override_enabled = true;
        s.maximized_style = TaskbarStyle::Solid;
        s.maximized_full_width = true;

        let pkt = encode_config_packet(&s, CMD_APPLY, 4242, true, false);
        assert_eq!(pkt.len(), 40);
        assert_eq!(&pkt[0..4], &PACKET_MAGIC_REQ.to_le_bytes());
        assert_eq!(&pkt[4..8], &PACKET_VERSION.to_le_bytes());
        assert_eq!(&pkt[8..12], &CMD_APPLY.to_le_bytes());
        assert_eq!(&pkt[12..16], &4242u32.to_le_bytes());
        assert_eq!(pkt[16], 1); // enabled
        assert_eq!(pkt[17], 3); // blur
        assert_eq!(pkt[18], 1); // split_dock
        assert_eq!(pkt[19], 0); // show_border=false
        assert_eq!(pkt[20], 1); // apply_to_secondary=true
        assert_eq!((pkt[21], pkt[22], pkt[23]), (0x12, 0x34, 0x56));
        assert_eq!(pkt[24], 128); // 0.5 * 255 rounded
        assert_eq!(pkt[25], 18);
        assert_eq!(pkt[26], 6);
        assert_eq!(pkt[27], 14);
        assert_eq!(pkt[28], 14);
        assert_eq!(pkt[29], 1);
        assert_eq!(pkt[30], 1); // solid
        assert_eq!(pkt[31], 1); // maximized_full_width
        assert_eq!(pkt[32], 1); // primary_max
        assert_eq!(pkt[33], 0); // secondary_max

        let mut ack = [0u8; 20];
        ack[0..4].copy_from_slice(&PACKET_MAGIC_ACK.to_le_bytes());
        ack[4..8].copy_from_slice(&0u32.to_le_bytes());
        ack[8..12].copy_from_slice(&2u32.to_le_bytes());
        ack[12..16].copy_from_slice(&1u32.to_le_bytes());
        ack[16..20].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(decode_ack_packet(&ack), Some((0, 2, 1, 1)));
    }
}
