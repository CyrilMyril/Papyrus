import { listen } from '@tauri-apps/api/event';
import { api } from './api';
import { openAddWallpaperDialog } from './components/addDialog';
import { openDetailDialog } from './components/detailDrawer';
import { renderDisplaysView } from './components/displaysView';
import { renderPerformanceView } from './components/performanceView';
import { renderSensorsView } from './components/sensorsView';
import { renderSettingsView } from './components/settingsView';
import { renderSidebar } from './components/sidebar';
import { renderTaskbarView, updateTaskbarStatusBadge } from './components/taskbarView';
import { type LibraryFilterState, renderLibraryToolbar } from './components/toolbar';
import { renderWallpaperGrid } from './components/wallpaperGrid';
import type {
  AppSettings,
  CapabilityTag,
  MonitorInfo,
  RuntimeStatus,
  SensorSnapshot,
  ThemePreference,
  ViewId,
  WallpaperItem,
} from './types';
import { applyColorScheme, IS_MACOS, runViewTransition, showToast } from './utils';

const sidebarEl = document.getElementById('sidebar')!;
const topbarEl = document.getElementById('topbar')!;
const viewEl = document.getElementById('view-container')!;
const addDialogEl = document.getElementById('add-dialog') as HTMLDialogElement;
const detailDialogEl = document.getElementById('detail-dialog') as HTMLDialogElement;

let activeView: ViewId = 'library';
let wallpapers: WallpaperItem[] = [];
let settings: AppSettings;
let monitors: MonitorInfo[] = [];
let sensors: SensorSnapshot = { weather: null, location: null };
let runtime: RuntimeStatus;
let libraryDir = '';

const filterState: LibraryFilterState = {
  search: '',
  typeFilter: 'all',
  capFilters: new Set<CapabilityTag>(),
  sortMode: 'recent',
};

let gridHostEl: HTMLElement | null = null;

