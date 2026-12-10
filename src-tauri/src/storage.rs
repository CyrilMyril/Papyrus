use chrono::Utc;
use serde::Deserialize;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

use crate::models::{
    AddBundleRequest, AddMediaRequest, AddWebUrlRequest, AppSettings, CapabilityTag,
    SensorSnapshot, WallpaperItem, WallpaperSettings, WallpaperType,
};

#[derive(Debug, Deserialize)]
struct BuiltinManifest {
    id: String,
    name: String,
    author: Option<String>,
    description: Option<String>,
    #[serde(default)]
    capabilities: Vec<CapabilityTag>,
    #[serde(default = "default_entry")]
    entry: String,
    thumbnail: Option<String>,
}

fn default_entry() -> String {
    "index.html".to_string()
}

pub fn resolve_data_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Papyrus")
}

pub fn ensure_dirs(data_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(data_dir)?;
    fs::create_dir_all(data_dir.join("wallpapers"))?;
    fs::create_dir_all(data_dir.join("thumbnails"))?;
    fs::create_dir_all(data_dir.join("builtin"))?;
    Ok(())
}

pub fn load_settings(data_dir: &Path) -> AppSettings {
    let path = data_dir.join("settings.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&raw) {
            parsed.taskbar.side_margin =
                crate::models::normalize_side_margin_pct(parsed.taskbar.side_margin);
            return parsed;
        }
    }
    AppSettings::default()
}

pub fn save_settings(data_dir: &Path, settings: &AppSettings) -> Result<(), String> {
    atomic_write_json(&data_dir.join("settings.json"), settings)
}

pub fn load_library(data_dir: &Path) -> Vec<WallpaperItem> {
    let path = data_dir.join("library.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<Vec<WallpaperItem>>(&raw) {
            return parsed;
        }
    }
    Vec::new()
}

pub fn save_library(data_dir: &Path, items: &[WallpaperItem]) -> Result<(), String> {
    atomic_write_json(&data_dir.join("library.json"), &items)
}

pub fn load_sensors(data_dir: &Path) -> SensorSnapshot {
    let path = data_dir.join("sensors.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<SensorSnapshot>(&raw) {
            return parsed;
        }
    }
    SensorSnapshot::default()
}

pub fn save_sensors(data_dir: &Path, sensors: &SensorSnapshot) -> Result<(), String> {
    atomic_write_json(&data_dir.join("sensors.json"), sensors)
}

fn atomic_write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json =
        serde_json::to_string_pretty(value).map_err(|e| format!("JSON serialize error: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("Failed writing temp file: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| format!("Failed committing JSON file: {e}"))?;
    Ok(())
}

pub fn resolve_wallpaper_path(data_dir: &Path, stored: &str) -> PathBuf {
    let p = PathBuf::from(stored);
    if p.is_absolute() {
        p
    } else {
        data_dir.join(p)
    }
}

