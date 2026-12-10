import type { CapabilityTag, ThemePreference, WallpaperType } from './types';

export const IS_MACOS =
  typeof navigator !== 'undefined' && /Mac|Darwin/i.test(navigator.platform || navigator.userAgent);

export function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function formatTypeLabel(t: WallpaperType): string {
  switch (t) {
    case 'video':
      return 'Video';
    case 'image':
      return 'Image';
    case 'animated_image':
      return 'Animated';
    case 'html_bundle':
      return 'Interactive';
    case 'web_url':
      return 'Web URL';
  }
}

export function formatCapLabel(c: CapabilityTag): string {
  switch (c) {
    case 'cursor':
      return 'Cursor';
    case 'weather':
      return 'Weather';
    case 'location':
      return 'Location';
    case 'clock':
      return 'Date & Time';
  }
}

export function runViewTransition(updateDom: () => void): void {
  const doc = document as Document & {
    startViewTransition?: (cb: () => void) => unknown;
  };
  if (typeof doc.startViewTransition === 'function') {
    doc.startViewTransition(updateDom);
  } else {
    updateDom();
  }
}

export function applyColorScheme(theme: ThemePreference): void {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
  if (!meta) return;
  if (theme === 'light' || theme === 'dark') {
    meta.content = theme;
    try {
      localStorage.setItem('color-scheme', theme);
    } catch (_) {}
  } else {
    meta.content = 'light dark';
    try {
      localStorage.removeItem('color-scheme');
    } catch (_) {}
  }
}

export function wireDialogLightDismiss(dialog: HTMLDialogElement): void {
  if ('closedBy' in HTMLDialogElement.prototype) return;
  let pressedOutside = false;
  const isOutside = (e: PointerEvent) => {
    const r = dialog.getBoundingClientRect();
    return (
      e.clientX < r.left ||
      e.clientX > r.right ||
      e.clientY < r.top ||
      e.clientY > r.bottom
    );
  };
  dialog.addEventListener('pointerdown', (e) => {
    pressedOutside = isOutside(e);
  });
  dialog.addEventListener('pointerup', (e) => {
    if (pressedOutside && isOutside(e)) dialog.close();
  });
}

export function showToast(message: string, isError = false): void {
  const region = document.getElementById('toast-region');
  if (!region) return;
  const toast = document.createElement('div');
  toast.className = isError ? 'toast error' : 'toast';
  toast.textContent = message;
  region.appendChild(toast);
  setTimeout(() => {
    toast.remove();
  }, 3400);
}
