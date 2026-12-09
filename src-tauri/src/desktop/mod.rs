pub mod mouse_hook;
pub mod power_guard;
pub mod taskbar;
pub mod win32_embed;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tauri::webview::PageLoadEvent;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::logger;
use crate::models::{DisplayMode, MonitorInfo, WallpaperItem, WallpaperType};
use crate::protocol::PAPYRUS_BRIDGE_JS;
use crate::state::{ActiveWindowEntry, AppState};

pub struct WallpaperManager;

pub const SW_WEBVIEW_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-gpu --disable-gpu-compositing";

pub fn configure_webview_gpu<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    data_dir: &std::path::Path,
    hardware_acceleration: bool,
) -> WebviewWindowBuilder<'a, R, M> {
    if hardware_acceleration {
        builder
    } else {
        builder
            .data_directory(data_dir.join("webview2-sw"))
            .additional_browser_args(SW_WEBVIEW_BROWSER_ARGS)
    }
}

pub fn make_window_label(slot: &str, is_external: bool, gen: u64) -> String {
    let safe_slot: String = slot
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if is_external {
        format!("ext-wallpaper-{safe_slot}-{gen}")
    } else {
        format!("wallpaper-{safe_slot}-{gen}")
    }
}

#[derive(Debug, PartialEq, Eq)]
enum SlotPlan {
    CreateNew,
    ReuseInPlace,
    RepositionOnly,
}

fn plan_existing_slot(
    existing: Option<&ActiveWindowEntry>,
    target_wallpaper_id: &str,
    wants_external: bool,
    wants_hardware_acceleration: bool,
) -> SlotPlan {
    match existing {
        None => SlotPlan::CreateNew,
        Some(e) if e.is_external != wants_external => SlotPlan::CreateNew,
        Some(e) if e.hardware_acceleration != wants_hardware_acceleration => SlotPlan::CreateNew,
        Some(e) if e.wallpaper_id == target_wallpaper_id => SlotPlan::RepositionOnly,
        Some(e) if !e.is_external && e.ready => SlotPlan::ReuseInPlace,
        Some(_) => SlotPlan::CreateNew,
    }
}

fn clear_slot_in_settings(settings: &mut crate::models::AppSettings, slot_key: &str) {
    if slot_key == "span" {
        settings.span_wallpaper_id = None;
    } else {
        if settings.display_mode == DisplayMode::Duplicate {
            settings.display_mode = DisplayMode::Independent;
        }
        settings.monitor_assignments.remove(slot_key);
    }
}

impl WallpaperManager {
    pub fn apply_wallpaper(
        app: &AppHandle,
        state: &Arc<AppState>,
        wallpaper_id: &str,
        target_monitor_id: Option<&str>,
    ) -> Result<(), String> {
        {
            let guard = state.wallpapers.read().map_err(|e| e.to_string())?;
            if !guard.iter().any(|w| w.id == wallpaper_id) {
                return Err("Wallpaper not found".to_string());
            }
        }

        if let Ok(mut guard) = state.wallpapers.write() {
            if let Some(w) = guard.iter_mut().find(|w| w.id == wallpaper_id) {
                w.last_used_at = Some(chrono::Utc::now().timestamp());
            }
            let _ = crate::storage::save_library(&state.data_dir, &guard);
        }

        let monitors = win32_embed::enumerate_monitors();
        if let Ok(mut m_guard) = state.monitors.write() {
            *m_guard = monitors.clone();
        }

        let mode = {
            let mut s_guard = state.settings.write().map_err(|e| e.to_string())?;
            match target_monitor_id {
                Some("span") => {
                    s_guard.display_mode = DisplayMode::Span;
                    s_guard.span_wallpaper_id = Some(wallpaper_id.to_string());
                }
                Some("all") => {
                    s_guard.display_mode = DisplayMode::Duplicate;
                    for m in &monitors {
                        s_guard
                            .monitor_assignments
                            .insert(m.id.clone(), wallpaper_id.to_string());
                    }
                }
                Some(mon_id) => {
                    if s_guard.display_mode == DisplayMode::Span {
                        s_guard.display_mode = DisplayMode::Independent;
                    }
                    s_guard
                        .monitor_assignments
                        .insert(mon_id.to_string(), wallpaper_id.to_string());
                }
                None => {
                    if s_guard.display_mode == DisplayMode::Span {
                        s_guard.span_wallpaper_id = Some(wallpaper_id.to_string());
                    } else if s_guard.display_mode == DisplayMode::Duplicate {
                        for m in &monitors {
                            s_guard
                                .monitor_assignments
                                .insert(m.id.clone(), wallpaper_id.to_string());
                        }
                    } else if let Some(primary) =
                        monitors.iter().find(|m| m.is_primary).or(monitors.first())
                    {
                        s_guard
                            .monitor_assignments
                            .insert(primary.id.clone(), wallpaper_id.to_string());
                    }
                }
            }
            let _ = crate::storage::save_settings(&state.data_dir, &s_guard);
            s_guard.display_mode.clone()
        };

        Self::reconcile_windows(app, state, &mode, &monitors)?;
        let _ = app.emit("papyrus://runtime-status", state.runtime_status());
        Ok(())
    }