pub fn find_builtin_source_dir(resource_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(res) = resource_dir {
        candidates.push(res.join("wallpapers-builtin"));
        candidates.push(res.join("_up_").join("wallpapers-builtin"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("wallpapers-builtin"));
            candidates.push(dir.join("resources").join("wallpapers-builtin"));
            if let Some(contents_dir) = dir.parent() {
                candidates.push(contents_dir.join("Resources").join("wallpapers-builtin"));
                candidates.push(
                    contents_dir
                        .join("Resources")
                        .join("_up_")
                        .join("wallpapers-builtin"),
                );
            }
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("wallpapers-builtin"));
    candidates.into_iter().find(|p| p.is_dir())
}

pub fn seed_builtin_wallpapers(
    data_dir: &Path,
    library: &mut Vec<WallpaperItem>,
    resource_dir: Option<&Path>,
) {
    let Some(src_root) = find_builtin_source_dir(resource_dir) else {
        return;
    };

    let Ok(entries) = fs::read_dir(&src_root) else {
        return;
    };

    let mut src_dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    src_dirs.sort();

    let mut changed = false;
    for src_dir in src_dirs {
        let manifest_path = src_dir.join("papyrus.json");
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<BuiltinManifest>(&raw) else {
            continue;
        };

        let folder_name = src_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&manifest.id);
        let dest_dir = data_dir.join("builtin").join(folder_name);
        if copy_dir_recursive(&src_dir, &dest_dir).is_err() {
            continue;
        }

        let entry_rel = format!("builtin/{}/{}", folder_name, manifest.entry);
        let thumb_rel = manifest
            .thumbnail
            .as_ref()
            .map(|t| format!("builtin/{}/{}", folder_name, t));

        if let Some(existing) = library.iter_mut().find(|w| w.id == manifest.id) {
            existing.entry_path = entry_rel;
            existing.thumbnail_path = thumb_rel;
            existing.capabilities = manifest.capabilities;
            existing.description = manifest.description;
            existing.builtin = true;
        } else {
            library.push(WallpaperItem {
                id: manifest.id,
                name: manifest.name,
                author: manifest.author,
                source_url: None,
                description: manifest.description,
                wallpaper_type: WallpaperType::HtmlBundle,
                entry_path: entry_rel,
                thumbnail_path: thumb_rel,
                capabilities: manifest.capabilities,
                favorite: false,
                builtin: true,
                copied_to_library: true,
                created_at: Utc::now().timestamp(),
                last_used_at: None,
                settings: WallpaperSettings::default(),
            });
            changed = true;
        }
    }

    if changed || !data_dir.join("library.json").exists() {
        let _ = save_library(data_dir, library);
    }
}

pub fn import_media_file(
    data_dir: &Path,
    req: AddMediaRequest,
) -> Result<WallpaperItem, String> {
    let src = PathBuf::from(&req.path);
    if !src.is_file() {
        return Err("Selected media file does not exist.".to_string());
    }

    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let wallpaper_type = match ext.as_str() {
        "mp4" | "webm" | "mov" | "m4v" => WallpaperType::Video,
        "gif" | "webp" => WallpaperType::AnimatedImage,
        "png" | "jpg" | "jpeg" | "bmp" | "avif" | "svg" => WallpaperType::Image,
        _ => {
            return Err(format!(
                "Unsupported media extension '.{ext}'. Supported: MP4, WebM, MOV, M4V, GIF, WebP, PNG, JPG, BMP, AVIF, SVG."
            ))
        }
    };

    let id = Uuid::new_v4().to_string();
    let default_name = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled Wallpaper")
        .to_string();
    let name = req
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or(default_name);

    let entry_path = if req.copy_to_library {
        let dest_rel = format!("wallpapers/{id}.{ext}");
        let dest_abs = data_dir.join(&dest_rel);
        fs::copy(&src, &dest_abs)
            .map_err(|e| format!("Failed copying media file into library: {e}"))?;
        dest_rel
    } else {
        src.to_string_lossy().to_string()
    };

    let thumbnail_path = match wallpaper_type {
        WallpaperType::Image | WallpaperType::AnimatedImage => Some(entry_path.clone()),
        _ => None,
    };

    Ok(WallpaperItem {
        id,
        name,
        author: req.author.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()),
        source_url: None,
        description: None,
        wallpaper_type,
        entry_path,
        thumbnail_path,
        capabilities: Vec::new(),
        favorite: false,
        builtin: false,
        copied_to_library: req.copy_to_library,
        created_at: Utc::now().timestamp(),
        last_used_at: None,
        settings: WallpaperSettings::default(),
    })
}

