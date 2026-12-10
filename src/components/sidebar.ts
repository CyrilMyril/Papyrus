import type { RuntimeStatus, ViewId } from '../types';
import { IS_MACOS } from '../utils';

interface SidebarProps {
  activeView: ViewId;
  runtime: RuntimeStatus;
  onNavigate: (view: ViewId) => void;
  onTogglePause: () => void;
  onStopAll: () => void;
  onQuit: () => void;
}

const NAV_ITEMS: { id: ViewId; label: string; icon: string }[] = [
  {
    id: 'library',
    label: 'Library',
    icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="4" width="7" height="7" rx="1.5"/><rect x="14" y="4" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg>',
  },
  {
    id: 'displays',
    label: 'Displays',
    icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="2" y="4" width="20" height="13" rx="2"/><path d="M8 21h8M12 17v4"/></svg>',
  },
  {
    id: 'taskbar',
    label: 'Taskbar',
    icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="2" y="4" width="20" height="16" rx="2"/><rect x="5" y="15" width="14" height="2.6" rx="1.2"/></svg>',
  },
  {
    id: 'performance',
    label: 'Efficiency',
    icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M13 2L4 14h7l-1 8 9-12h-7l1-8z"/></svg>',
  },
  {
    id: 'sensors',
    label: 'Weather & Sensors',
    icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/></svg>',
  },
  {
    id: 'settings',
    label: 'Settings',
    icon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>',
  },
];

export function renderSidebar(container: HTMLElement, props: SidebarProps): void {
  const activeCount = Object.keys(props.runtime.activeWallpaperIds).length;
  const dotClass =
    activeCount === 0
      ? 'status-dot'
      : props.runtime.paused
      ? 'status-dot paused'
      : 'status-dot active';
  const statusLabel =
    activeCount === 0
      ? 'No active wallpaper'
      : props.runtime.paused
      ? props.runtime.pauseReason || 'Paused'
      : props.runtime.pausedMonitors.length > 0 && props.runtime.pauseReason
      ? props.runtime.pauseReason
      : `Active (${activeCount} ${activeCount === 1 ? 'display' : 'displays'})`;

  container.innerHTML = `
    <div class="brand">
      <div class="brand-title">Papyrus</div>
      <div class="brand-sub">Live Desktop Engine</div>
    </div>

    <nav class="nav-list" aria-label="Primary">
      ${NAV_ITEMS.filter((item) => !IS_MACOS || item.id !== 'taskbar')
        .map(
        (item) => `
        <button
          type="button"
          class="nav-btn"
          data-view="${item.id}"
          ${props.activeView === item.id ? 'aria-current="page"' : ''}
        >
          ${item.icon}
          <span class="nav-label">${item.label}</span>
        </button>`
      ).join('')}
    </nav>

    <div class="sidebar-footer">
      <div class="status-row">
        <span class="${dotClass}"></span>
        <span class="sidebar-status-text">${statusLabel}</span>
      </div>
      <div class="sidebar-footer-actions">
        <button type="button" class="btn btn-sm sidebar-pause-btn" id="sb-pause-btn" ${
          activeCount === 0 ? 'disabled' : ''
        }>
          ${props.runtime.manualPaused ? 'Resume' : 'Pause'}
        </button>
        <button type="button" class="btn btn-sm btn-ghost" id="sb-stop-btn" ${
          activeCount === 0 ? 'disabled' : ''
        }>
          Stop
        </button>
      </div>
      <button type="button" class="btn btn-sm btn-ghost sidebar-quit-btn" id="sb-quit-btn">
        Quit Papyrus
      </button>
    </div>
  `;

  container.querySelectorAll<HTMLButtonElement>('[data-view]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const view = btn.dataset.view as ViewId;
      props.onNavigate(view);
    });
  });

  container.querySelector('#sb-pause-btn')?.addEventListener('click', props.onTogglePause);
  container.querySelector('#sb-stop-btn')?.addEventListener('click', props.onStopAll);
  container.querySelector('#sb-quit-btn')?.addEventListener('click', props.onQuit);
}
