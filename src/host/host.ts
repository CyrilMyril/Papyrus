import { api, bundleEntryUrl, mediaUrl } from '../api';
import type { WallpaperItem, WallpaperSettings } from '../types';

declare global {
  interface Window {
    __papyrusCursor?: (cursor: {
      x: number;
      y: number;
      normX: number;
      normY: number;
      buttons: number;
    }) => void;
    __papyrusPush?: (payload: HostPushPayload) => void;
    __papyrusLoadWallpaper?: (nextWallpaperId: string) => void;
  }
}

interface HostPushPayload {
  weather?: unknown;
  location?: unknown;
  performance?: {
    paused?: boolean;
    targetFps?: number;
    qualityScale?: number;
  };
  display?: unknown;
  wallpaperSettings?: WallpaperSettings;
}

document.addEventListener('contextmenu', (e) => e.preventDefault());

const params = new URLSearchParams(window.location.search);
const slotKey = params.get('slot') || 'primary';
let wallpaperId = params.get('id') || '';
const port = Number(params.get('port') || '0');
const token = params.get('token') || '';

const stage = document.getElementById('stage')!;

let currentItem: WallpaperItem | null = null;
let videoEl: HTMLVideoElement | null = null;
let imgEl: HTMLImageElement | null = null;
let freezeCanvas: HTMLCanvasElement | null = null;
let iframeEl: HTMLIFrameElement | null = null;
let iframeLoaded = false;
let latestPush: HostPushPayload | null = null;
let isPaused = false;
let loadSeq = 0;

function cleanupStage() {
  if (videoEl) {
    try {
      videoEl.pause();
      videoEl.removeAttribute('src');
      videoEl.load();
    } catch (_) {}
    videoEl = null;
  }
  if (iframeEl) {
    try {
      iframeEl.src = 'about:blank';
    } catch (_) {}
    iframeEl = null;
  }
  iframeLoaded = false;
  imgEl = null;
  freezeCanvas = null;
  stage.innerHTML = '';
}

function applyFraming(el: HTMLElement | null, settings: WallpaperSettings) {
  if (!el) return;
  const zoom = typeof settings.zoom === 'number' && settings.zoom >= 1 ? settings.zoom : 1;
  const ox = typeof settings.offsetX === 'number' ? settings.offsetX : 0;
  const oy = typeof settings.offsetY === 'number' ? settings.offsetY : 0;
  el.style.transformOrigin = 'center center';
  el.style.transform =
    zoom !== 1 || ox !== 0 || oy !== 0
      ? `translate(${ox}%, ${oy}%) scale(${zoom})`
      : '';
}

function applyVideoSettings(settings: WallpaperSettings) {
  if (!videoEl) return;
  videoEl.style.objectFit = 'cover';
  applyFraming(videoEl, settings);
  videoEl.muted = settings.muted;
  videoEl.volume = Math.max(0, Math.min(1, settings.volume));
  videoEl.playbackRate = Math.max(0.25, Math.min(2.5, settings.playbackRate || 1));
  if (isPaused) {
    videoEl.pause();
  } else {
    videoEl.play().catch(() => {});
  }
}

function applyImagePauseState(paused: boolean) {
  if (!imgEl || !freezeCanvas || currentItem?.wallpaperType !== 'animated_image') {
    return;
  }
  applyFraming(freezeCanvas, currentItem.settings);
  if (paused) {
    const w = window.innerWidth || 1920;
    const h = window.innerHeight || 1080;
    freezeCanvas.width = w;
    freezeCanvas.height = h;
    const ctx = freezeCanvas.getContext('2d');
    if (ctx && imgEl.complete && imgEl.naturalWidth > 0) {
      ctx.fillStyle = '#141210';
      ctx.fillRect(0, 0, w, h);
      const iw = imgEl.naturalWidth;
      const ih = imgEl.naturalHeight;
      const scale = Math.max(w / iw, h / ih);
      const dw = iw * scale;
      const dh = ih * scale;
      ctx.drawImage(imgEl, (w - dw) / 2, (h - dh) / 2, dw, dh);
      freezeCanvas.classList.add('active');
      imgEl.style.visibility = 'hidden';
    }
  } else {
    freezeCanvas.classList.remove('active');
    imgEl.style.visibility = 'visible';
  }
}