pub fn import_html_bundle(
    data_dir: &Path,
    req: AddBundleRequest,
) -> Result<WallpaperItem, String> {
    let src = PathBuf::from(&req.path);
    if !src.exists() {
        return Err("Selected bundle path does not exist.".to_string());
    }

    let id = Uuid::new_v4().to_string();
    let dest_rel_dir = format!("wallpapers/{id}");
    let dest_abs_dir = data_dir.join(&dest_rel_dir);
    fs::create_dir_all(&dest_abs_dir)
        .map_err(|e| format!("Failed creating bundle directory: {e}"))?;

    let import_res: Result<(), String> = if src.is_dir() {
        copy_dir_recursive(&src, &dest_abs_dir)
    } else if src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("zip"))
        .unwrap_or(false)
    {
        extract_zip_safely(&src, &dest_abs_dir)
    } else if src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("html") || s.eq_ignore_ascii_case("htm"))
        .unwrap_or(false)
    {
        let file_name = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("index.html");
        fs::copy(&src, dest_abs_dir.join(file_name))
            .map(|_| ())
            .map_err(|e| format!("Failed copying HTML file: {e}"))
    } else {
        Err("Bundle must be a folder, .zip archive, or .html file.".to_string())
    };

    if let Err(err) = import_res {
        let _ = fs::remove_dir_all(&dest_abs_dir);
        return Err(err);
    }

    // Flatten single nested root directory from zip archives if needed
    flatten_single_subdir(&dest_abs_dir);

    let manifest = fs::read_to_string(dest_abs_dir.join("papyrus.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<BuiltinManifest>(&raw).ok());

    let entry_rel_file = manifest
        .as_ref()
        .map(|m| m.entry.clone())
        .filter(|e| dest_abs_dir.join(e).is_file())
        .or_else(|| find_entry_html(&dest_abs_dir))
        .ok_or_else(|| {
            let _ = fs::remove_dir_all(&dest_abs_dir);
            "No index.html or .html entry file found in the bundle.".to_string()
        })?;

    let detected_caps = detect_capabilities_in_dir(&dest_abs_dir);
    let mut caps = if !req.capabilities.is_empty() {
        req.capabilities
    } else if let Some(m) = &manifest {
        if m.capabilities.is_empty() {
            detected_caps
        } else {
            m.capabilities.clone()
        }
    } else {
        detected_caps
    };
    caps.sort_by_key(|c| format!("{c:?}"));
    caps.dedup();

    let default_name = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Interactive Wallpaper")
        .to_string();

    let name = req
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| manifest.as_ref().map(|m| m.name.clone()))
        .unwrap_or(default_name);

    let author = req
        .author
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .or_else(|| manifest.as_ref().and_then(|m| m.author.clone()));

    let description = req
        .description
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
        .or_else(|| manifest.as_ref().and_then(|m| m.description.clone()));

    let thumb = manifest
        .as_ref()
        .and_then(|m| m.thumbnail.as_ref())
        .filter(|t| dest_abs_dir.join(t).is_file())
        .map(|t| format!("{dest_rel_dir}/{t}"));

    Ok(WallpaperItem {
        id,
        name,
        author,
        source_url: req.source_url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()),
        description,
        wallpaper_type: WallpaperType::HtmlBundle,
        entry_path: format!("{dest_rel_dir}/{}", entry_rel_file.replace('\\', "/")),
        thumbnail_path: thumb,
        capabilities: caps,
        favorite: false,
        builtin: false,
        copied_to_library: true,
        created_at: Utc::now().timestamp(),
        last_used_at: None,
        settings: WallpaperSettings::default(),
    })
}

pub fn import_web_url(req: AddWebUrlRequest) -> Result<WallpaperItem, String> {
    let url = req.url.trim().to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Web wallpaper URL must start with https:// or http://".to_string());
    }

    let host_fallback = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or("Web Wallpaper")
        .to_string();

    let name = req
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or(host_fallback);

    let mut caps = req.capabilities;
    if caps.is_empty() {
        caps.push(CapabilityTag::Cursor);
    }

    Ok(WallpaperItem {
        id: Uuid::new_v4().to_string(),
        name,
        author: req.author.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()),
        source_url: Some(url.clone()),
        description: req.description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()),
        wallpaper_type: WallpaperType::WebUrl,
        entry_path: url,
        thumbnail_path: None,
        capabilities: caps,
        favorite: false,
        builtin: false,
        copied_to_library: false,
        created_at: Utc::now().timestamp(),
        last_used_at: None,
        settings: WallpaperSettings::default(),
    })
}

