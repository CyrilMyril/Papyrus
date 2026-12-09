use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperType {
    Video,
    Image,
    AnimatedImage,
    HtmlBundle,
    WebUrl,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityTag {
    Cursor,
    Weather,
    Location,
    Clock,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    Cover,
    Contain,
    Fill,
}

impl Default for FitMode {
    fn default() -> Self {
        Self::Cover
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    Independent,
    Duplicate,
    Span,
}

impl Default for DisplayMode {
    fn default() -> Self {
        Self::Independent
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

impl Default for ThemePreference {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarStyle {
    Default,
    Solid,
    Acrylic,
    Blur,
    Transparent,
}

impl Default for TaskbarStyle {
    fn default() -> Self {
        Self::Acrylic
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarLayout {
    FullWidth,
    SplitDock,
    CompactBar,
}

impl Default for TaskbarLayout {
    fn default() -> Self {
        Self::FullWidth
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub style: TaskbarStyle,
    #[serde(default)]
    pub layout: TaskbarLayout,
    #[serde(default = "default_taskbar_tint")]
    pub tint_color: String,
    #[serde(default = "default_taskbar_opacity")]
    pub opacity: f32,
    #[serde(default = "default_taskbar_radius")]
    pub corner_radius: u32,
    #[serde(default = "default_taskbar_bottom_margin")]
    pub bottom_margin: u32,
    #[serde(default = "default_taskbar_side_margin")]
    pub side_margin: u32,
    #[serde(default = "default_taskbar_dock_padding")]
    pub dock_padding: u32,
    #[serde(default = "default_true")]
    pub show_border: bool,
    #[serde(default = "default_true")]
    pub apply_to_secondary: bool,
    #[serde(default = "default_true")]
    pub maximized_override_enabled: bool,
    #[serde(default = "default_maximized_style")]
    pub maximized_style: TaskbarStyle,
    #[serde(default = "default_true")]
    pub maximized_full_width: bool,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            style: TaskbarStyle::Acrylic,
            layout: TaskbarLayout::FullWidth,
            tint_color: default_taskbar_tint(),
            opacity: default_taskbar_opacity(),
            corner_radius: default_taskbar_radius(),
            bottom_margin: default_taskbar_bottom_margin(),
            side_margin: default_taskbar_side_margin(),
            dock_padding: default_taskbar_dock_padding(),
            show_border: true,
            apply_to_secondary: true,
            maximized_override_enabled: true,
            maximized_style: TaskbarStyle::Solid,
            maximized_full_width: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarStatus {
    pub active: bool,
    pub connected: bool,
    pub tracked_frames: u32,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallpaperSettings {
    #[serde(default)]
    pub volume: f32,
    #[serde(default = "default_true")]
    pub muted: bool,
    #[serde(default = "default_one")]
    pub playback_rate: f32,
    #[serde(default)]
    pub fit: FitMode,
    #[serde(default = "default_one")]
    pub zoom: f32,
    #[serde(default)]
    pub offset_x: f32,
    #[serde(default)]
    pub offset_y: f32,
    #[serde(default)]
    pub fps_override: Option<u32>,
    #[serde(default)]
    pub quality_override: Option<f32>,
    #[serde(default = "default_true")]
    pub cursor_enabled: bool,
}

impl Default for WallpaperSettings {
    fn default() -> Self {
        Self {
            volume: 0.0,
            muted: true,
            playback_rate: 1.0,
            fit: FitMode::Cover,
            zoom: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            fps_override: None,
            quality_override: None,
            cursor_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WallpaperItem {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub source_url: Option<String>,
    pub description: Option<String>,
    pub wallpaper_type: WallpaperType,
    /// Relative path from Papyrus data dir (if copied/builtin), absolute path (if linked), or URL (if WebUrl)
    pub entry_path: String,
    pub thumbnail_path: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityTag>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub copied_to_library: bool,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    #[serde(default)]
    pub settings: WallpaperSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub is_primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LocationData {
    pub city: String,
    pub region: Option<String>,
    pub country: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WeatherData {
    pub temperature_c: f64,
    pub temperature_f: f64,
    pub apparent_c: f64,
    pub apparent_f: f64,
    pub humidity: i32,
    pub wind_kph: f64,
    pub cloud_cover: i32,
    pub weather_code: i32,
    pub condition: String,
    pub description: String,
    pub is_day: bool,
    pub sunrise: Option<String>,
    pub sunset: Option<String>,
    pub unit: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SensorSnapshot {
    pub weather: Option<WeatherData>,
    pub location: Option<LocationData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub monitor_assignments: HashMap<String, String>,
    #[serde(default)]
    pub span_wallpaper_id: Option<String>,
    #[serde(default = "default_fps")]
    pub global_fps_cap: u32,
    #[serde(default = "default_one")]
    pub quality_scale: f32,
    #[serde(default = "default_true")]
    pub hardware_acceleration: bool,
    #[serde(default = "default_true")]
    pub pause_on_fullscreen: bool,
    #[serde(default)]
    pub pause_on_maximized: bool,
    #[serde(default = "default_true")]
    pub pause_on_battery: bool,
    #[serde(default = "default_true")]
    pub pause_on_lock: bool,
    #[serde(default = "default_true")]
    pub pause_per_monitor: bool,
    #[serde(default = "default_true")]
    pub cursor_tracking_global: bool,
    #[serde(default = "default_true")]
    pub cursor_only_on_desktop: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub run_on_startup: bool,
    #[serde(default)]
    pub theme: ThemePreference,
    #[serde(default = "default_unit_c")]
    pub weather_unit: String,
    #[serde(default = "default_loc_auto")]
    pub location_mode: String,
    #[serde(default)]
    pub manual_location: Option<LocationData>,
    #[serde(default = "default_refresh_min")]
    pub weather_refresh_minutes: u32,
    #[serde(default)]
    pub taskbar: TaskbarSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            display_mode: DisplayMode::Independent,
            monitor_assignments: HashMap::new(),
            span_wallpaper_id: None,
            global_fps_cap: 60,
            quality_scale: 1.0,
            hardware_acceleration: true,
            pause_on_fullscreen: true,
            pause_on_maximized: false,
            pause_on_battery: true,
            pause_on_lock: true,
            pause_per_monitor: true,
            cursor_tracking_global: true,
            cursor_only_on_desktop: false,
            minimize_to_tray: true,
            run_on_startup: false,
            theme: ThemePreference::System,
            weather_unit: "c".to_string(),
            location_mode: "auto".to_string(),
            manual_location: None,
            weather_refresh_minutes: 15,
            taskbar: TaskbarSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub paused: bool,
    pub manual_paused: bool,
    pub pause_reason: Option<String>,
    pub paused_monitors: Vec<String>,
    pub active_wallpaper_ids: HashMap<String, String>,
    pub server_port: u16,
    pub session_token: String,
    pub desktop_mode: String,
    pub on_battery: bool,
    #[serde(default)]
    pub taskbar_status: TaskbarStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub wallpapers: Vec<WallpaperItem>,
    pub settings: AppSettings,
    pub monitors: Vec<MonitorInfo>,
    pub sensors: SensorSnapshot,
    pub runtime: RuntimeStatus,
    pub library_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMediaRequest {
    pub path: String,
    pub name: Option<String>,
    pub author: Option<String>,
    pub copy_to_library: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddBundleRequest {
    pub path: String,
    pub name: Option<String>,
    pub author: Option<String>,
    pub source_url: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityTag>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddWebUrlRequest {
    pub url: String,
    pub name: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityTag>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWallpaperRequest {
    pub id: String,
    pub name: Option<String>,
    pub author: Option<String>,
    pub source_url: Option<String>,
    pub description: Option<String>,
    pub capabilities: Option<Vec<CapabilityTag>>,
    pub favorite: Option<bool>,
    pub settings: Option<WallpaperSettings>,
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

fn default_fps() -> u32 {
    60
}

fn default_unit_c() -> String {
    "c".to_string()
}

fn default_loc_auto() -> String {
    "auto".to_string()
}

fn default_refresh_min() -> u32 {
    15
}

fn default_taskbar_tint() -> String {
    "#181614".to_string()
}

fn default_taskbar_opacity() -> f32 {
    0.62
}

fn default_taskbar_radius() -> u32 {
    12
}

fn default_taskbar_bottom_margin() -> u32 {
    4
}

fn default_taskbar_side_margin() -> u32 {
    25
}

/// Clamps Compact Bar compactness percentage into `0..=100`.
pub fn normalize_side_margin_pct(raw: u32) -> u32 {
    raw.min(100)
}

fn default_taskbar_dock_padding() -> u32 {
    10
}

fn default_maximized_style() -> TaskbarStyle {
    TaskbarStyle::Solid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_settings_defaults_and_framing_roundtrip() {
        let legacy_json = r#"{"volume":0.5,"muted":false,"playbackRate":1.0,"fit":"cover","fpsOverride":null,"qualityOverride":null,"cursorEnabled":true}"#;
        let parsed: WallpaperSettings = serde_json::from_str(legacy_json).expect("legacy settings");
        assert_eq!(parsed.zoom, 1.0);
        assert_eq!(parsed.offset_x, 0.0);
        assert_eq!(parsed.offset_y, 0.0);

        let framed = WallpaperSettings {
            zoom: 1.35,
            offset_x: -12.0,
            offset_y: 8.0,
            ..Default::default()
        };
        let out = serde_json::to_string(&framed).expect("serialize framed");
        let back: WallpaperSettings = serde_json::from_str(&out).expect("deserialize framed");
        assert!((back.zoom - 1.35).abs() < 0.001);
        assert!((back.offset_x - (-12.0)).abs() < 0.001);
        assert!((back.offset_y - 8.0).abs() < 0.001);
    }

    #[test]
    fn app_settings_hardware_acceleration_defaults_true_and_roundtrips() {
        let legacy_json = r#"{"globalFpsCap":60,"qualityScale":1.0}"#;
        let parsed: AppSettings = serde_json::from_str(legacy_json).expect("legacy app settings");
        assert!(parsed.hardware_acceleration);

        let mut custom = AppSettings::default();
        assert!(custom.hardware_acceleration);
        custom.hardware_acceleration = false;
        let out = serde_json::to_string(&custom).expect("serialize app settings");
        let back: AppSettings = serde_json::from_str(&out).expect("deserialize app settings");
        assert!(!back.hardware_acceleration);
    }

    #[test]
    fn app_settings_taskbar_defaults_and_roundtrip() {
        let legacy_json = r#"{"globalFpsCap":60}"#;
        let parsed: AppSettings = serde_json::from_str(legacy_json).expect("legacy app settings");
        assert!(!parsed.taskbar.enabled);
        assert_eq!(parsed.taskbar.style, TaskbarStyle::Acrylic);
        assert_eq!(parsed.taskbar.layout, TaskbarLayout::FullWidth);
        assert_eq!(parsed.taskbar.tint_color, "#181614");
        assert_eq!(parsed.taskbar.corner_radius, 12);

        let mut custom = AppSettings::default();
        assert_eq!(custom.taskbar.side_margin, 25);
        assert_eq!(normalize_side_margin_pct(0), 0);
        assert_eq!(normalize_side_margin_pct(65), 65);
        assert_eq!(normalize_side_margin_pct(240), 100);
        custom.taskbar.enabled = true;
        custom.taskbar.layout = TaskbarLayout::SplitDock;
        custom.taskbar.style = TaskbarStyle::Blur;
        custom.taskbar.tint_color = "#0F172A".into();
        custom.taskbar.opacity = 0.45;
        custom.taskbar.corner_radius = 16;

        let out = serde_json::to_string(&custom).expect("serialize taskbar settings");
        let back: AppSettings = serde_json::from_str(&out).expect("deserialize taskbar settings");
        assert_eq!(back.taskbar, custom.taskbar);
    }
}