    pub fn restore_from_settings(app: &AppHandle, state: &Arc<AppState>) {
        let monitors = win32_embed::enumerate_monitors();
        if let Ok(mut m_guard) = state.monitors.write() {
            *m_guard = monitors.clone();
        }
        let mode = state
            .settings
            .read()
            .map(|s| s.display_mode.clone())
            .unwrap_or_default();
        if let Err(err) = Self::reconcile_windows(app, state, &mode, &monitors) {
            logger::log(&format!("restore_from_settings error: {err}"));
        }
    }

    fn destroy_window_safely(app: &AppHandle, label: &str) {
        if let Some(win) = app.get_webview_window(label) {
            #[cfg(windows)]
            if let Ok(hwnd) = win.hwnd() {
                win32_embed::detach_window_from_desktop(hwnd.0 as isize);
            }
            let _ = win.destroy();
        }
    }

    pub fn stop_slot(app: &AppHandle, state: &Arc<AppState>, slot_key: &str) -> Result<(), String> {
        {
            let mut s_guard = state.settings.write().map_err(|e| e.to_string())?;
            clear_slot_in_settings(&mut s_guard, slot_key);
            let _ = crate::storage::save_settings(&state.data_dir, &s_guard);
        }

        let (removed, remaining) = state
            .active_windows
            .lock()
            .ok()
            .map(|mut active| {
                let rem = active.remove(slot_key);
                let rest: Vec<(String, (i32, i32, i32, i32))> = active
                    .values()
                    .map(|e| (e.window_label.clone(), e.rect))
                    .collect();
                (rem, rest)
            })
            .unwrap_or((None, Vec::new()));

        if let Some(entry) = removed {
            Self::destroy_window_safely(app, &entry.window_label);
            if remaining.is_empty() {
                win32_embed::refresh_system_desktop();
            } else {
                win32_embed::refresh_desktop_region(entry.rect);
                if let Some(host) = win32_embed::detect_desktop_host() {
                    for (label, rect) in remaining {
                        if let Some(win) = app.get_webview_window(&label) {
                            #[cfg(windows)]
                            if let Ok(hwnd) = win.hwnd() {
                                let _ = win32_embed::reposition_window_in_desktop(
                                    hwnd.0 as isize,
                                    rect,
                                    host,
                                );
                            }
                        }
                    }
                }
            }
        } else if remaining.is_empty() {
            win32_embed::refresh_system_desktop();
        }

        state.notify_cursor_worker();
        let _ = app.emit("papyrus://runtime-status", state.runtime_status());
        Ok(())
    }

    pub fn stop_all(app: &AppHandle, state: &Arc<AppState>, clear_assignments: bool) {
        if clear_assignments {
            if let Ok(mut s_guard) = state.settings.write() {
                s_guard.monitor_assignments.clear();
                s_guard.span_wallpaper_id = None;
                let _ = crate::storage::save_settings(&state.data_dir, &s_guard);
            }
        }
        let labels: Vec<String> = state
            .active_windows
            .lock()
            .ok()
            .map(|mut active| active.drain().map(|(_, e)| e.window_label).collect())
            .unwrap_or_default();

        for label in labels {
            Self::destroy_window_safely(app, &label);
        }
        state.notify_cursor_worker();
        win32_embed::refresh_system_desktop();
        let _ = app.emit("papyrus://runtime-status", state.runtime_status());
    }

