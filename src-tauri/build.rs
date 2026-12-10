use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

fn latest_mtime(paths: &[&Path]) -> Option<SystemTime> {
    paths
        .iter()
        .filter_map(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
        .max()
}

fn find_vcvars64() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat",
        r"C:\Program Files\Microsoft Visual Studio\2022\Enterprise\VC\Auxiliary\Build\vcvars64.bat",
        r"C:\Program Files\Microsoft Visual Studio\2022\Professional\VC\Auxiliary\Build\vcvars64.bat",
        r"C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat",
        r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat",
    ];
    for p in candidates {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Some(path);
        }
    }

    let vswhere = PathBuf::from(
        r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe",
    );
    if vswhere.is_file() {
        if let Ok(out) = Command::new(&vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ])
            .output()
        {
            let base = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !base.is_empty() {
                let vc = PathBuf::from(base).join(r"VC\Auxiliary\Build\vcvars64.bat");
                if vc.is_file() {
                    return Some(vc);
                }
            }
        }
    }
    None
}

fn build_taskbar_tap_dll() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let tap_dir = manifest_dir.join("taskbar-tap");
    let cpp = tap_dir.join("tap.cpp");
    let header = tap_dir.join("protocol.h");
    let def = tap_dir.join("exports.def");

    println!("cargo:rerun-if-changed={}", cpp.display());
    println!("cargo:rerun-if-changed={}", header.display());
    println!("cargo:rerun-if-changed={}", def.display());

    let res_dir = manifest_dir.join("resources");
    let out_dll = res_dir.join("papyrus_taskbar_tap.dll");
    let _ = fs::create_dir_all(&res_dir);

    let needs_rebuild = match (
        fs::metadata(&out_dll).and_then(|m| m.modified()).ok(),
        latest_mtime(&[&cpp, &header, &def]),
    ) {
        (Some(dll_t), Some(src_t)) => src_t > dll_t,
        (None, _) => true,
        _ => false,
    };

    if !needs_rebuild {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let obj_path = out_dir.join("papyrus_tap.obj");
    let implib_path = out_dir.join("papyrus_tap.lib");

    let cl_available = env::var_os("VCToolsInstallDir").is_some();
    let output = if cl_available {
        Command::new("cl")
            .args([
                "/nologo",
                "/std:c++20",
                "/EHsc",
                "/O2",
                "/MT",
                "/LD",
                "/W3",
                "/DUNICODE",
                "/D_UNICODE",
            ])
            .arg(&cpp)
            .arg(format!("/Fo{}", obj_path.display()))
            .args([
                "/link",
                &format!("/DEF:{}", def.display()),
                &format!("/OUT:{}", out_dll.display()),
                &format!("/IMPLIB:{}", implib_path.display()),
                "windowsapp.lib",
                "ole32.lib",
                "oleaut32.lib",
                "user32.lib",
                "advapi32.lib",
                "shell32.lib",
            ])
            .output()
    } else if let Some(vcvars) = find_vcvars64() {
        // Write a temporary .cmd script to avoid Windows CreateProcess backslash-quote escaping in cmd /c strings.
        let bat_path = out_dir.join("build_tap.cmd");
        let bat_body = format!(
            "@echo off\r\ncall \"{}\" >nul || exit /b 1\r\ncl /nologo /std:c++20 /EHsc /O2 /MT /LD /W3 /DUNICODE /D_UNICODE \"{}\" /Fo\"{}\" /link /DEF:\"{}\" /OUT:\"{}\" /IMPLIB:\"{}\" windowsapp.lib ole32.lib oleaut32.lib user32.lib advapi32.lib shell32.lib || exit /b 1\r\n",
            vcvars.display(),
            cpp.display(),
            obj_path.display(),
            def.display(),
            out_dll.display(),
            implib_path.display()
        );
        fs::write(&bat_path, bat_body).expect("Failed writing build_tap.cmd");
        Command::new("cmd").args(["/c", &bat_path.to_string_lossy()]).output()
    } else {
        panic!("Cannot locate MSVC vcvars64.bat or cl.exe to compile papyrus_taskbar_tap.dll");
    };

    match output {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            panic!(
                "papyrus_taskbar_tap.dll compilation failed (exit {:?})\n--- stdout ---\n{}\n--- stderr ---\n{}",
                out.status.code(),
                stdout,
                stderr
            );
        }
        Err(e) => panic!("Failed launching MSVC compiler for papyrus_taskbar_tap.dll: {e}"),
    }
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        build_taskbar_tap_dll();
    }
    tauri_build::build()
}
