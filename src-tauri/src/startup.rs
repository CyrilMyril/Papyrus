#[cfg(windows)]
mod win_startup {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, REG_VALUE_TYPE,
    };

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "Papyrus";

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_enabled() -> bool {
        unsafe {
            let subkey = to_wide(RUN_SUBKEY);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            ) != ERROR_SUCCESS
            {
                return false;
            }
            let val_name = to_wide(VALUE_NAME);
            let mut val_type = REG_VALUE_TYPE::default();
            let mut size = 0u32;
            let status = RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut val_type),
                None,
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            status == ERROR_SUCCESS && size > 0
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        unsafe {
            let subkey = to_wide(RUN_SUBKEY);
            let mut hkey = HKEY::default();
            let open_res = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_WRITE,
                &mut hkey,
            );
            if open_res != ERROR_SUCCESS {
                return Err(format!("Failed to open Run registry key: {:?}", open_res));
            }
            let val_name = to_wide(VALUE_NAME);
            let res = if enabled {
                let exe = std::env::current_exe()
                    .map_err(|e| format!("Could not resolve executable path: {e}"))?;
                let cmd = format!("\"{}\" --minimized", exe.display());
                let wide_cmd = to_wide(&cmd);
                let byte_len = wide_cmd.len() * std::mem::size_of::<u16>();
                let bytes = std::slice::from_raw_parts(wide_cmd.as_ptr() as *const u8, byte_len);
                RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes))
            } else {
                let del_res = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
                // Treat missing value as already disabled
                let _ = PWSTR::null();
                if del_res.0 == 2 {
                    ERROR_SUCCESS
                } else {
                    del_res
                }
            };
            let _ = RegCloseKey(hkey);
            if res != ERROR_SUCCESS {
                return Err(format!("Failed to update startup registry value: {:?}", res));
            }
            Ok(())
        }
    }
}

pub fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn build_launch_agent_plist(exe_path: &str) -> String {
    let escaped = xml_escape(exe_path);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>app.papyrus.wallpaper</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
        <string>--minimized</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
    )
}

#[cfg(target_os = "macos")]
mod mac_startup {
    use super::build_launch_agent_plist;
    use std::fs;
    use std::path::PathBuf;

    fn plist_path() -> Option<PathBuf> {
        dirs::home_dir().map(|h| {
            h.join("Library")
                .join("LaunchAgents")
                .join("app.papyrus.wallpaper.plist")
        })
    }

    pub fn is_enabled() -> bool {
        plist_path().is_some_and(|p| p.is_file())
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let path = plist_path()
            .ok_or_else(|| "Could not resolve home directory for LaunchAgents.".to_string())?;
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed creating LaunchAgents directory: {e}"))?;
            }
            let exe = std::env::current_exe()
                .map_err(|e| format!("Could not resolve executable path: {e}"))?;
            let content = build_launch_agent_plist(&exe.to_string_lossy());
            fs::write(&path, content)
                .map_err(|e| format!("Failed writing LaunchAgent plist: {e}"))?;
        } else if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| format!("Failed removing LaunchAgent plist: {e}"))?;
        }
        Ok(())
    }
}

pub fn is_startup_enabled() -> bool {
    #[cfg(windows)]
    {
        win_startup::is_enabled()
    }
    #[cfg(target_os = "macos")]
    {
        mac_startup::is_enabled()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        false
    }
}

pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_startup::set_enabled(enabled)
    }
    #[cfg(target_os = "macos")]
    {
        mac_startup::set_enabled(enabled)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = enabled;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_launch_agent_plist_with_xml_escaping() {
        let plist = build_launch_agent_plist(
            "/Applications/Papyrus & Friends/Papyrus.app/Contents/MacOS/Papyrus",
        );
        assert!(plist.contains("<string>app.papyrus.wallpaper</string>"));
        assert!(plist.contains(
            "<string>/Applications/Papyrus &amp; Friends/Papyrus.app/Contents/MacOS/Papyrus</string>"
        ));
        assert!(plist.contains("<string>--minimized</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>\n    <true/>"));
        assert!(plist.contains("<key>ProcessType</key>\n    <string>Interactive</string>"));
    }
}
