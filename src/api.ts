import { invoke } from '@tauri-apps/api/core';
import type {
  AppSettings,
  BootstrapState,
  CapabilityTag,
  LocationData,
  MonitorInfo,
  RuntimeStatus,
  SensorSnapshot,
  TaskbarSettings,
  TaskbarStatus,
  WallpaperItem,
  WallpaperSettings,
} from './types';

export const api = {
  getBootstrapState: () => invoke<BootstrapState>('get_bootstrap_state'),
  listWallpapers: () => invoke<WallpaperItem[]>('list_wallpapers'),

  addMediaWallpaper: (req: {
    path: string;
    name?: string;
    author?: string;
    copyToLibrary: boolean;
  }) => invoke<WallpaperItem>('add_media_wallpaper', { req }),

  addBundleWallpaper: (req: {
    path: string;
    name?: string;
    author?: string;
    sourceUrl?: string;
    description?: string;
    capabilities: CapabilityTag[];
  }) => invoke<WallpaperItem>('add_bundle_wallpaper', { req }),

  addWebWallpaper: (req: {
    url: string;
    name?: string;
    author?: string;
    description?: string;
    capabilities: CapabilityTag[];
  }) => invoke<WallpaperItem>('add_web_wallpaper', { req }),

  updateWallpaper: (req: {
    id: string;
    name?: string;
    author?: string;
    sourceUrl?: string;
    description?: string;
    capabilities?: CapabilityTag[];
    favorite?: boolean;
    settings?: WallpaperSettings;
  }) => invoke<WallpaperItem>('update_wallpaper', { req }),

  toggleFavorite: (id: string) => invoke<WallpaperItem>('toggle_favorite', { id }),
  deleteWallpaper: (id: string) => invoke<void>('delete_wallpaper', { id }),

  applyWallpaper: (id: string, monitorId?: string) =>
    invoke<RuntimeStatus>('apply_wallpaper', { id, monitorId: monitorId ?? null }),

  stopWallpaper: (slotKey: string) =>
    invoke<RuntimeStatus>('stop_wallpaper', { slotKey }),

  stopAllWallpapers: () => invoke<RuntimeStatus>('stop_all_wallpapers'),

  setManualPause: (paused: boolean) =>
    invoke<RuntimeStatus>('set_manual_pause', { paused }),

  listMonitors: () => invoke<MonitorInfo[]>('list_monitors'),

  updateSettings: (settings: AppSettings) =>
    invoke<AppSettings>('update_settings', { settings }),

  previewTaskbar: (taskbar: TaskbarSettings) =>
    invoke<TaskbarStatus>('preview_taskbar', { taskbar }),

  resetTaskbarDefaults: () =>
    invoke<AppSettings>('reset_taskbar_defaults'),

  setStartup: (enabled: boolean) => invoke<boolean>('set_startup', { enabled }),

  searchLocations: (query: string) =>
    invoke<LocationData[]>('search_locations', { query }),

  refreshWeather: () => invoke<SensorSnapshot>('refresh_weather'),

  wallpaperHostReady: (slotKey: string) =>
    invoke<void>('wallpaper_host_ready', { slotKey }),

  openWallpaperFolder: (id?: string) =>
    invoke<void>('open_wallpaper_folder', { id: id ?? null }),

  quitApp: () => invoke<void>('quit_app'),
};

export function mediaUrl(port: number, token: string, id: string): string {
  return `http://127.0.0.1:${port}/s/${token}/media/${encodeURIComponent(id)}`;
}

export function thumbUrl(port: number, token: string, id: string): string {
  return `http://127.0.0.1:${port}/s/${token}/thumb/${encodeURIComponent(id)}`;
}

export function bundleEntryUrl(port: number, token: string, id: string): string {
  return `http://127.0.0.1:${port}/s/${token}/bundle/${encodeURIComponent(id)}/`;
}