pub fn remove_wallpaper_files(data_dir: &Path, item: &WallpaperItem) {
    if item.builtin || !item.copied_to_library {
        return;
    }
    let abs = resolve_wallpaper_path(data_dir, &item.entry_path);
    let wallpapers_root = data_dir.join("wallpapers");
    if !abs.starts_with(&wallpapers_root) {
        return;
    }
    match item.wallpaper_type {
        WallpaperType::HtmlBundle => {
            if let Some(bundle_dir) = wallpapers_root.join(&item.id).canonicalize().ok() {
                let _ = fs::remove_dir_all(bundle_dir);
            } else {
                let _ = fs::remove_dir_all(wallpapers_root.join(&item.id));
            }
        }
        WallpaperType::Video | WallpaperType::Image | WallpaperType::AnimatedImage => {
            let _ = fs::remove_file(abs);
            if let Some(thumb) = &item.thumbnail_path {
                let thumb_abs = resolve_wallpaper_path(data_dir, thumb);
                if thumb_abs.starts_with(data_dir.join("thumbnails")) {
                    let _ = fs::remove_file(thumb_abs);
                }
            }
        }
        WallpaperType::WebUrl => {}
    }
}

pub fn extract_zip_safely(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("Failed opening zip: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        let rel = entry
            .enclosed_name()
            .ok_or_else(|| "Zip archive contains unsafe path traversal entry.".to_string())?
            .to_path_buf();

        // Double check no ParentDir or Prefix components
        if rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err("Zip archive contains unsafe path components.".to_string());
        }

        let out_path = dest_dir.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("Failed creating dir: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir: {e}"))?;
            }
            let mut outfile =
                fs::File::create(&out_path).map_err(|e| format!("Failed creating file: {e}"))?;
            io::copy(&mut entry, &mut outfile)
                .map_err(|e| format!("Failed extracting zip file: {e}"))?;
        }
    }
    Ok(())
}

fn flatten_single_subdir(dir: &Path) {
    if dir.join("index.html").is_file() || dir.join("papyrus.json").is_file() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    if children.len() == 1 && children[0].is_dir() {
        let sub = &children[0];
        if let Ok(sub_entries) = fs::read_dir(sub) {
            for item in sub_entries.flatten() {
                let target = dir.join(item.file_name());
                let _ = fs::rename(item.path(), target);
            }
            let _ = fs::remove_dir_all(sub);
        }
    }
}

fn find_entry_html(dir: &Path) -> Option<String> {
    if dir.join("index.html").is_file() {
        return Some("index.html".to_string());
    }
    if dir.join("index.htm").is_file() {
        return Some("index.htm".to_string());
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                    if ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm") {
                        return path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|s| s.to_string());
                    }
                }
            }
        }
    }
    None
}

pub fn detect_capabilities_in_dir(dir: &Path) -> Vec<CapabilityTag> {
    let mut caps = Vec::new();
    let mut corpus = String::new();
    collect_text_snippets(dir, &mut corpus, 0);

    let lower = corpus.to_ascii_lowercase();
    if lower.contains("oncursor")
        || lower.contains("papyrus.cursor")
        || lower.contains("mousemove")
        || lower.contains("pointermove")
    {
        caps.push(CapabilityTag::Cursor);
    }
    if lower.contains("onweather") || lower.contains("papyrus.weather") {
        caps.push(CapabilityTag::Weather);
    }
    if lower.contains("onlocation") || lower.contains("papyrus.location") {
        caps.push(CapabilityTag::Location);
    }
    if lower.contains("ontime") || lower.contains("papyrus.time") {
        caps.push(CapabilityTag::Clock);
    }
    caps
}