function forwardStateToIframe() {
  if (!iframeEl || !iframeLoaded || !iframeEl.contentWindow || !latestPush) return;
  iframeEl.contentWindow.postMessage(
    {
      __papyrus: true,
      type: 'state',
      payload: latestPush,
    },
    '*'
  );
}

window.__papyrusCursor = (cursor) => {
  if (iframeEl && iframeLoaded && iframeEl.contentWindow) {
    iframeEl.contentWindow.postMessage(
      {
        __papyrus: true,
        type: 'cursor',
        payload: cursor,
      },
      '*'
    );
  }
};

window.__papyrusPush = (payload) => {
  latestPush = Object.assign({}, latestPush || {}, payload);

  if (payload.performance && typeof payload.performance.paused === 'boolean') {
    isPaused = payload.performance.paused;
    if (videoEl) {
      if (isPaused) videoEl.pause();
      else videoEl.play().catch(() => {});
    }
    applyImagePauseState(isPaused);
  }

  if (payload.wallpaperSettings && currentItem) {
    currentItem.settings = payload.wallpaperSettings;
    if (videoEl) applyVideoSettings(payload.wallpaperSettings);
    if (imgEl) applyFraming(imgEl, payload.wallpaperSettings);
    if (freezeCanvas) applyFraming(freezeCanvas, payload.wallpaperSettings);
    if (iframeEl) applyFraming(iframeEl, payload.wallpaperSettings);
  }

  forwardStateToIframe();
};

async function mountWallpaper(targetId: string) {
  const seq = ++loadSeq;
  wallpaperId = targetId;
  const bootstrap = await api.getBootstrapState();
  if (seq !== loadSeq) return;

  const item = bootstrap.wallpapers.find((w) => w.id === targetId);
  if (!item) {
    cleanupStage();
    await api.wallpaperHostReady(slotKey);
    return;
  }

  currentItem = item;
  const activePort = port || bootstrap.runtime.serverPort;
  const activeToken = token || bootstrap.runtime.sessionToken;

  latestPush = {
    weather: bootstrap.sensors.weather,
    location: bootstrap.sensors.location,
    performance: {
      paused: bootstrap.runtime.paused,
      targetFps: item.settings.fpsOverride ?? bootstrap.settings.globalFpsCap,
      qualityScale: item.settings.qualityOverride ?? bootstrap.settings.qualityScale,
    },
    wallpaperSettings: item.settings,
  };
  isPaused = bootstrap.runtime.paused;

  cleanupStage();

  if (item.wallpaperType === 'video') {
    const v = document.createElement('video');
    v.className = 'host-media';
    v.src = mediaUrl(activePort, activeToken, item.id);
    v.autoplay = true;
    v.loop = true;
    v.playsInline = true;
    v.preload = 'auto';
    videoEl = v;
    stage.appendChild(v);
    applyVideoSettings(item.settings);
  } else if (item.wallpaperType === 'image' || item.wallpaperType === 'animated_image') {
    const img = document.createElement('img');
    img.className = 'host-media';
    img.src = mediaUrl(activePort, activeToken, item.id);
    img.alt = item.name;
    img.style.objectFit = 'cover';
    applyFraming(img, item.settings);
    imgEl = img;
    stage.appendChild(img);

    if (item.wallpaperType === 'animated_image') {
      const c = document.createElement('canvas');
      c.className = 'host-freeze';
      freezeCanvas = c;
      stage.appendChild(c);
      applyFraming(c, item.settings);
      img.addEventListener('load', () => applyImagePauseState(isPaused), { once: true });
    }
  } else if (item.wallpaperType === 'html_bundle') {
    const frame = document.createElement('iframe');
    frame.className = 'host-frame';
    frame.allow = 'autoplay';
    frame.src = bundleEntryUrl(activePort, activeToken, item.id);
    applyFraming(frame, item.settings);
    frame.addEventListener('load', () => {
      if (seq !== loadSeq) return;
      iframeLoaded = true;
      forwardStateToIframe();
    });
    iframeEl = frame;
    stage.appendChild(frame);
  }

  await api.wallpaperHostReady(slotKey);
}

window.__papyrusLoadWallpaper = (nextId: string) => {
  mountWallpaper(nextId).catch(() => {});
};

mountWallpaper(wallpaperId).catch(() => {
  api.wallpaperHostReady(slotKey).catch(() => {});
});
