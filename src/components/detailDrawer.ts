import { api } from '../api';
import type { CapabilityTag, MonitorInfo, WallpaperItem } from '../types';
import { escapeHtml, formatCapLabel, formatTypeLabel, showToast, wireDialogLightDismiss } from '../utils';

interface DetailDialogOptions {
  item: WallpaperItem;
  monitors: MonitorInfo[];
  onUpdated: (item: WallpaperItem) => void;
  onApply: (item: WallpaperItem, monitorId?: string) => void;
  onDelete: (item: WallpaperItem) => void;
}

const ALL_CAPS: { id: CapabilityTag; label: string }[] = [
  { id: 'cursor', label: 'Cursor Control' },
  { id: 'weather', label: 'Weather' },
  { id: 'location', label: 'Location' },
  { id: 'clock', label: 'Date & Time' },
];

export function openDetailDialog(
  dialog: HTMLDialogElement,
  opts: DetailDialogOptions
): void {
  const { item, monitors } = opts;
  wireDialogLightDismiss(dialog);

  const isBuiltin = item.builtin;
  const isMedia =
    item.wallpaperType === 'video' ||
    item.wallpaperType === 'image' ||
    item.wallpaperType === 'animated_image';
  const isStaticImage = item.wallpaperType === 'image';
  const isCustomInteractive =
    (!isBuiltin && item.wallpaperType === 'html_bundle') || item.wallpaperType === 'web_url';

  const showMetadataInputs = !isBuiltin;
  const showSourceInput = isCustomInteractive || Boolean(item.sourceUrl);
  const showCapCheckboxes = isCustomInteractive;
  const showFpsAndQuality = !isStaticImage;
  const showCursorToggle = isBuiltin
    ? item.capabilities.includes('cursor')
    : isCustomInteractive;

  const selectedMonitorOptions = [
    `<option value="">Default Display Mode</option>`,
    ...monitors.map(
      (m) =>
        `<option value="${escapeHtml(m.id)}">${escapeHtml(m.name)} (${m.width}×${m.height})${
          m.isPrimary ? ' · Primary' : ''
        }</option>`
    ),
    `<option value="all">Duplicate Across All Displays</option>`,
    `<option value="span">Span Across All Displays</option>`,
  ].join('');

  const fpsVal = item.settings.fpsOverride === null ? 'global' : String(item.settings.fpsOverride);
  const qVal =
    item.settings.qualityOverride === null ? 'global' : String(item.settings.qualityOverride);
  const zoomVal = typeof item.settings.zoom === 'number' && item.settings.zoom >= 1 ? item.settings.zoom : 1;
  const offsetXVal = typeof item.settings.offsetX === 'number' ? item.settings.offsetX : 0;
  const offsetYVal = typeof item.settings.offsetY === 'number' ? item.settings.offsetY : 0;

  const readonlyCaps = item.capabilities
    .map((c) => `<span class="cap-pill">${escapeHtml(formatCapLabel(c))}</span>`)
    .join('');

  dialog.innerHTML = `
    <div class="dialog-head">
      <div>
        <h2 class="dialog-title" id="detail-dialog-title">${escapeHtml(item.name)}</h2>
        <div class="panel-desc">${formatTypeLabel(item.wallpaperType)}${
          item.builtin ? ` · Built-in${item.author ? ` by ${escapeHtml(item.author)}` : ''}` : ''
        }</div>
      </div>
      <button type="button" class="icon-btn" id="det-close-btn" aria-label="Close">✕</button>
    </div>

    <div class="dialog-body">
      ${
        isBuiltin && (item.description || readonlyCaps)
          ? `
        <div style="display:flex; flex-direction:column; gap:8px;">
          ${item.description ? `<p class="panel-desc">${escapeHtml(item.description)}</p>` : ''}
          ${readonlyCaps ? `<div class="cap-row">${readonlyCaps}</div>` : ''}
        </div>
      `
          : ''
      }

      ${
        showMetadataInputs
          ? `
        <div class="two-col">
          <div class="field">
            <label for="det-name">Title</label>
            <input class="input" id="det-name" type="text" value="${escapeHtml(item.name)}" />
          </div>
          <div class="field">
            <label for="det-author">Creator / Credit</label>
            <input class="input" id="det-author" type="text" value="${escapeHtml(
              item.author ?? ''
            )}" placeholder="Creator attribution" />
          </div>
        </div>
      `
          : ''
      }

      ${
        showSourceInput
          ? `
        <div class="field">
          <label for="det-source">Source URL / Reference</label>
          <input class="input" id="det-source" type="url" value="${escapeHtml(
            item.sourceUrl ?? ''
          )}" placeholder="https://..." />
        </div>
      `
          : ''
      }

      ${
        showCapCheckboxes
          ? `
        <div class="field">
          <label>Library Filter Tags</label>
          <div class="chip-group">
            ${ALL_CAPS.map(
              (c) => `
              <label class="chip">
                <input type="checkbox" name="det-cap" value="${c.id}" ${
                  item.capabilities.includes(c.id) ? 'checked' : ''
                } />
                ${c.label}
              </label>`
            ).join('')}
          </div>
        </div>
      `
          : ''
      }

      <div class="field">
        <div style="display:flex; justify-content:space-between; align-items:center;">
          <label>Framing (Zoom &amp; Shift)</label>
          <button type="button" class="btn btn-sm btn-ghost" id="det-framing-reset">Reset</button>
        </div>
        <div class="two-col">
          <div class="field">
            <label for="det-zoom">Zoom (<span id="det-zoom-lbl">${Math.round(zoomVal * 100)}%</span>)</label>
            <input type="range" id="det-zoom" min="1" max="2.5" step="0.05" value="${zoomVal}" />
          </div>
          <div class="field">
            <label for="det-target">Apply Target Display</label>
            <select class="select" id="det-target" style="width:100%;">
              ${selectedMonitorOptions}
            </select>
          </div>
        </div>
        <div class="two-col">
          <div class="field">
            <label for="det-ox">Shift Horizontal (<span id="det-ox-lbl">${offsetXVal > 0 ? `+${offsetXVal}` : offsetXVal}%</span>)</label>
            <input type="range" id="det-ox" min="-50" max="50" step="1" value="${offsetXVal}" />
          </div>
          <div class="field">
            <label for="det-oy">Shift Vertical (<span id="det-oy-lbl">${offsetYVal > 0 ? `+${offsetYVal}` : offsetYVal}%</span>)</label>
            <input type="range" id="det-oy" min="-50" max="50" step="1" value="${offsetYVal}" />
          </div>
        </div>
      </div>

      ${
        showFpsAndQuality
          ? `
        <div class="two-col">
          <div class="field">
            <label for="det-fps">FPS Cap Override</label>
            <select class="select" id="det-fps" style="width:100%;">
              <option value="global" ${fpsVal === 'global' ? 'selected' : ''}>Use Global Setting</option>
              <option value="15" ${fpsVal === '15' ? 'selected' : ''}>15 FPS (Ultra Eco)</option>
              <option value="24" ${fpsVal === '24' ? 'selected' : ''}>24 FPS (Cinema)</option>
              <option value="30" ${fpsVal === '30' ? 'selected' : ''}>30 FPS (Balanced)</option>
              <option value="60" ${fpsVal === '60' ? 'selected' : ''}>60 FPS (Smooth)</option>
              <option value="0" ${fpsVal === '0' ? 'selected' : ''}>Native Refresh</option>
            </select>
          </div>

          <div class="field">
            <label for="det-quality">Render Quality Override</label>
            <select class="select" id="det-quality" style="width:100%;">
              <option value="global" ${qVal === 'global' ? 'selected' : ''}>Use Global Setting</option>
              <option value="0.5" ${qVal === '0.5' ? 'selected' : ''}>0.5× Eco</option>
              <option value="0.75" ${qVal === '0.75' ? 'selected' : ''}>0.75× Balanced</option>
              <option value="1" ${qVal === '1' ? 'selected' : ''}>1.0× Native</option>
            </select>
          </div>
        </div>
      `
          : ''
      }

      ${
        item.wallpaperType === 'video'
          ? `
        <div class="setting-row">
          <div>
            <div class="setting-label">Mute Audio</div>
            <div class="setting-help">Keep desktop quiet by default.</div>
          </div>
          <input type="checkbox" class="switch" id="det-muted" ${item.settings.muted ? 'checked' : ''} />
        </div>
        <div class="two-col">
          <div class="field">
            <label for="det-vol">Volume (<span id="det-vol-lbl">${Math.round(
              item.settings.volume * 100
            )}%</span>)</label>
            <input type="range" id="det-vol" min="0" max="1" step="0.05" value="${item.settings.volume}" />
          </div>
          <div class="field">
            <label for="det-rate">Playback Speed (<span id="det-rate-lbl">${
              item.settings.playbackRate
            }×</span>)</label>
            <input type="range" id="det-rate" min="0.5" max="2" step="0.1" value="${item.settings.playbackRate}" />
          </div>
        </div>
      `
          : ''
      }

      ${
        showCursorToggle && !isMedia
          ? `
        <div class="setting-row">
          <div>
            <div class="setting-label">Enable Cursor Forwarding</div>
            <div class="setting-help">Allow this wallpaper to receive desktop cursor movement &amp; clicks.</div>
          </div>
          <input type="checkbox" class="switch" id="det-cursor" ${
            item.settings.cursorEnabled ? 'checked' : ''
          } />
        </div>
      `
          : ''
      }
    </div>

    <div class="dialog-foot" style="justify-content:space-between;">
      <div>
        ${
          !isBuiltin
            ? `<button type="button" class="btn btn-danger" id="det-delete-btn">Delete</button>`
            : ''
        }
      </div>
      <div style="display:flex; gap:8px;">
        <button type="button" class="btn" id="det-save-btn">Save Changes</button>
        <button type="button" class="btn btn-primary" id="det-apply-btn">Save &amp; Apply</button>
      </div>
    </div>
  `;

  dialog.querySelector('#det-close-btn')?.addEventListener('click', () => dialog.close());

  const zoomInput = dialog.querySelector<HTMLInputElement>('#det-zoom');
  const zoomLbl = dialog.querySelector('#det-zoom-lbl');
  const oxInput = dialog.querySelector<HTMLInputElement>('#det-ox');
  const oxLbl = dialog.querySelector('#det-ox-lbl');
  const oyInput = dialog.querySelector<HTMLInputElement>('#det-oy');
  const oyLbl = dialog.querySelector('#det-oy-lbl');

  const syncFramingLabels = () => {
    if (zoomInput && zoomLbl) zoomLbl.textContent = `${Math.round(Number(zoomInput.value) * 100)}%`;
    if (oxInput && oxLbl) {
      const v = Number(oxInput.value);
      oxLbl.textContent = `${v > 0 ? `+${v}` : v}%`;
    }
    if (oyInput && oyLbl) {
      const v = Number(oyInput.value);
      oyLbl.textContent = `${v > 0 ? `+${v}` : v}%`;
    }
  };

  zoomInput?.addEventListener('input', syncFramingLabels);
  oxInput?.addEventListener('input', syncFramingLabels);
  oyInput?.addEventListener('input', syncFramingLabels);

  dialog.querySelector('#det-framing-reset')?.addEventListener('click', () => {
    if (zoomInput) zoomInput.value = '1';
    if (oxInput) oxInput.value = '0';
    if (oyInput) oyInput.value = '0';
    syncFramingLabels();
  });

  const volInput = dialog.querySelector<HTMLInputElement>('#det-vol');
  const volLbl = dialog.querySelector('#det-vol-lbl');
  volInput?.addEventListener('input', () => {
    if (volLbl) volLbl.textContent = `${Math.round(Number(volInput.value) * 100)}%`;
  });

  const rateInput = dialog.querySelector<HTMLInputElement>('#det-rate');
  const rateLbl = dialog.querySelector('#det-rate-lbl');
  rateInput?.addEventListener('input', () => {
    if (rateLbl) rateLbl.textContent = `${rateInput.value}×`;
  });

  async function saveFromForm(): Promise<WallpaperItem> {
    const nameInput = dialog.querySelector<HTMLInputElement>('#det-name');
    const authorInput = dialog.querySelector<HTMLInputElement>('#det-author');
    const sourceInput = dialog.querySelector<HTMLInputElement>('#det-source');

    const name = showMetadataInputs ? nameInput?.value.trim() || item.name : item.name;
    const author = showMetadataInputs ? authorInput?.value.trim() ?? '' : item.author ?? '';
    const sourceUrl = showSourceInput ? sourceInput?.value.trim() ?? '' : item.sourceUrl ?? '';

    const capabilities = showCapCheckboxes
      ? Array.from(dialog.querySelectorAll<HTMLInputElement>('input[name="det-cap"]:checked')).map(
          (el) => el.value as CapabilityTag
        )
      : item.capabilities;

    const fpsRaw = dialog.querySelector<HTMLSelectElement>('#det-fps')?.value ?? 'global';
    const qRaw = dialog.querySelector<HTMLSelectElement>('#det-quality')?.value ?? 'global';
    const cursorEl = dialog.querySelector<HTMLInputElement>('#det-cursor');

    const updated = await api.updateWallpaper({
      id: item.id,
      name,
      author,
      sourceUrl,
      capabilities,
      settings: {
        fit: 'cover',
        zoom: zoomInput ? Number(zoomInput.value) : 1,
        offsetX: oxInput ? Number(oxInput.value) : 0,
        offsetY: oyInput ? Number(oyInput.value) : 0,
        fpsOverride: showFpsAndQuality ? (fpsRaw === 'global' ? null : Number(fpsRaw)) : null,
        qualityOverride: showFpsAndQuality ? (qRaw === 'global' ? null : Number(qRaw)) : null,
        cursorEnabled: cursorEl ? cursorEl.checked : item.settings.cursorEnabled,
        muted: dialog.querySelector<HTMLInputElement>('#det-muted')?.checked ?? item.settings.muted,
        volume: volInput ? Number(volInput.value) : item.settings.volume,
        playbackRate: rateInput ? Number(rateInput.value) : item.settings.playbackRate,
      },
    });
    return updated;
  }

  dialog.querySelector('#det-save-btn')?.addEventListener('click', async () => {
    try {
      const updated = await saveFromForm();
      opts.onUpdated(updated);
      dialog.close();
      showToast('Wallpaper updated');
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  });

  dialog.querySelector('#det-apply-btn')?.addEventListener('click', async () => {
    try {
      const updated = await saveFromForm();
      const target = dialog.querySelector<HTMLSelectElement>('#det-target')?.value || undefined;
      opts.onUpdated(updated);
      dialog.close();
      opts.onApply(updated, target);
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    }
  });

  dialog.querySelector('#det-delete-btn')?.addEventListener('click', () => {
    dialog.close();
    opts.onDelete(item);
  });

  dialog.showModal();
}
