use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[cfg(windows)]
use crate::desktop::taskbar;
use crate::desktop::{platform, WallpaperManager};
use crate::models::{
    AddBundleRequest, AddMediaRequest, AddWebUrlRequest, AppSettings, BootstrapState,
    LocationData, MonitorInfo, RuntimeStatus, SensorSnapshot, TaskbarSettings, TaskbarStatus,
    UpdateWallpaperRequest, WallpaperItem,
};
use crate::state::AppState;
use crate::{shutdown_app, startup, storage, weather};

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, Arc<AppState>>) -> BootstrapState {
    let wallpapers = state
        .wallpapers
        .read()
        .map(|w| w.clone())
        .unwrap_or_default();
    let settings = state
        .settings
        .read()
        .map(|s| s.clone())
        .unwrap_or_default();
    let monitors = state
        .monitors
        .read()
        .map(|m| m.clone())
        .unwrap_or_else(|_| platform::enumerate_monitors());
    let sensors = state.sensors.read().map(|s| s.clone()).unwrap_or_default();
    let runtime = state.runtime_status();

    BootstrapState {
        wallpapers,
        settings,
        monitors,
        sensors,
        runtime,
        library_dir: state.data_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub fn list_wallpapers(state: State<'_, Arc<AppState>>) -> Vec<WallpaperItem> {
    state
        .wallpapers
        .read()
        .map(|w| w.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub fn add_media_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    req: AddMediaRequest,
) -> Result<WallpaperItem, String> {
    let item = storage::import_media_file(&state.data_dir, req)?;
    {
        let mut guard = state.wallpapers.write().map_err(|e| e.to_string())?;
        guard.insert(0, item.clone());
        storage::save_library(&state.data_dir, &guard)?;
    }
    let _ = app.emit("papyrus://library-changed", ());
    Ok(item)
}

#[tauri::command]
pub fn add_bundle_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    req: AddBundleRequest,
) -> Result<WallpaperItem, String> {
    let item = storage::import_html_bundle(&state.data_dir, req)?;
    {
        let mut guard = state.wallpapers.write().map_err(|e| e.to_string())?;
        guard.insert(0, item.clone());
        storage::save_library(&state.data_dir, &guard)?;
    }
    let _ = app.emit("papyrus://library-changed", ());
    Ok(item)
}

#[tauri::command]
pub fn add_web_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    req: AddWebUrlRequest,
) -> Result<WallpaperItem, String> {
    let item = storage::import_web_url(req)?;
    {
        let mut guard = state.wallpapers.write().map_err(|e| e.to_string())?;
        guard.insert(0, item.clone());
        storage::save_library(&state.data_dir, &guard)?;
    }
    let _ = app.emit("papyrus://library-changed", ());
    Ok(item)
}

#[tauri::command]
pub fn update_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    req: UpdateWallpaperRequest,
) -> Result<WallpaperItem, String> {
    let updated = {
        let mut guard = state.wallpapers.write().map_err(|e| e.to_string())?;
        let item = guard
            .iter_mut()
            .find(|w| w.id == req.id)
            .ok_or_else(|| "Wallpaper not found".to_string())?;

        if let Some(name) = req.name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                item.name = trimmed.to_string();
            }
        }
        if let Some(author) = req.author {
            let trimmed = author.trim();
            item.author = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        if let Some(source_url) = req.source_url {
            let trimmed = source_url.trim();
            item.source_url = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        if let Some(desc) = req.description {
            let trimmed = desc.trim();
            item.description = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
        if let Some(caps) = req.capabilities {
            item.capabilities = caps;
        }
        if let Some(fav) = req.favorite {
            item.favorite = fav;
        }
        if let Some(settings) = req.settings {
            item.settings = settings;
        }

        let clone = item.clone();
        storage::save_library(&state.data_dir, &guard)?;
        clone
    };

    WallpaperManager::push_state_to_all(&app, &state);
    let _ = app.emit("papyrus://library-changed", ());
    Ok(updated)
}

#[tauri::command]
pub fn toggle_favorite(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<WallpaperItem, String> {
    let updated = {
        let mut guard = state.wallpapers.write().map_err(|e| e.to_string())?;
        let item = guard
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or_else(|| "Wallpaper not found".to_string())?;
        item.favorite = !item.favorite;
        let clone = item.clone();
        storage::save_library(&state.data_dir, &guard)?;
        clone
    };
    let _ = app.emit("papyrus://library-changed", ());
    Ok(updated)
}

#[tauri::command]
pub async fn delete_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let st = state.inner().clone();
    let _lock = st.reconcile_lock.lock().await;

    let item_opt = {
        let guard = st.wallpapers.read().map_err(|e| e.to_string())?;
        guard.iter().find(|w| w.id == id).cloned()
    };
    let Some(item) = item_opt else {
        return Err("Wallpaper not found".to_string());
    };
    if item.builtin {
        return Err("Built-in starter wallpapers cannot be deleted.".to_string());
    }

    let affected_slots: Vec<String> = st
        .active_windows
        .lock()
        .map(|m| {
            m.iter()
                .filter(|(_, e)| e.wallpaper_id == id)
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();

    for slot in affected_slots {
        let _ = WallpaperManager::stop_slot(&app, &st, &slot);
    }

    {
        let mut guard = st.wallpapers.write().map_err(|e| e.to_string())?;
        guard.retain(|w| w.id != id);
        storage::save_library(&st.data_dir, &guard)?;
    }

    storage::remove_wallpaper_files(&st.data_dir, &item);
    let _ = app.emit("papyrus://library-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn apply_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    monitor_id: Option<String>,
) -> Result<RuntimeStatus, String> {
    let st = state.inner().clone();
    let _lock = st.reconcile_lock.lock().await;
    let app_c = app.clone();
    let st_c = Arc::clone(&st);
    tauri::async_runtime::spawn_blocking(move || {
        WallpaperManager::apply_wallpaper(&app_c, &st_c, &id, monitor_id.as_deref())
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))??;
    Ok(st.runtime_status())
}

#[tauri::command]
pub async fn stop_wallpaper(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    slot_key: String,
) -> Result<RuntimeStatus, String> {
    let st = state.inner().clone();
    let _lock = st.reconcile_lock.lock().await;
    let app_c = app.clone();
    let st_c = Arc::clone(&st);
    tauri::async_runtime::spawn_blocking(move || {
        WallpaperManager::stop_slot(&app_c, &st_c, &slot_key)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))??;
    Ok(st.runtime_status())
}

#[tauri::command]
pub async fn stop_all_wallpapers(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<RuntimeStatus, String> {
    let st = state.inner().clone();
    let _lock = st.reconcile_lock.lock().await;
    let app_c = app.clone();
    let st_c = Arc::clone(&st);
    tauri::async_runtime::spawn_blocking(move || {
        WallpaperManager::stop_all(&app_c, &st_c, true);
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?;
    Ok(st.runtime_status())
}

#[tauri::command]
pub fn set_manual_pause(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    paused: bool,
) -> RuntimeStatus {
    state
        .manual_paused
        .store(paused, std::sync::atomic::Ordering::Relaxed);
    WallpaperManager::sync_pause_states(&app, &state);
    let status = state.runtime_status();
    let _ = app.emit("papyrus://runtime-status", status.clone());
    status
}

#[tauri::command]
pub fn list_monitors(state: State<'_, Arc<AppState>>) -> Vec<MonitorInfo> {
    let mons = platform::enumerate_monitors();
    if let Ok(mut guard) = state.monitors.write() {
        *guard = mons.clone();
    }
    mons
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let st = state.inner().clone();
    let _lock = st.reconcile_lock.lock().await;

    let (prev_mode, prev_hw_accel, prev_unit, prev_loc_mode, prev_manual_loc, prev_taskbar) = st
        .settings
        .read()
        .map(|s| {
            (
                s.display_mode.clone(),
                s.hardware_acceleration,
                s.weather_unit.clone(),
                s.location_mode.clone(),
                s.manual_location.as_ref().map(|l| (l.latitude, l.longitude)),
                s.taskbar.clone(),
            )
        })
        .unwrap_or_default();

    let saved = {
        let mut guard = st.settings.write().map_err(|e| e.to_string())?;
        *guard = settings;
        storage::save_settings(&st.data_dir, &guard)?;
        guard.clone()
    };

    if saved.display_mode != prev_mode || (cfg!(windows) && saved.hardware_acceleration != prev_hw_accel) {
        let monitors = st
            .monitors
            .read()
            .map(|m| m.clone())
            .unwrap_or_else(|_| platform::enumerate_monitors());
        let app_c = app.clone();
        let st_c = Arc::clone(&st);
        let mode = saved.display_mode.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let _ = WallpaperManager::reconcile_windows(&app_c, &st_c, &mode, &monitors);
        })
        .await;
    }

    WallpaperManager::push_state_to_all(&app, &st);

    #[cfg(windows)]
    if saved.taskbar != prev_taskbar {
        let app_tb = app.clone();
        let st_tb = Arc::clone(&st);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            taskbar::sync_taskbar(&app_tb, &st_tb, None);
        })
        .await;
    }
    #[cfg(not(windows))]
    let _ = prev_taskbar;

    let weather_needs_refresh = saved.weather_unit != prev_unit
        || saved.location_mode != prev_loc_mode
        || saved.manual_location.as_ref().map(|l| (l.latitude, l.longitude)) != prev_manual_loc;

    if weather_needs_refresh {
        let app_c = app.clone();
        let st_c = Arc::clone(&st);
        tauri::async_runtime::spawn(async move {
            let _ = refresh_weather_internal(&app_c, &st_c).await;
        });
    }

    let _ = app.emit("papyrus://runtime-status", st.runtime_status());
    Ok(saved)
}

#[tauri::command]
pub fn set_startup(state: State<'_, Arc<AppState>>, enabled: bool) -> Result<bool, String> {
    startup::set_startup_enabled(enabled)?;
    let actual = startup::is_startup_enabled();
    if let Ok(mut guard) = state.settings.write() {
        guard.run_on_startup = actual;
        let _ = storage::save_settings(&state.data_dir, &guard);
    }
    Ok(actual)
}

#[tauri::command]
pub async fn search_locations(query: String) -> Result<Vec<LocationData>, String> {
    weather::search_cities(&query).await
}

#[tauri::command]
pub async fn refresh_weather(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<SensorSnapshot, String> {
    refresh_weather_internal(&app, &state).await
}

pub async fn refresh_weather_internal(
    app: &AppHandle,
    state: &Arc<AppState>,
) -> Result<SensorSnapshot, String> {
    let settings = state
        .settings
        .read()
        .map(|s| s.clone())
        .unwrap_or_default();

    let loc = if settings.location_mode == "manual" {
        if let Some(m) = settings.manual_location {
            m
        } else {
            weather::detect_ip_location().await?
        }
    } else {
        weather::detect_ip_location().await?
    };

    let wx = weather::fetch_weather(loc.latitude, loc.longitude, &settings.weather_unit).await?;
    let snap = SensorSnapshot {
        weather: Some(wx),
        location: Some(loc),
    };

    if let Ok(mut guard) = state.sensors.write() {
        *guard = snap.clone();
    }
    let _ = storage::save_sensors(&state.data_dir, &snap);

    WallpaperManager::push_state_to_all(app, state);
    let _ = app.emit("papyrus://sensors-updated", snap.clone());
    Ok(snap)
}

#[tauri::command]
pub async fn wallpaper_host_ready(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    slot_key: String,
) -> Result<(), String> {
    let app_c = app.clone();
    let st_c = state.inner().clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        WallpaperManager::finalize_window_attachment(&app_c, &st_c, &slot_key);
    })
    .await;
    Ok(())
}

#[tauri::command]
pub fn open_wallpaper_folder(
    state: State<'_, Arc<AppState>>,
    id: Option<String>,
) -> Result<(), String> {
    let target = if let Some(wp_id) = id {
        let guard = state.wallpapers.read().map_err(|e| e.to_string())?;
        if let Some(item) = guard.iter().find(|w| w.id == wp_id) {
            let p = storage::resolve_wallpaper_path(&state.data_dir, &item.entry_path);
            if p.is_file() {
                p.parent()
                    .map(|d| d.to_path_buf())
                    .unwrap_or_else(|| state.data_dir.clone())
            } else if p.is_dir() {
                p
            } else {
                state.data_dir.clone()
            }
        } else {
            state.data_dir.clone()
        }
    } else {
        state.data_dir.clone()
    };

    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Failed opening Explorer: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Failed opening Finder: {e}"))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Failed opening file manager: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub async fn preview_taskbar(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    taskbar: TaskbarSettings,
) -> Result<TaskbarStatus, String> {
    #[cfg(windows)]
    {
        let st = state.inner().clone();
        let app_c = app.clone();
        let status = tauri::async_runtime::spawn_blocking(move || {
            taskbar::sync_taskbar(&app_c, &st, Some(&taskbar))
        })
        .await
        .map_err(|e| format!("Task join error: {e}"))?;
        Ok(status)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, state, taskbar);
        Ok(TaskbarStatus {
            active: false,
            connected: false,
            tracked_frames: 0,
            message: Some("Taskbar customization is supported only on Windows.".to_string()),
        })
    }
}

#[tauri::command]
pub async fn reset_taskbar_defaults(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<AppSettings, String> {
    let st = state.inner().clone();
    let _lock = st.reconcile_lock.lock().await;

    let saved = {
        let mut guard = st.settings.write().map_err(|e| e.to_string())?;
        guard.taskbar = TaskbarSettings::default();
        storage::save_settings(&st.data_dir, &guard)?;
        guard.clone()
    };

    #[cfg(windows)]
    {
        let app_tb = app.clone();
        let st_tb = Arc::clone(&st);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            taskbar::sync_taskbar(&app_tb, &st_tb, None);
        })
        .await;
    }

    let _ = app.emit("papyrus://runtime-status", st.runtime_status());
    Ok(saved)
}

#[tauri::command]
pub async fn quit_app(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let st = state.inner().clone();
    let app_c = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        shutdown_app(&app_c, &st);
    })
    .await;
    Ok(())
}
