pub mod commands;
pub mod desktop;
pub mod logger;
pub mod models;
pub mod protocol;
pub mod startup;
pub mod state;
pub mod storage;
pub mod weather;

use rand::Rng;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

#[cfg(windows)]
use desktop::taskbar;
use desktop::{mouse_hook, platform, power_guard, WallpaperManager};
use state::AppState;

fn generate_session_token() -> String {
    let bytes: [u8; 16] = rand::thread_rng().gen();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn shutdown_app(app: &AppHandle, state: &Arc<AppState>) {
    if state.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    logger::log("Shutting down Papyrus cleanly");
    state.notify_cursor_worker();
    #[cfg(windows)]
    taskbar::restore_default(state);
    WallpaperManager::stop_all(app, state, false);
    if let Some(tray) = app.remove_tray_by_id("papyrus-tray") {
        drop(tray);
    }
    app.exit(0);
}

pub fn open_or_focus_main_window(app: &AppHandle, state: &Arc<AppState>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = app.emit("papyrus://manager-visibility", true);
        return;
    }

    let app_c = app.clone();
    let st_c = Arc::clone(state);
    let hw_accel = state
        .settings
        .read()
        .map(|s| s.hardware_acceleration)
        .unwrap_or(true);
    let builder = desktop::configure_webview_gpu(
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("Papyrus")
            .inner_size(1140.0, 740.0)
            .min_inner_size(860.0, 580.0)
            .center(),
        &state.data_dir,
        hw_accel,
    );
    if let Ok(win) = builder.build() {
        let win_c = win.clone();
        win.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let minimize_to_tray = st_c
                    .settings
                    .read()
                    .map(|s| s.minimize_to_tray)
                    .unwrap_or(true);
                if minimize_to_tray && !st_c.quitting.load(Ordering::Relaxed) {
                    api.prevent_close();
                    let _ = win_c.hide();
                    #[cfg(target_os = "macos")]
                    let _ = app_c.set_activation_policy(tauri::ActivationPolicy::Accessory);
                    let _ = app_c.emit("papyrus://manager-visibility", false);
                } else {
                    api.prevent_close();
                    let app_q = app_c.clone();
                    let st_q = Arc::clone(&st_c);
                    tauri::async_runtime::spawn_blocking(move || {
                        shutdown_app(&app_q, &st_q);
                    });
                }
            }
        });
    }
}

