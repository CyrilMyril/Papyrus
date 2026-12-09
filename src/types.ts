export type WallpaperType =
  | 'video'
  | 'image'
  | 'animated_image'
  | 'html_bundle'
  | 'web_url';

export type CapabilityTag = 'cursor' | 'weather' | 'location' | 'clock';

export type FitMode = 'cover' | 'contain' | 'fill';

export type DisplayMode = 'independent' | 'duplicate' | 'span';

export type ThemePreference = 'system' | 'light' | 'dark';

export type TaskbarStyle = 'default' | 'solid' | 'acrylic' | 'blur' | 'transparent';

export type TaskbarLayout = 'full_width' | 'split_dock' | 'compact_bar';

export interface TaskbarSettings {
  enabled: boolean;
  style: TaskbarStyle;
  layout: TaskbarLayout;
  tintColor: string;
  opacity: number;
  cornerRadius: number;
  bottomMargin: number;
  sideMargin: number;
  dockPadding: number;
  showBorder: boolean;
  applyToSecondary: boolean;
  maximizedOverrideEnabled: boolean;
  maximizedStyle: TaskbarStyle;
  maximizedFullWidth: boolean;
}

export interface TaskbarStatus {
  active: boolean;
  connected: boolean;
  trackedFrames: number;
  message: string | null;
}

export interface WallpaperSettings {
  volume: number;
  muted: boolean;
  playbackRate: number;
  fit: FitMode;
  zoom: number;
  offsetX: number;
  offsetY: number;
  fpsOverride: number | null;
  qualityOverride: number | null;
  cursorEnabled: boolean;
}

export interface WallpaperItem {
  id: string;
  name: string;
  author: string | null;
  sourceUrl: string | null;
  description: string | null;
  wallpaperType: WallpaperType;
  entryPath: string;
  thumbnailPath: string | null;
  capabilities: CapabilityTag[];
  favorite: boolean;
  builtin: boolean;
  copiedToLibrary: boolean;
  createdAt: number;
  lastUsedAt: number | null;
  settings: WallpaperSettings;
}

export interface MonitorInfo {
  id: string;
  name: string;
  isPrimary: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
}

export interface LocationData {
  city: string;
  region: string | null;
  country: string | null;
  latitude: number;
  longitude: number;
  timezone: string | null;
}

export interface WeatherData {
  temperatureC: number;
  temperatureF: number;
  apparentC: number;
  apparentF: number;
  humidity: number;
  windKph: number;
  cloudCover: number;
  weatherCode: number;
  condition: string;
  description: string;
  isDay: boolean;
  sunrise: string | null;
  sunset: string | null;
  unit: string;
  updatedAt: number;
}

export interface SensorSnapshot {
  weather: WeatherData | null;
  location: LocationData | null;
}

export interface AppSettings {
  displayMode: DisplayMode;
  monitorAssignments: Record<string, string>;
  spanWallpaperId: string | null;
  globalFpsCap: number;
  qualityScale: number;
  hardwareAcceleration: boolean;
  pauseOnFullscreen: boolean;
  pauseOnMaximized: boolean;
  pauseOnBattery: boolean;
  pauseOnLock: boolean;
  pausePerMonitor: boolean;
  cursorTrackingGlobal: boolean;
  cursorOnlyOnDesktop: boolean;
  minimizeToTray: boolean;
  runOnStartup: boolean;
  theme: ThemePreference;
  weatherUnit: 'c' | 'f';
  locationMode: 'auto' | 'manual';
  manualLocation: LocationData | null;
  weatherRefreshMinutes: number;
  taskbar: TaskbarSettings;
}

export interface RuntimeStatus {
  paused: boolean;
  manualPaused: boolean;
  pauseReason: string | null;
  pausedMonitors: string[];
  activeWallpaperIds: Record<string, string>;
  serverPort: number;
  sessionToken: string;
  desktopMode: string;
  onBattery: boolean;
  taskbarStatus: TaskbarStatus;
}

export interface BootstrapState {
  wallpapers: WallpaperItem[];
  settings: AppSettings;
  monitors: MonitorInfo[];
  sensors: SensorSnapshot;
  runtime: RuntimeStatus;
  libraryDir: string;
}

export type ViewId =
  | 'library'
  | 'displays'
  | 'taskbar'
  | 'performance'
  | 'sensors'
  | 'settings';

export type SortMode = 'recent' | 'newest' | 'name_asc' | 'name_desc' | 'type';

export type TypeFilter =
  | 'all'
  | 'interactive'
  | 'video'
  | 'web'
  | 'image'
  | 'favorites';