    pub fn reconcile_windows(
        app: &AppHandle,
        state: &Arc<AppState>,
        mode: &DisplayMode,
        monitors: &[MonitorInfo],
    ) -> Result<(), String> {
        let settings = state.settings.read().map_err(|e| e.to_string())?.clone();
        let wallpapers = state.wallpapers.read().map_err(|e| e.to_string())?.clone();

        let wp_map: HashMap<String, WallpaperItem> =
            wallpapers.into_iter().map(|w| (w.id.clone(), w)).collect();

        let mut desired: HashMap<String, (WallpaperItem, Option<String>, (i32, i32, i32, i32), f64)> =
            HashMap::new();

        match mode {
            DisplayMode::Span => {
                if let Some(wp_id) = &settings.span_wallpaper_id {
                    if let Some(item) = wp_map.get(wp_id) {
                        if !monitors.is_empty() {
                            let min_x = monitors.iter().map(|m| m.x).min().unwrap_or(0);
                            let min_y = monitors.iter().map(|m| m.y).min().unwrap_or(0);
                            let max_x = monitors.iter().map(|m| m.x + m.width).max().unwrap_or(1920);
                            let max_y = monitors.iter().map(|m| m.y + m.height).max().unwrap_or(1080);
                            let scale = monitors
                                .iter()
                                .find(|m| m.is_primary)
                                .map(|m| m.scale_factor)
                                .unwrap_or(1.0);
                            desired.insert(
                                "span".to_string(),
                                (
                                    item.clone(),
                                    None,
                                    (min_x, min_y, (max_x - min_x).max(1), (max_y - min_y).max(1)),
                                    scale,
                                ),
                            );
                        }
                    }
                }
            }
            DisplayMode::Independent | DisplayMode::Duplicate => {
                for m in monitors {
                    if let Some(wp_id) = settings.monitor_assignments.get(&m.id) {
                        if let Some(item) = wp_map.get(wp_id) {
                            desired.insert(
                                m.id.clone(),
                                (
                                    item.clone(),
                                    Some(m.id.clone()),
                                    (m.x, m.y, m.width, m.height),
                                    m.scale_factor,
                                ),
                            );
                        }
                    }
                }
            }
        }

        let host = win32_embed::detect_desktop_host();
        if let Ok(mut dm) = state.desktop_mode.write() {
            *dm = match host.map(|h| h.kind) {
                Some(win32_embed::DesktopHostKind::RaisedDesktop) => {
                    "windows-11-raised-desktop".to_string()
                }
                Some(win32_embed::DesktopHostKind::LegacyWorkerW) => "legacy-workerw".to_string(),
                None => "fallback".to_string(),
            };
        }

        // Phase 1: Plan slot actions under lock and extract stale labels to destroy outside lock
        let mut stale_labels = Vec::new();
        let mut to_create = Vec::new();
        let mut to_reuse: Vec<(String, String, String)> = Vec::new(); // (slot, label, wallpaper_id)
        let mut to_reposition: Vec<(String, String, (i32, i32, i32, i32))> = Vec::new(); // (slot, label, rect)

        {
            let mut active = state.active_windows.lock().map_err(|e| e.to_string())?;
            let current_slots: Vec<String> = active.keys().cloned().collect();
            for slot in current_slots {
                if !desired.contains_key(&slot) {
                    if let Some(removed) = active.remove(&slot) {
                        stale_labels.push(removed.window_label);
                    }
                }
            }

            for (slot, (item, mon_id, rect, scale)) in desired {
                let wants_ext = item.wallpaper_type == WallpaperType::WebUrl;
                let plan = plan_existing_slot(
                    active.get(&slot),
                    &item.id,
                    wants_ext,
                    settings.hardware_acceleration,
                );

                match plan {
                    SlotPlan::RepositionOnly => {
                        if let Some(entry) = active.get_mut(&slot) {
                            entry.rect = rect;
                            entry.scale_factor = scale;
                            entry.cursor_enabled = item.settings.cursor_enabled;
                            entry.effective_fps =
                                item.settings.fps_override.unwrap_or(settings.global_fps_cap);
                            entry.effective_quality =
                                item.settings.quality_override.unwrap_or(settings.quality_scale);
                            to_reposition.push((slot, entry.window_label.clone(), rect));
                        }
                    }
                    SlotPlan::ReuseInPlace => {
                        if let Some(entry) = active.get_mut(&slot) {
                            entry.wallpaper_id = item.id.clone();
                            entry.rect = rect;
                            entry.scale_factor = scale;
                            entry.cursor_enabled = item.settings.cursor_enabled;
                            entry.effective_fps =
                                item.settings.fps_override.unwrap_or(settings.global_fps_cap);
                            entry.effective_quality =
                                item.settings.quality_override.unwrap_or(settings.quality_scale);
                            to_reposition.push((slot.clone(), entry.window_label.clone(), rect));
                            to_reuse.push((slot, entry.window_label.clone(), item.id.clone()));
                        }
                    }
                    SlotPlan::CreateNew => {
                        if let Some(old) = active.remove(&slot) {
                            stale_labels.push(old.window_label);
                        }
                        to_create.push((slot, item, mon_id, rect, scale));
                    }
                }
            }
        }

        // Phase 2: Destroy stale windows outside lock
        for label in stale_labels {
            Self::destroy_window_safely(app, &label);
        }

        // Phase 3: Reposition existing windows
        if let Some(h) = host {
            for (slot, label, rect) in to_reposition {
                if let Some(win) = app.get_webview_window(&label) {
                    #[cfg(windows)]
                    if let Ok(hwnd) = win.hwnd() {
                        let _ = win32_embed::reposition_window_in_desktop(hwnd.0 as isize, rect, h);
                    }
                    Self::push_state_to_slot(app, state, &slot);
                }
            }
        }

        // Phase 4: Instant in-place wallpaper switching on existing local windows
        for (slot, label, wp_id) in to_reuse {
            if let Some(win) = app.get_webview_window(&label) {
                let id_json = serde_json::to_string(&wp_id).unwrap_or_else(|_| "\"\"".into());
                let js = format!(
                    "window.__papyrusLoadWallpaper&&window.__papyrusLoadWallpaper({id_json});"
                );
                let _ = win.eval(&js);
                Self::push_state_to_slot(app, state, &slot);
            }
        }

        // Phase 5: Create new windows with unique labels and logical DPI sizing
        let port = state.server_port.read().map(|p| *p).unwrap_or(0);
        for (slot, item, mon_id, rect, scale) in to_create {
            let is_external = item.wallpaper_type == WallpaperType::WebUrl;
            let gen = state.next_window_id();
            let label = make_window_label(&slot, is_external, gen);

            let url = if is_external {
                let parsed = url_from_str(&item.entry_path)?;
                WebviewUrl::External(parsed)
            } else {
                let route = format!(
                    "wallpaper.html?slot={}&id={}&port={}&token={}",
                    percent_encoding::utf8_percent_encode(
                        &slot,
                        percent_encoding::NON_ALPHANUMERIC
                    ),
                    percent_encoding::utf8_percent_encode(
                        &item.id,
                        percent_encoding::NON_ALPHANUMERIC
                    ),
                    port,
                    state.session_token
                );
                WebviewUrl::App(route.into())
            };

            let entry = ActiveWindowEntry {
                slot_key: slot.clone(),
                window_label: label.clone(),
                wallpaper_id: item.id.clone(),
                monitor_id: mon_id,
                rect,
                scale_factor: scale,
                is_external,
                hardware_acceleration: settings.hardware_acceleration,
                cursor_enabled: item.settings.cursor_enabled,
                effective_fps: item.settings.fps_override.unwrap_or(settings.global_fps_cap),
                effective_quality: item.settings.quality_override.unwrap_or(settings.quality_scale),
                paused: false,
                ready: false,
                attached: false,
            };

            if let Ok(mut active) = state.active_windows.lock() {
                active.insert(slot.clone(), entry);
            }

            let safe_scale = if scale > 0.0 { scale } else { 1.0 };
            let logical_x = rect.0 as f64 / safe_scale;
            let logical_y = rect.1 as f64 / safe_scale;
            let logical_w = (rect.2 as f64 / safe_scale).max(1.0);
            let logical_h = (rect.3 as f64 / safe_scale).max(1.0);

            let mut builder = WebviewWindowBuilder::new(app, &label, url)
                .title(format!("Papyrus - {}", item.name))
                .decorations(false)
                .shadow(false)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .transparent(false)
                .focused(false)
                .background_color(Color(20, 18, 16, 255))
                .position(logical_x, logical_y)
                .inner_size(logical_w, logical_h);

            builder = configure_webview_gpu(builder, &state.data_dir, settings.hardware_acceleration);

            if is_external {
                builder = builder.initialization_script(PAPYRUS_BRIDGE_JS);
            }

            let app_clone = app.clone();
            let state_clone = Arc::clone(state);
            let slot_clone = slot.clone();
            builder = builder.on_page_load(move |_win, payload| {
                if matches!(payload.event(), PageLoadEvent::Finished) {
                    let a = app_clone.clone();
                    let s = Arc::clone(&state_clone);
                    let sl = slot_clone.clone();
                    tauri::async_runtime::spawn(async move {
                        Self::finalize_window_attachment(&a, &s, &sl);
                    });
                }
            });

            let win = match builder.build() {
                Ok(w) => w,
                Err(err) => {
                    logger::log(&format!("Failed creating window '{label}': {err}"));
                    if let Ok(mut active) = state.active_windows.lock() {
                        active.remove(&slot);
                    }
                    return Err(format!("Failed creating wallpaper window: {err}"));
                }
            };

            let app_dpi = app.clone();
            let state_dpi = Arc::clone(state);
            win.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. }) {
                    let a = app_dpi.clone();
                    let s = Arc::clone(&state_dpi);
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                        let _guard = s.reconcile_lock.lock().await;
                        let a_b = a.clone();
                        let s_b = Arc::clone(&s);
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            Self::verify_and_repair_window_geometry(&a_b, &s_b);
                        })
                        .await;
                    });
                }
            });

            logger::log(&format!(
                "Created wallpaper window '{label}' for slot '{slot}' wp='{}' hw_accel={}",
                item.id, settings.hardware_acceleration
            ));
        }

        Self::sync_pause_states(app, state);
        state.notify_cursor_worker();
        Ok(())
    }

    pub fn finalize_window_attachment(app: &AppHandle, state: &Arc<AppState>, slot_key: &str) {
        let entry_opt = state
            .active_windows
            .lock()
            .ok()
            .and_then(|mut map| {
                map.get_mut(slot_key).map(|e| {
                    e.ready = true;
                    let needs_attach = !e.attached;
                    e.attached = true;
                    (e.clone(), needs_attach)
                })
            });

        let Some((entry, needs_attach)) = entry_opt else {
            return;
        };

        let Some(win) = app.get_webview_window(&entry.window_label) else {
            return;
        };

        if needs_attach {
            if let Some(host) = win32_embed::detect_desktop_host() {
                #[cfg(windows)]
                if let Ok(hwnd) = win.hwnd() {
                    if let Err(err) =
                        win32_embed::attach_window_to_desktop(hwnd.0 as isize, entry.rect, host)
                    {
                        logger::log(&format!(
                            "attach_window_to_desktop error for {}: {err}",
                            entry.window_label
                        ));
                    }
                }
            } else {
                let _ = win.show();
            }
        }

        Self::push_state_to_slot(app, state, slot_key);
        state.notify_cursor_worker();
    }

    pub fn sync_pause_states(app: &AppHandle, state: &Arc<AppState>) {
        let manual = state
            .manual_paused
            .load(std::sync::atomic::Ordering::Relaxed);
        let global_paused = manual
            || state
                .global_pause_reason
                .read()
                .map(|g| g.is_some())
                .unwrap_or(false);
        let paused_mons: HashSet<String> = state
            .paused_monitors
            .read()
            .map(|s| s.clone())
            .unwrap_or_default();

        let mut changed_slots = Vec::new();
        if let Ok(mut active) = state.active_windows.lock() {
            for (slot, entry) in active.iter_mut() {
                let should_pause =
                    should_pause_window(entry.monitor_id.as_deref(), global_paused, &paused_mons);
                if entry.paused != should_pause {
                    entry.paused = should_pause;
                    changed_slots.push(slot.clone());
                }
            }
        }

        for slot in changed_slots {
            Self::push_state_to_slot(app, state, &slot);
        }
        state.notify_cursor_worker();
    }

    pub fn push_state_to_all(app: &AppHandle, state: &Arc<AppState>) {
        let slots: Vec<String> = state
            .active_windows
            .lock()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        for slot in slots {
            Self::push_state_to_slot(app, state, &slot);
        }
        state.notify_cursor_worker();
    }

    pub fn push_state_to_slot(app: &AppHandle, state: &Arc<AppState>, slot_key: &str) {
        let entry_opt = state
            .active_windows
            .lock()
            .ok()
            .and_then(|m| m.get(slot_key).cloned());
        let Some(entry) = entry_opt else {
            return;
        };
        if !entry.ready {
            return;
        }
        let Some(win) = app.get_webview_window(&entry.window_label) else {
            return;
        };

        let sensors = state.sensors.read().map(|s| s.clone()).unwrap_or_default();
        let settings = state.settings.read().map(|s| s.clone()).unwrap_or_default();
        let wp_item = state
            .wallpapers
            .read()
            .ok()
            .and_then(|list| list.iter().find(|w| w.id == entry.wallpaper_id).cloned());

        let (eff_fps, eff_quality, cursor_enabled, wp_settings) = match wp_item {
            Some(ref w) => (
                w.settings.fps_override.unwrap_or(settings.global_fps_cap),
                w.settings.quality_override.unwrap_or(settings.quality_scale),
                w.settings.cursor_enabled,
                Some(&w.settings),
            ),
            None => (settings.global_fps_cap, settings.quality_scale, true, None),
        };

        if let Ok(mut active) = state.active_windows.lock() {
            if let Some(mut_e) = active.get_mut(slot_key) {
                mut_e.effective_fps = eff_fps;
                mut_e.effective_quality = eff_quality;
                mut_e.cursor_enabled = cursor_enabled;
            }
        }

        let payload = serde_json::json!({
            "weather": sensors.weather,
            "location": sensors.location,
            "performance": {
                "paused": entry.paused,
                "targetFps": eff_fps,
                "qualityScale": eff_quality,
            },
            "display": {
                "monitorId": entry.monitor_id.unwrap_or_else(|| "span".to_string()),
                "width": entry.rect.2,
                "height": entry.rect.3,
                "scaleFactor": entry.scale_factor,
            },
            "wallpaperSettings": wp_settings,
        });

        let js = format!("window.__papyrusPush&&window.__papyrusPush({payload});");
        let _ = win.eval(&js);
    }

    fn has_window_geometry_drift(app: &AppHandle, state: &Arc<AppState>) -> bool {
        #[cfg(not(windows))]
        {
            let _ = (app, state);
            false
        }
        #[cfg(windows)]
        {
            let entries: Vec<ActiveWindowEntry> = state
                .active_windows
                .lock()
                .map(|m| {
                    m.values()
                        .filter(|e| e.ready && e.attached)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if entries.is_empty() {
                return false;
            }
            let Some(host) = win32_embed::detect_desktop_host() else {
                return false;
            };
            for entry in entries {
                let Some(win) = app.get_webview_window(&entry.window_label) else {
                    continue;
                };
                if let Ok(hwnd) = win.hwnd() {
                    let raw_hwnd = hwnd.0 as isize;
                    let actual_parent = win32_embed::get_window_parent(raw_hwnd);
                    let actual_rect = win32_embed::get_window_client_screen_rect(raw_hwnd);
                    if actual_parent != Some(host.parent_hwnd) || actual_rect != Some(entry.rect) {
                        return true;
                    }
                }
            }
            false
        }
    }

    pub fn verify_and_repair_window_geometry(app: &AppHandle, state: &Arc<AppState>) {
        #[cfg(not(windows))]
        {
            let _ = (app, state);
        }
        #[cfg(windows)]
        {
            let entries: Vec<ActiveWindowEntry> = state
                .active_windows
                .lock()
                .map(|m| {
                    m.values()
                        .filter(|e| e.ready && e.attached)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if entries.is_empty() {
                return;
            }
            let Some(host) = win32_embed::detect_desktop_host() else {
                return;
            };

            for entry in entries {
                let Some(win) = app.get_webview_window(&entry.window_label) else {
                    continue;
                };
                if let Ok(hwnd) = win.hwnd() {
                    let raw_hwnd = hwnd.0 as isize;
                    let actual_parent = win32_embed::get_window_parent(raw_hwnd);
                    let actual_rect = win32_embed::get_window_client_screen_rect(raw_hwnd);
                    if actual_parent != Some(host.parent_hwnd) || actual_rect != Some(entry.rect) {
                        logger::log(&format!(
                            "Repairing window geometry drift for '{}' expected rect={:?} parent=0x{:X}, actual rect={:?} parent={:?}",
                            entry.window_label,
                            entry.rect,
                            host.parent_hwnd,
                            actual_rect,
                            actual_parent.map(|p| format!("0x{p:X}"))
                        ));
                        let _ = win32_embed::reposition_window_in_desktop(
                            raw_hwnd,
                            entry.rect,
                            host,
                        );
                        Self::push_state_to_slot(app, state, &entry.slot_key);
                    }
                }
            }
        }
    }

    pub fn spawn_resilience_watcher(app: AppHandle, state: Arc<AppState>) {
        tauri::async_runtime::spawn(async move {
            let mut last_progman: isize = win32_embed::current_progman_hwnd();
            let mut last_monitors = win32_embed::enumerate_monitors();

            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                if state.quitting.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }

                let has_active = state
                    .active_windows
                    .lock()
                    .map(|m| !m.is_empty())
                    .unwrap_or(false);

                let cur_monitors = win32_embed::enumerate_monitors();
                let cur_progman = win32_embed::current_progman_hwnd();

                let monitors_changed = cur_monitors != last_monitors;
                let explorer_restarted = cur_progman != 0 && cur_progman != last_progman;
                if cur_progman != 0 {
                    last_progman = cur_progman;
                }

                if monitors_changed {
                    last_monitors = cur_monitors.clone();
                    if let Ok(mut m_guard) = state.monitors.write() {
                        *m_guard = cur_monitors.clone();
                    }
                    if has_active {
                        let _guard = state.reconcile_lock.lock().await;
                        let mode = state
                            .settings
                            .read()
                            .map(|s| s.display_mode.clone())
                            .unwrap_or_default();
                        let app_c = app.clone();
                        let st_c = Arc::clone(&state);
                        let mons_c = cur_monitors.clone();
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            let _ = Self::reconcile_windows(&app_c, &st_c, &mode, &mons_c);
                        })
                        .await;

                        // Progman can update its own client origin asynchronously after WM_DISPLAYCHANGE.
                        let app_follow = app.clone();
                        let st_follow = Arc::clone(&state);
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                            let _guard = st_follow.reconcile_lock.lock().await;
                            let a_b = app_follow.clone();
                            let s_b = Arc::clone(&st_follow);
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                Self::verify_and_repair_window_geometry(&a_b, &s_b);
                            })
                            .await;
                        });
                    }
                    let _ = app.emit("papyrus://monitors-changed", cur_monitors);
                } else if explorer_restarted {
                    if has_active {
                        let _guard = state.reconcile_lock.lock().await;
                        let app_c = app.clone();
                        let st_c = Arc::clone(&state);
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            if let Some(host) = win32_embed::detect_desktop_host() {
                                let entries: Vec<ActiveWindowEntry> = st_c
                                    .active_windows
                                    .lock()
                                    .map(|m| m.values().cloned().collect())
                                    .unwrap_or_default();
                                for entry in entries {
                                    if let Some(win) = app_c.get_webview_window(&entry.window_label)
                                    {
                                        #[cfg(windows)]
                                        if let Ok(hwnd) = win.hwnd() {
                                            let _ = win32_embed::attach_window_to_desktop(
                                                hwnd.0 as isize,
                                                entry.rect,
                                                host,
                                            );
                                            Self::push_state_to_slot(&app_c, &st_c, &entry.slot_key);
                                        }
                                    }
                                }
                            }
                        })
                        .await;
                    }
                    let taskbar_enabled = state
                        .settings
                        .read()
                        .map(|s| s.taskbar.enabled)
                        .unwrap_or(false);
                    if taskbar_enabled {
                        let app_tb = app.clone();
                        let st_tb = Arc::clone(&state);
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                taskbar::sync_taskbar(&app_tb, &st_tb, None);
                            })
                            .await;
                        });
                    }
                } else if has_active && Self::has_window_geometry_drift(&app, &state) {
                    let _guard = state.reconcile_lock.lock().await;
                    let app_c = app.clone();
                    let st_c = Arc::clone(&state);
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        Self::verify_and_repair_window_geometry(&app_c, &st_c);
                    })
                    .await;
                }
            }
        });
    }
}