fn collect_text_snippets(dir: &Path, out: &mut String, depth: usize) {
    if depth > 3 || out.len() > 250_000 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_text_snippets(&path, out, depth + 1);
        } else if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
            if matches!(ext.to_ascii_lowercase().as_str(), "html" | "htm" | "js" | "mjs") {
                if let Ok(content) = fs::read_to_string(&path) {
                    let take = content.len().min(60_000);
                    out.push_str(&content[..take]);
                    out.push('\n');
                }
            }
        }
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating dir: {e}"))?;
    let entries = fs::read_dir(src).map_err(|e| format!("Failed reading dir: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else {
            fs::copy(&p, &target).map_err(|e| format!("Failed copying file: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn library_json_roundtrip() {
        let dir = std::env::temp_dir().join(format!("papyrus_test_{}", Uuid::new_v4()));
        ensure_dirs(&dir).unwrap();
        let item = WallpaperItem {
            id: "wp-1".into(),
            name: "Test".into(),
            author: Some("Tester".into()),
            source_url: None,
            description: None,
            wallpaper_type: WallpaperType::Video,
            entry_path: "wallpapers/wp-1.mp4".into(),
            thumbnail_path: None,
            capabilities: vec![CapabilityTag::Cursor],
            favorite: true,
            builtin: false,
            copied_to_library: true,
            created_at: 1000,
            last_used_at: None,
            settings: WallpaperSettings::default(),
        };
        save_library(&dir, &[item]).unwrap();
        let loaded = load_library(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Test");
        assert!(loaded[0].favorite);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn zip_slip_entries_are_rejected() {
        let dir = std::env::temp_dir().join(format!("papyrus_zip_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("evil.zip");
        {
            let f = fs::File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"nope").unwrap();
            zw.finish().unwrap();
        }
        let out_dir = dir.join("out");
        fs::create_dir_all(&out_dir).unwrap();
        let res = extract_zip_safely(&zip_path, &out_dir);
        assert!(res.is_err());
        assert!(!dir.join("escape.txt").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn detect_capabilities_finds_bridge_and_pointer_events() {
        let dir = std::env::temp_dir().join(format!("papyrus_caps_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("index.html"),
            "<script>window.addEventListener('pointermove',()=>{}); window.papyrus.onWeather(()=>{});</script>",
        )
        .unwrap();
        let caps = detect_capabilities_in_dir(&dir);
        assert!(caps.contains(&CapabilityTag::Cursor));
        assert!(caps.contains(&CapabilityTag::Weather));
        assert!(!caps.contains(&CapabilityTag::Clock));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn builtin_wallpapers_catalog_is_complete_and_valid() {
        let src_root = find_builtin_source_dir(None).expect("wallpapers-builtin dir should exist");
        let mut dirs: Vec<PathBuf> = fs::read_dir(&src_root)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        assert_eq!(dirs.len(), 9, "Expected 9 built-in starter wallpapers");

        let mut ids = std::collections::HashSet::new();
        for dir in &dirs {
            let raw = fs::read_to_string(dir.join("papyrus.json")).expect("papyrus.json readable");
            let manifest: BuiltinManifest =
                serde_json::from_str(&raw).expect("valid BuiltinManifest JSON");
            assert!(!manifest.id.trim().is_empty());
            assert!(!manifest.name.trim().is_empty());
            assert!(manifest.description.as_deref().is_some_and(|d| !d.trim().is_empty()));
            assert!(ids.insert(manifest.id.clone()), "Duplicate builtin id: {}", manifest.id);
            assert!(dir.join(&manifest.entry).is_file(), "Missing entry in {:?}", dir);
            let thumb = manifest.thumbnail.as_deref().expect("thumbnail expected");
            assert!(dir.join(thumb).is_file(), "Missing thumbnail in {:?}", dir);
        }

        let tmp = std::env::temp_dir().join(format!("papyrus_seed_{}", Uuid::new_v4()));
        ensure_dirs(&tmp).unwrap();
        let mut library = Vec::new();
        seed_builtin_wallpapers(&tmp, &mut library, None);
        assert_eq!(library.len(), 9);
        for item in &library {
            assert!(item.builtin);
            assert!(resolve_wallpaper_path(&tmp, &item.entry_path).is_file());
            let thumb = item.thumbnail_path.as_deref().expect("seeded thumbnail");
            assert!(resolve_wallpaper_path(&tmp, thumb).is_file());
        }
        let _ = fs::remove_dir_all(tmp);
    }
}
