import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { api } from '../api';
import type { CapabilityTag, WallpaperItem } from '../types';
import { escapeHtml, showToast, wireDialogLightDismiss } from '../utils';

interface AddDialogOptions {
  onAdded: (item: WallpaperItem, applyImmediately: boolean) => void;
}

type TabKind = 'media' | 'bundle' | 'web';

export function openAddWallpaperDialog(
  dialog: HTMLDialogElement,
  opts: AddDialogOptions
): void {
  let activeTab: TabKind = 'media';
  let selectedPath = '';
  let copyToLibrary = true;
  let busy = false;

  wireDialogLightDismiss(dialog);

  function render() {
    dialog.innerHTML = `
      <div class="dialog-head">
        <h2 class="dialog-title" id="add-dialog-title">Add Wallpaper</h2>
        <button type="button" class="icon-btn" id="add-close-btn" aria-label="Close">✕</button>
      </div>

      <div class="dialog-body">
        <div class="segmented" role="tablist" aria-label="Wallpaper source type">
          <button type="button" data-tab="media" aria-pressed="${activeTab === 'media'}">Video / Image / GIF</button>
          <button type="button" data-tab="bundle" aria-pressed="${activeTab === 'bundle'}">Interactive HTML / ZIP</button>
          <button type="button" data-tab="web" aria-pressed="${activeTab === 'web'}">Live Web URL</button>
        </div>

        ${
          activeTab === 'media'
            ? `
          <div class="field">
            <label>Media File (MP4, WebM, MOV, GIF, WebP, PNG, JPG)</label>
            <div class="toolbar-row">
              <input class="input" id="add-path" type="text" placeholder="Choose a local file..." value="${escapeHtml(
                selectedPath
              )}" readonly style="flex:1;" />
              <button type="button" class="btn" id="pick-media-btn">Browse…</button>
            </div>
          </div>
          <div class="setting-row">
            <div>
              <div class="setting-label">Copy into Papyrus library</div>
              <div class="setting-help">Keeps the wallpaper working even if the original file moves.</div>
            </div>
            <input type="checkbox" class="switch" id="add-copy-switch" ${copyToLibrary ? 'checked' : ''} />
          </div>
        `
            : activeTab === 'bundle'
            ? `
          <div class="field">
            <label>Interactive Bundle (.zip, .html, or folder)</label>
            <div class="toolbar-row">
              <input class="input" id="add-path" type="text" placeholder="Choose a folder, .zip, or .html file..." value="${escapeHtml(
                selectedPath
              )}" readonly style="flex:1;" />
              <button type="button" class="btn" id="pick-bundle-file-btn">File / ZIP…</button>
              <button type="button" class="btn" id="pick-bundle-dir-btn">Folder…</button>
            </div>
          </div>
          <div class="field">
            <label>Source / Attribution URL (optional)</label>
            <input class="input" id="add-source-url" type="url" placeholder="https://..." />
          </div>
        `
            : `
          <div class="field">
            <label for="add-web-url">Web URL (interactive site, shader, or live page)</label>
            <input class="input" id="add-web-url" type="url" placeholder="https://example.com/interactive-canvas" autofocus />
          </div>
        `
        }

        <div class="two-col">
          <div class="field">
            <label for="add-name">Title (optional)</label>
            <input class="input" id="add-name" type="text" placeholder="Auto-detected if left blank" />
          </div>
          <div class="field">
            <label for="add-author">Creator / Credit (optional)</label>
            <input class="input" id="add-author" type="text" placeholder="Creator name" />
          </div>
        </div>

        ${
          activeTab !== 'media'
            ? `
          <div class="field">
            <label>Supported Interactive Features (auto-detected for bundles)</label>
            <div class="chip-group">
              <label class="chip"><input type="checkbox" name="cap" value="cursor" checked /> Cursor Control</label>
              <label class="chip"><input type="checkbox" name="cap" value="weather" /> Weather</label>
              <label class="chip"><input type="checkbox" name="cap" value="location" /> Location</label>
              <label class="chip"><input type="checkbox" name="cap" value="clock" /> Date &amp; Time</label>
            </div>
          </div>
        `
            : ''
        }

        <div class="setting-row">
          <div>
            <div class="setting-label">Apply immediately</div>
            <div class="setting-help">Set onto your active display right after importing.</div>
          </div>
          <input type="checkbox" class="switch" id="add-apply-now" checked />
        </div>
      </div>

      <div class="dialog-foot">
        <button type="button" class="btn" id="add-cancel-btn">Cancel</button>
        <button type="button" class="btn btn-primary" id="add-submit-btn" ${busy ? 'disabled' : ''}>
          ${busy ? 'Importing…' : 'Add Wallpaper'}
        </button>
      </div>
    `;

    dialog.querySelector('#add-close-btn')?.addEventListener('click', () => dialog.close());
    dialog.querySelector('#add-cancel-btn')?.addEventListener('click', () => dialog.close());

    dialog.querySelectorAll<HTMLButtonElement>('[data-tab]').forEach((btn) => {
      btn.addEventListener('click', () => {
        activeTab = btn.dataset.tab as TabKind;
        selectedPath = '';
        render();
      });
    });

    dialog.querySelector('#add-copy-switch')?.addEventListener('change', (e) => {
      copyToLibrary = (e.target as HTMLInputElement).checked;
    });

    dialog.querySelector('#pick-media-btn')?.addEventListener('click', async () => {
      const picked = await openFileDialog({
        multiple: false,
        filters: [
          {
            name: 'Media Wallpapers',
            extensions: ['mp4', 'webm', 'mov', 'm4v', 'gif', 'webp', 'png', 'jpg', 'jpeg', 'bmp', 'avif', 'svg'],
          },
        ],
      });
      if (typeof picked === 'string') {
        selectedPath = picked;
        const pathInput = dialog.querySelector<HTMLInputElement>('#add-path');
        if (pathInput) pathInput.value = picked;
      }
    });

    dialog.querySelector('#pick-bundle-file-btn')?.addEventListener('click', async () => {
      const picked = await openFileDialog({
        multiple: false,
        filters: [{ name: 'HTML or ZIP Bundle', extensions: ['zip', 'html', 'htm'] }],
      });
      if (typeof picked === 'string') {
        selectedPath = picked;
        const pathInput = dialog.querySelector<HTMLInputElement>('#add-path');
        if (pathInput) pathInput.value = picked;
      }
    });

    dialog.querySelector('#pick-bundle-dir-btn')?.addEventListener('click', async () => {
      const picked = await openFileDialog({
        directory: true,
        multiple: false,
      });
      if (typeof picked === 'string') {
        selectedPath = picked;
        const pathInput = dialog.querySelector<HTMLInputElement>('#add-path');
        if (pathInput) pathInput.value = picked;
      }
    });

    dialog.querySelector('#add-submit-btn')?.addEventListener('click', async () => {
      if (busy) return;
      const name = dialog.querySelector<HTMLInputElement>('#add-name')?.value.trim() || undefined;
      const author = dialog.querySelector<HTMLInputElement>('#add-author')?.value.trim() || undefined;
      const applyNow = dialog.querySelector<HTMLInputElement>('#add-apply-now')?.checked ?? true;
      const caps = Array.from(dialog.querySelectorAll<HTMLInputElement>('input[name="cap"]:checked')).map(
        (el) => el.value as CapabilityTag
      );

      try {
        busy = true;
        render();
        let added: WallpaperItem;
        if (activeTab === 'media') {
          if (!selectedPath) throw new Error('Please choose a media file first.');
          added = await api.addMediaWallpaper({
            path: selectedPath,
            name,
            author,
            copyToLibrary,
          });
        } else if (activeTab === 'bundle') {
          if (!selectedPath) throw new Error('Please choose a folder, .zip, or .html file.');
          const sourceUrl = dialog.querySelector<HTMLInputElement>('#add-source-url')?.value.trim() || undefined;
          added = await api.addBundleWallpaper({
            path: selectedPath,
            name,
            author,
            sourceUrl,
            capabilities: caps,
          });
        } else {
          const url = dialog.querySelector<HTMLInputElement>('#add-web-url')?.value.trim() || '';
          if (!url) throw new Error('Please enter a valid https:// or http:// URL.');
          added = await api.addWebWallpaper({
            url,
            name,
            author,
            capabilities: caps,
          });
        }

        dialog.close();
        opts.onAdded(added, applyNow);
      } catch (err) {
        busy = false;
        render();
        showToast(err instanceof Error ? err.message : String(err), true);
      }
    });
  }

  render();
  dialog.showModal();
}