fn setup_tray(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    let open_item = MenuItem::with_id(app, "open", "Open Papyrus", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let pause_item = MenuItem::with_id(app, "toggle_pause", "Pause / Resume", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let next_item = MenuItem::with_id(app, "next_wp", "Next Wallpaper", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let stop_item = MenuItem::with_id(app, "stop_all", "Stop All Wallpapers", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let sep = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Papyrus", true, None::<&str>)
        .map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        app,
        &[
            &open_item,
            &pause_item,
            &next_item,
            &stop_item,
            &sep,
            &quit_item,
        ],
    )
    .map_err(|e| e.to_string())?;

    let st_menu = Arc::clone(state);
    let st_click = Arc::clone(state);

    let mut builder = TrayIconBuilder::with_id("papyrus-tray")
        .tooltip("Papyrus Live Wallpapers")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(move |app, event| {
            let app_h = app.clone();
            let st_h = Arc::clone(&st_menu);
            match event.id().as_ref() {
                "open" => {
                    tauri::async_runtime::spawn_blocking(move || {
                        open_or_focus_main_window(&app_h, &st_h);
                    });
                }
                "toggle_pause" => {
                    let next = !st_h.manual_paused.load(Ordering::Relaxed);
                    st_h.manual_paused.store(next, Ordering::Relaxed);
                    WallpaperManager::sync_pause_states(&app_h, &st_h);
                    let _ = app_h.emit("papyrus://runtime-status", st_h.runtime_status());
                }
                "next_wp" => {
                    tauri::async_runtime::spawn(async move {
                        let _lock = st_h.reconcile_lock.lock().await;
                        let next_id = {
                            let list = st_h.wallpapers.read().ok();
                            let active_id = st_h
                                .active_windows
                                .lock()
                                .ok()
                                .and_then(|m| m.values().next().map(|e| e.wallpaper_id.clone()));
                            list.and_then(|items| {
                                if items.is_empty() {
                                    return None;
                                }
                                match active_id {
                                    None => Some(items[0].id.clone()),
                                    Some(cur) => {
                                        let idx =
                                            items.iter().position(|w| w.id == cur).unwrap_or(0);
                                        Some(items[(idx + 1) % items.len()].id.clone())
                                    }
                                }
                            })
                        };
                        if let Some(id) = next_id {
                            let app_c = app_h.clone();
                            let st_c = Arc::clone(&st_h);
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                let _ = WallpaperManager::apply_wallpaper(&app_c, &st_c, &id, None);
                            })
                            .await;
                        }
                    });
                }
                "stop_all" => {
                    tauri::async_runtime::spawn(async move {
                        let _lock = st_h.reconcile_lock.lock().await;
                        let app_c = app_h.clone();
                        let st_c = Arc::clone(&st_h);
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            WallpaperManager::stop_all(&app_c, &st_c, true);
                        })
                        .await;
                    });
                }
                "quit" => {
                    tauri::async_runtime::spawn_blocking(move || {
                        shutdown_app(&app_h, &st_h);
                    });
                }
                _ => {}
            }
        })
        .on_tray_icon_event(move |tray, event| {
            #[cfg(not(target_os = "macos"))]
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app_h = tray.app_handle().clone();
                let st_h = Arc::clone(&st_click);
                tauri::async_runtime::spawn_blocking(move || {
                    open_or_focus_main_window(&app_h, &st_h);
                });
            }
            #[cfg(target_os = "macos")]
            let _ = (tray, event, &st_click);
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn run() {
    platform::ensure_dpi_awareness();
    let data_dir = storage::resolve_data_dir();
    let _ = storage::ensure_dirs(&data_dir);
    logger::init(&data_dir);

    let mut settings = storage::load_settings(&data_dir);
    settings.run_on_startup = startup::is_startup_enabled();
    let library = storage::load_library(&data_dir);
    let sensors = storage::load_sensors(&data_dir);
    let monitors = platform::enumerate_monitors();
    let token = generate_session_token();

    let state = Arc::new(AppState::new(
        data_dir,
        library,
        settings,
        sensors,
        monitors,
        token,
    ));

    let state_setup = Arc::clone(&state);
    let state_run = Arc::clone(&state);
    let state_single = Arc::clone(&state);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(move |app, _argv, _cwd| {
            let app_h = app.clone();
            let st_h = Arc::clone(&state_single);
            tauri::async_runtime::spawn_blocking(move || {
                open_or_focus_main_window(&app_h, &st_h);
            });
        }))
        .manage(Arc::clone(&state))
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::list_wallpapers,
            commands::add_media_wallpaper,
            commands::add_bundle_wallpaper,
            commands::add_web_wallpaper,
            commands::update_wallpaper,
            commands::toggle_favorite,
            commands::delete_wallpaper,
            commands::apply_wallpaper,
            commands::stop_wallpaper,
            commands::stop_all_wallpapers,
            commands::set_manual_pause,
            commands::list_monitors,
            commands::update_settings,
            commands::preview_taskbar,
            commands::reset_taskbar_defaults,
            commands::set_startup,
            commands::search_locations,
            commands::refresh_weather,
            commands::wallpaper_host_ready,
            commands::open_wallpaper_folder,
            commands::quit_app,
        ])
        .setup(move |app| {
            let res_dir = app.path().resource_dir().ok();
            #[cfg(windows)]
            if let Ok(mut rd) = state_setup.taskbar_resource_dir.write() {
                *rd = res_dir.clone();
            }
            if let Ok(mut lib) = state_setup.wallpapers.write() {
                storage::seed_builtin_wallpapers(&state_setup.data_dir, &mut lib, res_dir.as_deref());
            }

            let handle = app.handle().clone();
            let st_srv = Arc::clone(&state_setup);
            let port = tauri::async_runtime::block_on(protocol::start_server(st_srv))?;
            if let Ok(mut p) = state_setup.server_port.write() {
                *p = port;
            }

            setup_tray(&handle, &state_setup)?;
            mouse_hook::spawn_cursor_worker(handle.clone(), Arc::clone(&state_setup));
            power_guard::spawn_power_guard(handle.clone(), Arc::clone(&state_setup));
            WallpaperManager::spawn_resilience_watcher(handle.clone(), Arc::clone(&state_setup));

            // Periodic weather refresh loop
            let st_wx = Arc::clone(&state_setup);
            let app_wx = handle.clone();
            tauri::async_runtime::spawn(async move {
                let _ = commands::refresh_weather_internal(&app_wx, &st_wx).await;
                loop {
                    let mins = st_wx
                        .settings
                        .read()
                        .map(|s| s.weather_refresh_minutes.max(5))
                        .unwrap_or(15);
                    tokio::time::sleep(std::time::Duration::from_secs(mins as u64 * 60)).await;
                    if st_wx.quitting.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = commands::refresh_weather_internal(&app_wx, &st_wx).await;
                }
            });

            // Restore wallpapers after the Windows event loop has started pumping
            let handle_restore = handle.clone();
            let st_restore = Arc::clone(&state_setup);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                let _lock = st_restore.reconcile_lock.lock().await;
                let app_c = handle_restore.clone();
                let st_c = Arc::clone(&st_restore);
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    WallpaperManager::restore_from_settings(&app_c, &st_c);
                })
                .await;

                #[cfg(windows)]
                {
                    let taskbar_enabled = st_restore
                        .settings
                        .read()
                        .map(|s| s.taskbar.enabled)
                        .unwrap_or(false);
                    if taskbar_enabled {
                        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                        let app_tb = handle_restore.clone();
                        let st_tb = Arc::clone(&st_restore);
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            taskbar::sync_taskbar(&app_tb, &st_tb, None);
                        })
                        .await;
                    }
                }
            });

            let launched_minimized = std::env::args().any(|a| a == "--minimized");
            if launched_minimized {
                #[cfg(target_os = "macos")]
                let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            } else {
                open_or_focus_main_window(&handle, &state_setup);
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Papyrus");

    app.run(move |app_handle, event| {
        match event {
            RunEvent::ExitRequested { api, .. } => {
                if !state_run.quitting.load(Ordering::Relaxed) {
                    api.prevent_exit();
                } else {
                    WallpaperManager::stop_all(app_handle, &state_run, false);
                }
            }
            #[cfg(target_os = "macos")]
            RunEvent::Reopen {
                has_visible_windows,
                ..
            } => {
                if !has_visible_windows {
                    open_or_focus_main_window(app_handle, &state_run);
                }
            }
            _ => {}
        }
    });
}
