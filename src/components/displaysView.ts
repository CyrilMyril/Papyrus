import type { AppSettings, DisplayMode, MonitorInfo, RuntimeStatus, WallpaperItem } from '../types';
import { escapeHtml, IS_MACOS } from '../utils';

interface DisplaysViewProps {
  monitors: MonitorInfo[];
  wallpapers: WallpaperItem[];
  settings: AppSettings;
  runtime: RuntimeStatus;
  onChangeMode: (mode: DisplayMode) => void;
  onAssignMonitor: (monitorId: string, wallpaperId: string) => void;
  onClearSlot: (slotKey: string) => void;
  onRefreshMonitors: () => void;
}

interface BoxRect {
  monitor: MonitorInfo;
  left: number;
  top: number;
  width: number;
  height: number;
}

let activeCanvasObserver: ResizeObserver | null = null;

function computeMonitorLayout(
  monitors: MonitorInfo[],
  canvasW: number,
  canvasH: number,
  padding = 20
): BoxRect[] {
  if (monitors.length === 0) return [];
  const minX = Math.min(...monitors.map((m) => m.x));
  const minY = Math.min(...monitors.map((m) => m.y));
  const maxX = Math.max(...monitors.map((m) => m.x + m.width));
  const maxY = Math.max(...monitors.map((m) => m.y + m.height));
  const spanW = Math.max(1, maxX - minX);
  const spanH = Math.max(1, maxY - minY);

  const availW = Math.max(60, canvasW - padding * 2);
  const availH = Math.max(60, canvasH - padding * 2);
  const scale = Math.min(availW / spanW, availH / spanH);

  const totalW = spanW * scale;
  const totalH = spanH * scale;
  const offsetX = (canvasW - totalW) / 2;
  const offsetY = (canvasH - totalH) / 2;

  return monitors.map((monitor) => ({
    monitor,
    left: offsetX + (monitor.x - minX) * scale,
    top: offsetY + (monitor.y - minY) * scale,
    width: Math.max(28, monitor.width * scale),
    height: Math.max(28, monitor.height * scale),
  }));
}

export function renderDisplaysView(container: HTMLElement, props: DisplaysViewProps): void {
  if (activeCanvasObserver) {
    activeCanvasObserver.disconnect();
    activeCanvasObserver = null;
  }

  const { monitors, wallpapers, settings, runtime } = props;
  const wpMap = new Map(wallpapers.map((w) => [w.id, w]));

  const wpOptions = (selectedId?: string | null) =>
    [
      `<option value="">— None (System Wallpaper) —</option>`,
      ...wallpapers.map(
        (w) =>
          `<option value="${escapeHtml(w.id)}" ${w.id === selectedId ? 'selected' : ''}>${escapeHtml(
            w.name
          )}</option>`
      ),
    ].join('');

  container.innerHTML = `
    <div class="section-stack">
      <section class="panel">
        <div class="panel-header">
          <div>
            <h2 class="panel-title">Monitor Arrangement</h2>
            <p class="panel-desc">Detected ${monitors.length} ${
    monitors.length === 1 ? 'display' : 'displays'
  } · ${IS_MACOS ? 'macOS' : 'Windows'} host mode: <code>${escapeHtml(runtime.desktopMode)}</code></p>
          </div>
          <button type="button" class="btn btn-sm" id="disp-refresh-btn">Detect Displays</button>
        </div>

        <div class="monitor-canvas" id="monitor-canvas"></div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Multi-Monitor Mode</div>
            <div class="setting-help">Choose independent wallpapers, mirror one across all screens, or span one canvas across all monitors.</div>
          </div>
          <div class="segmented" role="group" aria-label="Display mode">
            <button type="button" data-dmode="independent" aria-pressed="${
              settings.displayMode === 'independent'
            }">Per Display</button>
            <button type="button" data-dmode="duplicate" aria-pressed="${
              settings.displayMode === 'duplicate'
            }">Duplicate</button>
            <button type="button" data-dmode="span" aria-pressed="${
              settings.displayMode === 'span'
            }">Span All</button>
          </div>
        </div>
      </section>

      <section class="panel">
        <h2 class="panel-title">Active Assignments</h2>
        ${
          settings.displayMode === 'span'
            ? `
          <div class="setting-row">
            <div>
              <div class="setting-label">Spanned Desktop Canvas</div>
              <div class="setting-help">Runs a single stretched canvas across your combined monitor bounds.</div>
            </div>
            <div style="display:flex; gap:8px; align-items:center;">
              <select class="select" data-assign-slot="span">
                ${wpOptions(settings.spanWallpaperId)}
              </select>
            </div>
          </div>
        `
            : monitors
                .map(
                  (m) => `
          <div class="setting-row">
            <div>
              <div class="setting-label">${escapeHtml(m.name)} ${
                    m.isPrimary ? '· Primary' : ''
                  }</div>
              <div class="setting-help">${m.width}×${m.height}${
                    m.height > m.width ? ' (Portrait)' : ''
                  } · ${Math.round(m.scaleFactor * 100)}% scale</div>
            </div>
            <select class="select" data-assign-slot="${escapeHtml(m.id)}">
              ${wpOptions(settings.monitorAssignments[m.id])}
            </select>
          </div>`
                )
                .join('')
        }
      </section>
    </div>
  `;

  const canvasEl = container.querySelector<HTMLElement>('#monitor-canvas');
  const paintCanvas = () => {
    if (!canvasEl) return;
    const cw = canvasEl.clientWidth || 780;
    const ch = canvasEl.clientHeight || 280;
    const boxes = computeMonitorLayout(monitors, cw, ch, 20);
    canvasEl.innerHTML = boxes
      .map(({ monitor: m, left, top, width, height }) => {
        const wpId =
          settings.displayMode === 'span'
            ? runtime.activeWallpaperIds['span']
            : runtime.activeWallpaperIds[m.id];
        const activeName = wpId ? wpMap.get(wpId)?.name ?? 'Active' : 'System Default';
        const portrait = m.height > m.width;

        return `
          <div class="monitor-box ${wpId ? 'active' : ''}" style="left:${left.toFixed(
          1
        )}px; top:${top.toFixed(1)}px; width:${width.toFixed(1)}px; height:${height.toFixed(1)}px;">
            <div class="monitor-box-head">
              <span class="monitor-box-name">${escapeHtml(m.name)}</span>
              ${m.isPrimary ? '<span class="cap-pill">Primary</span>' : ''}
            </div>
            <div class="setting-help">${m.width}×${m.height}${portrait ? ' · Portrait' : ''}</div>
            <div class="monitor-box-active">${escapeHtml(activeName)}</div>
          </div>
        `;
      })
      .join('');
  };

  paintCanvas();
  if (canvasEl && typeof ResizeObserver !== 'undefined') {
    activeCanvasObserver = new ResizeObserver(() => paintCanvas());
    activeCanvasObserver.observe(canvasEl);
  }

  container.querySelector('#disp-refresh-btn')?.addEventListener('click', props.onRefreshMonitors);

  container.querySelectorAll<HTMLButtonElement>('[data-dmode]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onChangeMode(btn.dataset.dmode as DisplayMode);
    });
  });

  container.querySelectorAll<HTMLSelectElement>('[data-assign-slot]').forEach((sel) => {
    sel.addEventListener('change', () => {
      const slot = sel.dataset.assignSlot!;
      if (!sel.value) {
        props.onClearSlot(slot);
      } else {
        props.onAssignMonitor(slot, sel.value);
      }
    });
  });
}
