use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};

use crate::models::{
    AppSettings, MonitorInfo, RuntimeStatus, SensorSnapshot, TaskbarStatus, WallpaperItem,
};

#[derive(Debug, Clone)]
pub struct ActiveWindowEntry {
    pub slot_key: String,
    pub window_label: String,
    pub wallpaper_id: String,
    pub monitor_id: Option<String>,
    pub rect: (i32, i32, i32, i32),
    pub scale_factor: f64,
    pub is_external: bool,
    pub hardware_acceleration: bool,
    pub cursor_enabled: bool,
    pub effective_fps: u32,
    pub effective_quality: f32,
    pub paused: bool,
    pub ready: bool,
    pub attached: bool,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub wallpapers: RwLock<Vec<WallpaperItem>>,
    pub settings: RwLock<AppSettings>,
    pub sensors: RwLock<SensorSnapshot>,
    pub monitors: RwLock<Vec<MonitorInfo>>,
    pub active_windows: Mutex<HashMap<String, ActiveWindowEntry>>,
    pub reconcile_lock: tokio::sync::Mutex<()>,
    pub next_window_gen: AtomicU64,
    pub manual_paused: AtomicBool,
    pub global_pause_reason: RwLock<Option<String>>,
    pub per_monitor_pause_reason: RwLock<Option<String>>,
    pub paused_monitors: RwLock<HashSet<String>>,
    pub on_battery: AtomicBool,
    pub taskbar_primary_maximized: AtomicBool,
    pub taskbar_secondary_maximized: AtomicBool,
    pub taskbar_status: RwLock<TaskbarStatus>,
    pub taskbar_resource_dir: RwLock<Option<PathBuf>>,
    pub desktop_mode: RwLock<String>,
    pub server_port: RwLock<u16>,
    pub session_token: String,
    pub quitting: AtomicBool,
    pub cursor_wake: Arc<(Mutex<bool>, Condvar)>,
}

impl AppState {
    pub fn new(
        data_dir: PathBuf,
        wallpapers: Vec<WallpaperItem>,
        settings: AppSettings,
        sensors: SensorSnapshot,
        monitors: Vec<MonitorInfo>,
        session_token: String,
    ) -> Self {
        Self {
            data_dir,
            wallpapers: RwLock::new(wallpapers),
            settings: RwLock::new(settings),
            sensors: RwLock::new(sensors),
            monitors: RwLock::new(monitors),
            active_windows: Mutex::new(HashMap::new()),
            reconcile_lock: tokio::sync::Mutex::new(()),
            next_window_gen: AtomicU64::new(1),
            manual_paused: AtomicBool::new(false),
            global_pause_reason: RwLock::new(None),
            per_monitor_pause_reason: RwLock::new(None),
            paused_monitors: RwLock::new(HashSet::new()),
            on_battery: AtomicBool::new(false),
            taskbar_primary_maximized: AtomicBool::new(false),
            taskbar_secondary_maximized: AtomicBool::new(false),
            taskbar_status: RwLock::new(TaskbarStatus::default()),
            taskbar_resource_dir: RwLock::new(None),
            desktop_mode: RwLock::new("detecting".to_string()),
            server_port: RwLock::new(0),
            session_token,
            quitting: AtomicBool::new(false),
            cursor_wake: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    pub fn next_window_id(&self) -> u64 {
        self.next_window_gen.fetch_add(1, Ordering::Relaxed)
    }

    pub fn notify_cursor_worker(&self) {
        let (lock, cvar) = &*self.cursor_wake;
        if let Ok(mut flag) = lock.lock() {
            *flag = true;
            cvar.notify_all();
        }
    }

    pub fn runtime_status(&self) -> RuntimeStatus {
        let manual_paused = self.manual_paused.load(Ordering::Relaxed);
        let global_reason = self
            .global_pause_reason
            .read()
            .ok()
            .and_then(|g| g.clone());
        let per_monitor_reason = self
            .per_monitor_pause_reason
            .read()
            .ok()
            .and_then(|g| g.clone());
        let paused_monitors: Vec<String> = self
            .paused_monitors
            .read()
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        let (active_wallpaper_ids, total_active, paused_active) = self
            .active_windows
            .lock()
            .map(|m| {
                let ids = m
                    .iter()
                    .map(|(k, v)| (k.clone(), v.wallpaper_id.clone()))
                    .collect();
                let total = m.len();
                let paused_cnt = m.values().filter(|v| v.paused).count();
                (ids, total, paused_cnt)
            })
            .unwrap_or_default();
        let server_port = self.server_port.read().map(|p| *p).unwrap_or(0);
        let desktop_mode = self
            .desktop_mode
            .read()
            .map(|d| d.clone())
            .unwrap_or_else(|_| "unknown".to_string());
        let on_battery = self.on_battery.load(Ordering::Relaxed);
        let taskbar_status = self
            .taskbar_status
            .read()
            .map(|t| t.clone())
            .unwrap_or_default();

        let all_active_paused = total_active > 0 && paused_active == total_active;
        let paused = manual_paused || global_reason.is_some() || all_active_paused;

        let pause_reason = if manual_paused {
            Some("Paused manually".to_string())
        } else if global_reason.is_some() {
            global_reason
        } else if all_active_paused {
            per_monitor_reason.or_else(|| Some("Fullscreen app active".to_string()))
        } else if paused_active > 0 {
            Some(format!("Paused on {paused_active} of {total_active} displays"))
        } else {
            None
        };

        RuntimeStatus {
            paused,
            manual_paused,
            pause_reason,
            paused_monitors,
            active_wallpaper_ids,
            server_port,
            session_token: self.session_token.clone(),
            desktop_mode,
            on_battery,
            taskbar_status,
        }
    }
}
