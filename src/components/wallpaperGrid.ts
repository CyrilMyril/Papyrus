import { mediaUrl, thumbUrl } from '../api';
import type { MonitorInfo, RuntimeStatus, WallpaperItem } from '../types';
import { escapeHtml, formatCapLabel, formatTypeLabel, IS_MACOS } from '../utils';

interface GridProps {
  items: WallpaperItem[];
  runtime: RuntimeStatus;
  monitors: MonitorInfo[];
  onApply: (item: WallpaperItem, monitorId?: string) => void;
  onStopSlot: (slotKey: string) => void;
  onInspect: (item: WallpaperItem) => void;
  onToggleFavorite: (item: WallpaperItem) => void;
  onOpenFolder: (item: WallpaperItem) => void;
  onDelete: (item: WallpaperItem) => void;
  onOpenAdd: () => void;
}

export function renderWallpaperGrid(container: HTMLElement, props: GridProps): void {
  if (props.items.length === 0) {
    container.innerHTML = `
      <div class="empty-state">
        <h3>No matching wallpapers</h3>
        <p class="panel-desc">Try clearing filters or drop a video, image, or interactive HTML bundle anywhere here.</p>
        <button type="button" class="btn btn-primary" id="empty-add-btn">+ Add Wallpaper</button>
      </div>
    `;
    container.querySelector('#empty-add-btn')?.addEventListener('click', props.onOpenAdd);
    return;
  }

  const activeSlotsByWp = new Map<string, string[]>();
  for (const [slot, wpId] of Object.entries(props.runtime.activeWallpaperIds)) {
    const arr = activeSlotsByWp.get(wpId) ?? [];
    arr.push(slot);
    activeSlotsByWp.set(wpId, arr);
  }

  const grid = document.createElement('div');
  grid.className = 'library-grid';

  for (const item of props.items) {
    const activeSlots = activeSlotsByWp.get(item.id) ?? [];
    const isActive = activeSlots.length > 0;
    const safeId = item.id.replace(/[^a-zA-Z0-9_-]/g, '');
    const popId = `pop-${safeId}`;
    const subTrigId = `subtrig-${safeId}`;
    const subPopId = `subpop-${safeId}`;
    const anchorName = `--act-${safeId}`;
    const subAnchorName = `--subact-${safeId}`;

    const card = document.createElement('article');
    card.className = isActive ? 'wallpaper-card is-active' : 'wallpaper-card';
    card.style.viewTransitionName = `wp-${safeId}`;

    let previewHtml = '';
    if (item.thumbnailPath && props.runtime.serverPort > 0) {
      previewHtml = `<img src="${thumbUrl(
        props.runtime.serverPort,
        props.runtime.sessionToken,
        item.id
      )}" alt="${escapeHtml(item.name)}" loading="lazy" />`;
    } else if (item.wallpaperType === 'video' && props.runtime.serverPort > 0) {
      const src = mediaUrl(props.runtime.serverPort, props.runtime.sessionToken, item.id);
      previewHtml = `<video src="${src}" muted loop playsinline preload="metadata"></video>`;
    } else {
      previewHtml = `
        <div class="card-placeholder">
          <div class="card-placeholder-title">${escapeHtml(item.name)}</div>
          <div class="card-placeholder-sub">${escapeHtml(
            item.wallpaperType === 'web_url' ? item.entryPath : formatTypeLabel(item.wallpaperType)
          )}</div>
        </div>
      `;
    }

    const capsHtml = item.capabilities
      .map((c) => `<span class="cap-pill">${escapeHtml(formatCapLabel(c))}</span>`)
      .join('');

    const monitorSubItems = props.monitors
      .map((m) => {
        const activeHere = activeSlots.includes(m.id);
        return `
          <button type="button" class="popover-item" data-action="apply-monitor" data-mon-id="${escapeHtml(m.id)}">
            <span>${activeHere ? '✓ ' : ''}${escapeHtml(m.name)}${m.isPrimary ? ' (Primary)' : ''}</span>
            <span class="popover-item-meta">${m.width}×${m.height}</span>
          </button>
        `;
      })
      .join('');

    card.innerHTML = `
      <div class="card-preview">
        ${previewHtml}
        <div class="card-overlay-top">
          <span class="badge ${isActive ? 'badge-active' : ''}">
            ${isActive ? 'Active' : formatTypeLabel(item.wallpaperType)}
          </span>
          <button
            type="button"
            class="fav-btn ${item.favorite ? 'is-fav' : ''}"
            data-action="fav"
            aria-label="${item.favorite ? 'Remove from favorites' : 'Add to favorites'}"
            title="${item.favorite ? 'Favorited' : 'Favorite'}"
          >
            ${item.favorite ? '★' : '☆'}
          </button>
        </div>
      </div>

      <div class="card-body">
        <div class="card-title-row">
          <div>
            <div class="card-title">${escapeHtml(item.name)}</div>
            <div class="card-author">${escapeHtml(
              item.author ? `by ${item.author}` : item.builtin ? 'Built-in Starter' : 'Local Library'
            )}</div>
          </div>
          <button
            type="button"
            class="icon-btn"
            style="anchor-name: ${anchorName};"
            popovertarget="${popId}"
            data-action="more"
            aria-label="More actions for ${escapeHtml(item.name)}"
          >⋯</button>
        </div>

        ${capsHtml ? `<div class="cap-row">${capsHtml}</div>` : ''}

        <div class="card-actions">
          <button type="button" class="btn btn-apply ${isActive ? '' : 'btn-primary'}" data-action="apply">
            ${isActive ? 'Stop' : 'Apply'}
          </button>
          <button type="button" class="btn btn-sm" data-action="inspect">Details</button>
        </div>
      </div>

      <div id="${popId}" popover="auto" class="action-popover" style="position-anchor: ${anchorName};">
        <div focusgroup="menu nomemory">
          <button
            type="button"
            id="${subTrigId}"
            class="popover-item"
            style="anchor-name: ${subAnchorName};"
            popovertarget="${subPopId}"
            aria-haspopup="menu"
            aria-expanded="false"
            data-action="submenu-trigger"
          >
            <span>Apply</span>
            <span class="hint" aria-hidden="true">›</span>
          </button>
          <div id="${subPopId}" popover="auto" class="action-popover action-submenu" style="position-anchor: ${subAnchorName};">
            <div focusgroup="menu nomemory" aria-labelledby="${subTrigId}">
              ${monitorSubItems}
              <hr aria-hidden="true" class="popover-sep" />
              <button type="button" class="popover-item" data-action="apply-all">All Displays (Duplicate)</button>
              <button type="button" class="popover-item" data-action="apply-span">Span Across All Displays</button>
            </div>
          </div>
          ${
            isActive
              ? `<button type="button" class="popover-item" data-action="stop-wp">Stop Wallpaper</button>`
              : ''
          }
          <button type="button" class="popover-item" data-action="inspect">Configure &amp; Details</button>
          ${
            item.wallpaperType !== 'web_url'
              ? `<button type="button" class="popover-item" data-action="folder">${
                  IS_MACOS ? 'Reveal in Finder' : 'Open in Explorer'
                }</button>`
              : ''
          }
          ${
            !item.builtin
              ? `<button type="button" class="popover-item danger" data-action="delete">Delete Wallpaper</button>`
              : ''
          }
        </div>
      </div>
    `;

    // Hover preview for videos
    const vid = card.querySelector('video');
    if (vid) {
      card.addEventListener('mouseenter', () => {
        vid.play().catch(() => {});
      });
      card.addEventListener('mouseleave', () => {
        vid.pause();
      });
    }

    const popEl = card.querySelector<HTMLElement & { hidePopover?: () => void }>(`#${popId}`);
    const subPopEl = card.querySelector<
      HTMLElement & { showPopover?: () => void; hidePopover?: () => void }
    >(`#${subPopId}`);
    const subTrigEl = card.querySelector<HTMLButtonElement>(`#${subTrigId}`);

    let subCloseTimer: number | undefined;
    const cancelSubClose = () => {
      if (subCloseTimer !== undefined) {
        window.clearTimeout(subCloseTimer);
        subCloseTimer = undefined;
      }
    };
    const openSubmenu = () => {
      cancelSubClose();
      if (!subPopEl || subPopEl.matches(':popover-open')) return;
      subPopEl.showPopover?.();
      subTrigEl?.setAttribute('aria-expanded', 'true');
    };
    const closeSubmenu = () => {
      cancelSubClose();
      if (subPopEl?.matches(':popover-open')) {
        subPopEl.hidePopover?.();
      }
      subTrigEl?.setAttribute('aria-expanded', 'false');
    };
    const scheduleSubClose = () => {
      cancelSubClose();
      subCloseTimer = window.setTimeout(closeSubmenu, 180);
    };

    subTrigEl?.addEventListener('pointerenter', openSubmenu);
    subTrigEl?.addEventListener('pointerleave', scheduleSubClose);
    subPopEl?.addEventListener('pointerenter', cancelSubClose);
    subPopEl?.addEventListener('pointerleave', scheduleSubClose);
    subPopEl?.addEventListener('toggle', (ev) => {
      const open = (ev as ToggleEvent).newState === 'open';
      subTrigEl?.setAttribute('aria-expanded', open ? 'true' : 'false');
    });

    // Hovering sibling items in the parent menu closes the Apply submenu immediately
    popEl
      ?.querySelectorAll<HTMLElement>(':scope > [focusgroup] > button.popover-item:not([data-action="submenu-trigger"])')
      .forEach((sib) => {
        sib.addEventListener('pointerenter', closeSubmenu);
      });

    popEl?.addEventListener('toggle', (ev) => {
      if ((ev as ToggleEvent).newState === 'closed') {
        closeSubmenu();
      }
    });

    card.querySelector('[data-action="more"]')?.addEventListener('click', () => {
      if (popEl) {
        popEl.removeAttribute('data-cursor-positioned');
        popEl.style.left = '';
        popEl.style.top = '';
      }
    });

    const closeAllMenus = () => {
      closeSubmenu();
      popEl?.hidePopover?.();
    };

    card.querySelector('[data-action="fav"]')?.addEventListener('click', () => {
      props.onToggleFavorite(item);
    });

    card.querySelector('[data-action="apply"]')?.addEventListener('click', () => {
      if (isActive) {
        activeSlots.forEach((slot) => props.onStopSlot(slot));
      } else {
        props.onApply(item);
      }
    });

    card.querySelector('[data-action="stop-wp"]')?.addEventListener('click', () => {
      closeAllMenus();
      activeSlots.forEach((slot) => props.onStopSlot(slot));
    });

    card.querySelectorAll('[data-action="inspect"]').forEach((el) =>
      el.addEventListener('click', () => {
        closeAllMenus();
        props.onInspect(item);
      })
    );

    card.querySelectorAll<HTMLButtonElement>('[data-action="apply-monitor"]').forEach((btn) => {
      btn.addEventListener('click', () => {
        closeAllMenus();
        const monId = btn.dataset.monId;
        if (monId) props.onApply(item, monId);
      });
    });

    card.querySelector('[data-action="apply-all"]')?.addEventListener('click', () => {
      closeAllMenus();
      props.onApply(item, 'all');
    });

    card.querySelector('[data-action="apply-span"]')?.addEventListener('click', () => {
      closeAllMenus();
      props.onApply(item, 'span');
    });

    card.querySelector('[data-action="folder"]')?.addEventListener('click', () => {
      closeAllMenus();
      props.onOpenFolder(item);
    });

    card.querySelector('[data-action="delete"]')?.addEventListener('click', () => {
      closeAllMenus();
      props.onDelete(item);
    });

    grid.appendChild(card);
  }

  container.innerHTML = '';
  container.appendChild(grid);
}