fn should_pause_window(
    monitor_id: Option<&str>,
    global_paused: bool,
    paused_monitors: &HashSet<String>,
) -> bool {
    if global_paused {
        return true;
    }
    match monitor_id {
        Some(mon_id) => paused_monitors.contains(mon_id),
        // Span mode covers all monitors in a single window: pause whenever any monitor is covered
        None => !paused_monitors.is_empty(),
    }
}

fn url_from_str(s: &str) -> Result<tauri::Url, String> {
    s.parse::<tauri::Url>()
        .map_err(|e| format!("Invalid URL '{s}': {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_unique_safe_labels() {
        let l1 = make_window_label("\\\\.\\DISPLAY1", false, 1);
        let l2 = make_window_label("\\\\.\\DISPLAY1", false, 2);
        let l3 = make_window_label("display1", true, 3);
        assert!(l1.starts_with("wallpaper-"));
        assert!(l3.starts_with("ext-wallpaper-"));
        assert_ne!(l1, l2);
    }

    #[test]
    fn slot_planner_reuses_ready_local_windows_and_recreates_on_external_switch() {
        let local_ready = ActiveWindowEntry {
            slot_key: "display1".into(),
            window_label: "wallpaper-display1-1".into(),
            wallpaper_id: "wp-a".into(),
            monitor_id: Some("display1".into()),
            rect: (0, 0, 1920, 1080),
            scale_factor: 1.0,
            is_external: false,
            hardware_acceleration: true,
            cursor_enabled: true,
            effective_fps: 60,
            effective_quality: 1.0,
            paused: false,
            ready: true,
            attached: true,
        };

        assert_eq!(
            plan_existing_slot(Some(&local_ready), "wp-a", false, true),
            SlotPlan::RepositionOnly
        );
        assert_eq!(
            plan_existing_slot(Some(&local_ready), "wp-b", false, true),
            SlotPlan::ReuseInPlace
        );
        assert_eq!(
            plan_existing_slot(Some(&local_ready), "wp-a", false, false),
            SlotPlan::CreateNew
        );
        assert_eq!(
            plan_existing_slot(Some(&local_ready), "wp-web", true, true),
            SlotPlan::CreateNew
        );
        assert_eq!(
            plan_existing_slot(None, "wp-a", false, true),
            SlotPlan::CreateNew
        );
    }

    #[test]
    fn clearing_one_monitor_preserves_other_monitors_and_switches_duplicate_to_independent() {
        let mut settings = crate::models::AppSettings::default();
        settings.display_mode = DisplayMode::Duplicate;
        settings.monitor_assignments.insert("display1".into(), "wp-1".into());
        settings.monitor_assignments.insert("display2".into(), "wp-1".into());

        clear_slot_in_settings(&mut settings, "display2");

        assert_eq!(settings.display_mode, DisplayMode::Independent);
        assert_eq!(
            settings.monitor_assignments.get("display1").map(String::as_str),
            Some("wp-1")
        );
        assert!(!settings.monitor_assignments.contains_key("display2"));
    }

    #[test]
    fn span_and_independent_windows_follow_per_monitor_pause_rules() {
        let mut paused_mons = HashSet::new();
        assert!(!should_pause_window(None, false, &paused_mons));
        assert!(!should_pause_window(Some("display2"), false, &paused_mons));

        paused_mons.insert("display2".into());
        // Span window (None) pauses when one or more monitors are covered
        assert!(should_pause_window(None, false, &paused_mons));
        // Independent window only pauses on its own monitor
        assert!(should_pause_window(Some("display2"), false, &paused_mons));
        assert!(!should_pause_window(Some("display1"), false, &paused_mons));

        paused_mons.insert("display1".into());
        assert!(should_pause_window(None, false, &paused_mons));
        assert!(should_pause_window(Some("display1"), false, &paused_mons));

        // Global pause always pauses every window regardless of paused_monitors
        paused_mons.clear();
        assert!(should_pause_window(None, true, &paused_mons));
        assert!(should_pause_window(Some("display1"), true, &paused_mons));
    }
}