function getFilteredWallpapers(): WallpaperItem[] {
  const q = filterState.search.trim().toLowerCase();
  const filtered = wallpapers.filter((w) => {
    if (filterState.typeFilter === 'favorites' && !w.favorite) return false;
    if (filterState.typeFilter === 'interactive' && w.wallpaperType !== 'html_bundle') return false;
    if (filterState.typeFilter === 'video' && w.wallpaperType !== 'video') return false;
    if (filterState.typeFilter === 'web' && w.wallpaperType !== 'web_url') return false;
    if (
      filterState.typeFilter === 'image' &&
      w.wallpaperType !== 'image' &&
      w.wallpaperType !== 'animated_image'
    ) {
      return false;
    }

    for (const cap of filterState.capFilters) {
      if (!w.capabilities.includes(cap)) return false;
    }

    if (q) {
      const hay = `${w.name} ${w.author ?? ''} ${w.description ?? ''} ${w.capabilities.join(' ')}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  filtered.sort((a, b) => {
    switch (filterState.sortMode) {
      case 'recent':
        return (b.lastUsedAt ?? 0) - (a.lastUsedAt ?? 0) || b.createdAt - a.createdAt;
      case 'newest':
        return b.createdAt - a.createdAt;
      case 'name_asc':
        return a.name.localeCompare(b.name);
      case 'name_desc':
        return b.name.localeCompare(a.name);
      case 'type':
        return a.wallpaperType.localeCompare(b.wallpaperType) || a.name.localeCompare(b.name);
    }
  });

  return filtered;
}

function renderTopbar(): void {
  const titles: Record<ViewId, { title: string; sub: string }> = {
    library: {
      title: 'Wallpaper Library',
      sub: `${wallpapers.length} ${wallpapers.length === 1 ? 'wallpaper' : 'wallpapers'} · Local & interactive`,
    },
    displays: {
      title: 'Displays',
      sub: 'Multi-monitor layout and per-screen assignments',
    },
    taskbar: {
      title: 'Taskbar',
      sub: 'Backdrop transparency, floating dock layout, and multi-monitor Chrome styling',
    },
    performance: {
      title: 'Efficiency & Power Guard',
      sub: 'Automatic pausing, FPS caps, and render quality scaling',
    },
    sensors: {
      title: 'Weather & Sensors',
      sub: 'Live Open-Meteo weather, city location, and creator SDK',
    },
    settings: {
      title: 'Settings',
      sub: IS_MACOS
        ? 'Launch at login, theme preference, and menu bar lifecycle'
        : 'Windows startup, theme preference, and system tray lifecycle',
    },
  };

  const info = titles[activeView];
  const activeCount = Object.keys(runtime.activeWallpaperIds).length;

  topbarEl.innerHTML = `
    <div class="topbar-title-group">
      <h1 class="topbar-title">${info.title}</h1>
      <p class="topbar-subtitle">${info.sub}</p>
    </div>
    <div class="topbar-actions">
      ${
        activeCount > 0
          ? `<button type="button" class="btn" id="tb-pause-btn">${
              runtime.manualPaused ? 'Resume Wallpaper' : 'Pause Wallpaper'
            }</button>`
          : ''
      }
      <button type="button" class="btn btn-primary" id="tb-add-btn">+ Add Wallpaper</button>
    </div>
  `;

  topbarEl.querySelector('#tb-pause-btn')?.addEventListener('click', toggleManualPause);
  topbarEl.querySelector('#tb-add-btn')?.addEventListener('click', openAddFlow);
}

function renderSidebarPanel(): void {
  renderSidebar(sidebarEl, {
    activeView,
    runtime,
    onNavigate: (v) => {
      activeView = IS_MACOS && v === 'taskbar' ? 'library' : v;
      renderAll();
    },
    onTogglePause: toggleManualPause,
    onStopAll: async () => {
      runtime = await api.stopAllWallpapers();
      renderChrome();
      if (activeView === 'library') renderGridOnly(false);
      else renderActiveView();
      showToast('All wallpapers stopped');
    },
    onQuit: () => {
      api.quitApp().catch(() => {});
    },
  });
}

function renderChrome(): void {
  renderSidebarPanel();
  renderTopbar();
}

function renderGridOnly(animate = true): void {
  if (!gridHostEl) return;
  const shown = getFilteredWallpapers();
  const update = () => {
    if (!gridHostEl) return;
    renderWallpaperGrid(gridHostEl, {
      items: shown,
      runtime,
      monitors,
      onApply: handleApplyWallpaper,
      onStopSlot: handleStopSlot,
      onInspect: handleInspectWallpaper,
      onToggleFavorite: handleToggleFavorite,
      onOpenFolder: (item) => api.openWallpaperFolder(item.id).catch(() => {}),
      onDelete: handleDeleteWallpaper,
      onOpenAdd: openAddFlow,
    });
  };
  if (animate) runViewTransition(update);
  else update();
}

function renderActiveView(): void {
  if (IS_MACOS && activeView === 'taskbar') {
    activeView = 'library';
  }
  if (activeView === 'library') {
    viewEl.innerHTML = `<div id="lib-toolbar"></div><div id="lib-grid"></div>`;
    const toolbarHost = document.getElementById('lib-toolbar')!;
    gridHostEl = document.getElementById('lib-grid')!;

    const redrawToolbar = () => {
      renderLibraryToolbar(toolbarHost, {
        filter: filterState,
        totalCount: wallpapers.length,
        shownCount: getFilteredWallpapers().length,
        onSearchChange: (q) => {
          filterState.search = q;
          renderGridOnly(true);
        },
        onTypeFilterChange: (tf) => {
          filterState.typeFilter = tf;
          redrawToolbar();
          renderGridOnly(true);
        },
        onToggleCap: (cap) => {
          if (filterState.capFilters.has(cap)) filterState.capFilters.delete(cap);
          else filterState.capFilters.add(cap);
          redrawToolbar();
          renderGridOnly(true);
        },
        onSortChange: (sort) => {
          filterState.sortMode = sort;
          renderGridOnly(true);
        },
      });
    };

    redrawToolbar();
    renderGridOnly(false);
    return;
  }

  gridHostEl = null;

  if (activeView === 'displays') {
    renderDisplaysView(viewEl, {
      monitors,
      wallpapers,
      settings,
      runtime,
      onChangeMode: async (mode) => {
        settings = await api.updateSettings({ ...settings, displayMode: mode });
        runtime = (await api.getBootstrapState()).runtime;
        renderChrome();
        renderActiveView();
      },
      onAssignMonitor: async (slot, wpId) => {
        runtime = await api.applyWallpaper(wpId, slot);
        settings = (await api.getBootstrapState()).settings;
        renderChrome();
        renderActiveView();
        showToast('Display updated');
      },
      onClearSlot: async (slot) => {
        runtime = await api.stopWallpaper(slot);
        settings = (await api.getBootstrapState()).settings;
        renderChrome();
        renderActiveView();
      },
      onRefreshMonitors: async () => {
        monitors = await api.listMonitors();
        renderActiveView();
        showToast(`Detected ${monitors.length} display(s)`);
      },
    });
    return;
  }

  if (activeView === 'taskbar' && !IS_MACOS) {
    renderTaskbarView(viewEl, {
      settings,
      status: runtime.taskbarStatus,
      onUpdateSettings: async (next) => {
        settings = await api.updateSettings(next);
        runtime = (await api.getBootstrapState()).runtime;
        renderChrome();
        renderActiveView();
      },
      onPreviewTaskbar: (tb) => {
        api.previewTaskbar(tb).catch(() => {});
      },
      onResetDefaults: async () => {
        settings = await api.resetTaskbarDefaults();
        runtime = (await api.getBootstrapState()).runtime;
        renderChrome();
        renderActiveView();
        showToast('Taskbar restored to Windows defaults');
      },
    });
    return;
  }

  if (activeView === 'performance') {
    renderPerformanceView(viewEl, {
      settings,
      runtime,
      onUpdateSettings: async (next) => {
        const hwChanged = next.hardwareAcceleration !== settings.hardwareAcceleration;
        settings = await api.updateSettings(next);
        renderActiveView();
        if (hwChanged) {
          showToast(
            settings.hardwareAcceleration
              ? 'Hardware acceleration (GPU) enabled'
              : 'Hardware acceleration disabled — rendering on CPU'
          );
        }
      },
    });
    return;
  }

  if (activeView === 'sensors') {
    renderSensorsView(viewEl, {
      settings,
      sensors,
      onUpdateSettings: async (next) => {
        settings = await api.updateSettings(next);
        renderActiveView();
      },
      onRefreshWeather: async () => {
        sensors = await api.refreshWeather();
        renderActiveView();
      },
    });
    return;
  }

  renderSettingsView(viewEl, {
    settings,
    libraryDir,
    onUpdateSettings: async (next) => {
      settings = await api.updateSettings(next);
      renderActiveView();
    },
    onToggleStartup: async (enabled) => {
      try {
        const actual = await api.setStartup(enabled);
        settings = { ...settings, runOnStartup: actual };
        renderActiveView();
        showToast(
          actual
            ? IS_MACOS
              ? 'Launch at login enabled'
              : 'Run on Windows startup enabled'
            : IS_MACOS
            ? 'Launch at login disabled'
            : 'Run on Windows startup disabled'
        );
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
        renderActiveView();
      }
    },
    onChangeTheme: async (theme: ThemePreference) => {
      applyColorScheme(theme);
      settings = await api.updateSettings({ ...settings, theme });
      renderActiveView();
    },
    onOpenLibraryFolder: () => {
      api.openWallpaperFolder().catch(() => {});
    },
  });
}

function renderAll(): void {
  renderChrome();
  renderActiveView();
}

async function toggleManualPause(): Promise<void> {
  runtime = await api.setManualPause(!runtime.manualPaused);
  renderChrome();
  if (activeView === 'performance') renderActiveView();
}

function openAddFlow(): void {
  openAddWallpaperDialog(addDialogEl, {
    onAdded: async (item, applyNow) => {
      wallpapers = await api.listWallpapers();
      if (applyNow) {
        await handleApplyWallpaper(item);
      } else {
        renderChrome();
        if (activeView === 'library') renderGridOnly(true);
        showToast(`Added "${item.name}"`);
      }
    },
  });
}

async function handleApplyWallpaper(item: WallpaperItem, monitorId?: string): Promise<void> {
  try {
    runtime = await api.applyWallpaper(item.id, monitorId);
    const bs = await api.getBootstrapState();
    settings = bs.settings;
    wallpapers = bs.wallpapers;
    renderChrome();
    if (activeView === 'library') renderGridOnly(false);
    else renderActiveView();
    showToast(`Applied "${item.name}"`);
  } catch (err) {
    showToast(err instanceof Error ? err.message : String(err), true);
  }
}

async function handleStopSlot(slotKey: string): Promise<void> {
  runtime = await api.stopWallpaper(slotKey);
  settings = (await api.getBootstrapState()).settings;
  renderChrome();
  if (activeView === 'library') renderGridOnly(false);
  else renderActiveView();
}

function handleInspectWallpaper(item: WallpaperItem): void {
  openDetailDialog(detailDialogEl, {
    item,
    monitors,
    onUpdated: (updated) => {
      wallpapers = wallpapers.map((w) => (w.id === updated.id ? updated : w));
      if (activeView === 'library') renderGridOnly(false);
    },
    onApply: handleApplyWallpaper,
    onDelete: handleDeleteWallpaper,
  });
}

async function handleToggleFavorite(item: WallpaperItem): Promise<void> {
  const updated = await api.toggleFavorite(item.id);
  wallpapers = wallpapers.map((w) => (w.id === updated.id ? updated : w));
  if (activeView === 'library') renderGridOnly(true);
}

async function handleDeleteWallpaper(item: WallpaperItem): Promise<void> {
  try {
    await api.deleteWallpaper(item.id);
    const bs = await api.getBootstrapState();
    wallpapers = bs.wallpapers;
    runtime = bs.runtime;
    settings = bs.settings;
    renderChrome();
    if (activeView === 'library') renderGridOnly(true);
    showToast(`Deleted "${item.name}"`);
  } catch (err) {
    showToast(err instanceof Error ? err.message : String(err), true);
  }
}

async function setupEvents(): Promise<void> {
  // Suppress useless browser right-click menu; allow on text inputs & wallpaper cards
  document.addEventListener('contextmenu', (ev) => {
    const target = ev.target as HTMLElement | null;
    if (!target) {
      ev.preventDefault();
      return;
    }
    if (
      target.closest(
        'input[type="text"], input[type="search"], input[type="url"], input[type="email"], input[type="number"], textarea, [contenteditable="true"]'
      )
    ) {
      return;
    }

    ev.preventDefault();
    const card = target.closest('.wallpaper-card');
    if (!card) return;

    document.querySelectorAll<HTMLElement & { hidePopover?: () => void }>('.action-popover:popover-open').forEach((p) => {
      p.hidePopover?.();
    });

    const pop = card.querySelector<HTMLElement & { showPopover?: () => void }>(
      '.action-popover:not(.action-submenu)'
    );
    if (!pop || typeof pop.showPopover !== 'function') return;

    pop.setAttribute('data-cursor-positioned', 'true');
    pop.style.left = `${ev.clientX}px`;
    pop.style.top = `${ev.clientY}px`;
    pop.showPopover();

    const rect = pop.getBoundingClientRect();
    const maxX = Math.max(8, window.innerWidth - rect.width - 8);
    const maxY = Math.max(8, window.innerHeight - rect.height - 8);
    pop.style.left = `${Math.min(ev.clientX, maxX)}px`;
    pop.style.top = `${Math.min(ev.clientY, maxY)}px`;
  });

  // React to system dark/light changes so Settings reflects live OS state
  const mql = window.matchMedia('(prefers-color-scheme: dark)');
  mql.addEventListener('change', () => {
    if (activeView === 'settings') renderActiveView();
  });

  await listen<RuntimeStatus>('papyrus://runtime-status', (ev) => {
    runtime = ev.payload;
    renderChrome();
    if (activeView === 'library') renderGridOnly(false);
    else if (activeView === 'performance' || activeView === 'displays') renderActiveView();
    else if (activeView === 'taskbar' && !IS_MACOS) updateTaskbarStatusBadge(viewEl, settings, runtime.taskbarStatus);
  });

  await listen<SensorSnapshot>('papyrus://sensors-updated', (ev) => {
    sensors = ev.payload;
    if (activeView === 'sensors') renderActiveView();
  });

  await listen('papyrus://library-changed', async () => {
    wallpapers = await api.listWallpapers();
    renderChrome();
    if (activeView === 'library') renderGridOnly(true);
  });

  await listen<MonitorInfo[]>('papyrus://monitors-changed', (ev) => {
    monitors = ev.payload;
    if (activeView === 'displays') renderActiveView();
  });

  await listen<boolean>('papyrus://manager-visibility', async (ev) => {
    if (!ev.payload) {
      document.querySelectorAll<HTMLVideoElement>('.card-preview video').forEach((v) => v.pause());
    } else {
      const bs = await api.getBootstrapState();
      wallpapers = bs.wallpapers;
      settings = bs.settings;
      monitors = bs.monitors;
      sensors = bs.sensors;
      runtime = bs.runtime;
      renderAll();
    }
  });

  // Tauri native drag-and-drop for local files/folders
  await listen<{ paths: string[] }>('tauri://drag-drop', async (ev) => {
    const paths = ev.payload?.paths ?? [];
    if (paths.length === 0) return;
    for (const p of paths) {
      const lower = p.toLowerCase();
      try {
        if (lower.endsWith('.zip') || lower.endsWith('.html') || lower.endsWith('.htm')) {
          const added = await api.addBundleWallpaper({ path: p, capabilities: [] });
          showToast(`Imported bundle "${added.name}"`);
        } else {
          const added = await api.addMediaWallpaper({ path: p, copyToLibrary: true });
          showToast(`Imported "${added.name}"`);
        }
      } catch (err) {
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    }
    wallpapers = await api.listWallpapers();
    renderChrome();
    if (activeView === 'library') renderGridOnly(true);
  });
}

async function boot(): Promise<void> {
  const bs = await api.getBootstrapState();
  wallpapers = bs.wallpapers;
  settings = bs.settings;
  monitors = bs.monitors;
  sensors = bs.sensors;
  runtime = bs.runtime;
  libraryDir = bs.libraryDir;
  applyColorScheme(settings.theme);

  renderAll();
  await setupEvents();
}

boot().catch((err) => {
  viewEl.innerHTML = `<div class="empty-state"><h3>Failed to initialize Papyrus</h3><p>${String(
    err
  )}</p></div>`;
});
