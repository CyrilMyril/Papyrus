import type {
  AppSettings,
  TaskbarLayout,
  TaskbarSettings,
  TaskbarStatus,
  TaskbarStyle,
} from '../types';
import { escapeHtml } from '../utils';

interface TaskbarViewProps {
  settings: AppSettings;
  status: TaskbarStatus;
  onUpdateSettings: (next: AppSettings) => void;
  onPreviewTaskbar: (tb: TaskbarSettings) => void;
  onResetDefaults: () => void;
}

const STYLE_OPTIONS: { id: TaskbarStyle; label: string }[] = [
  { id: 'default', label: 'System Default' },
  { id: 'solid', label: 'Solid' },
  { id: 'acrylic', label: 'Translucent' },
  { id: 'blur', label: 'Blur' },
  { id: 'transparent', label: 'Transparent' },
];

const LAYOUT_OPTIONS: {
  id: TaskbarLayout;
  title: string;
  desc: string;
  svg: string;
}[] = [
  {
    id: 'full_width',
    title: 'Full Width',
    desc: 'Classic edge-to-edge taskbar spanning the entire monitor.',
    svg: `<svg viewBox="0 0 120 42" aria-hidden="true">
      <rect x="4" y="4" width="112" height="34" rx="4" class="tb-wire-bg"/>
      <rect x="4" y="29" width="112" height="9" rx="1.5" class="tb-wire-bar"/>
      <circle cx="49" cy="33.5" r="2" class="tb-wire-dot"/>
      <circle cx="56" cy="33.5" r="2" class="tb-wire-dot"/>
      <circle cx="63" cy="33.5" r="2" class="tb-wire-dot"/>
      <circle cx="70" cy="33.5" r="2" class="tb-wire-dot"/>
      <rect x="96" y="32" width="15" height="3" rx="1.5" class="tb-wire-dot"/>
    </svg>`,
  },
  {
    id: 'split_dock',
    title: 'Split Floating Dock',
    desc: 'Compact centered app dock & separate right tray pill.',
    svg: `<svg viewBox="0 0 120 42" aria-hidden="true">
      <rect x="4" y="4" width="112" height="34" rx="4" class="tb-wire-bg"/>
      <rect x="34" y="27" width="38" height="9" rx="4.5" class="tb-wire-bar"/>
      <rect x="82" y="27" width="30" height="9" rx="4.5" class="tb-wire-bar"/>
      <circle cx="43" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <circle cx="50" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <circle cx="57" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <circle cx="64" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <rect x="89" y="30" width="16" height="3" rx="1.5" class="tb-wire-dot"/>
    </svg>`,
  },
  {
    id: 'compact_bar',
    title: 'Compact Bar',
    desc: 'Experimental single rounded bar. May lag or be non-functional on some builds; auto-limits width to prevent overlap.',
    svg: `<svg viewBox="0 0 120 42" aria-hidden="true">
      <rect x="4" y="4" width="112" height="34" rx="4" class="tb-wire-bg"/>
      <rect x="14" y="27" width="92" height="9" rx="4.5" class="tb-wire-bar"/>
      <circle cx="49" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <circle cx="56" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <circle cx="63" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <circle cx="70" cy="31.5" r="1.9" class="tb-wire-dot"/>
      <rect x="88" y="30" width="13" height="3" rx="1.5" class="tb-wire-dot"/>
    </svg>`,
  },
];

const SWATCHES: { hex: string; name: string }[] = [
  { hex: '#181614', name: 'Sumi Charcoal' },
  { hex: '#0F172A', name: 'Midnight Slate' },
  { hex: '#F5EFE6', name: 'Warm Parchment' },
  { hex: '#5C3426', name: 'Terracotta Umber' },
  { hex: '#1F2E28', name: 'Deep Moss' },
  { hex: '#000000', name: 'Pure Black' },
];

function parseHexRgb(hex: string): [number, number, number] {
  const clean = hex.trim().replace(/^#/, '');
  if (/^[0-9a-fA-F]{6}$/.test(clean)) {
    return [
      parseInt(clean.slice(0, 2), 16),
      parseInt(clean.slice(2, 4), 16),
      parseInt(clean.slice(4, 6), 16),
    ];
  }
  return [24, 22, 20];
}

function getEffectivePreviewVisuals(tb: TaskbarSettings): {
  bgCss: string;
  backdropCss: string;
  borderCss: string;
} {
  if (!tb.enabled || (tb.style === 'default' && tb.layout === 'full_width')) {
    return {
      bgCss: 'rgba(28, 25, 22, 0.78)',
      backdropCss: 'blur(14px) saturate(1.25)',
      borderCss: tb.showBorder || !tb.enabled ? '1px solid rgba(255, 255, 255, 0.14)' : '1px solid transparent',
    };
  }

  const [r, g, b] = parseHexRgb(tb.tintColor);
  const lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  const isLight =
    tb.style === 'default' || tb.style === 'transparent'
      ? false
      : lum > 0.6 && tb.opacity > 0.24;

  const borderColor = isLight ? 'rgba(0, 0, 0, 0.16)' : 'rgba(255, 255, 255, 0.18)';
  const borderCss = tb.showBorder ? `1px solid ${borderColor}` : '1px solid transparent';

  if (tb.style === 'transparent') {
    return { bgCss: 'transparent', backdropCss: 'none', borderCss };
  }
  if (tb.style === 'default') {
    return {
      bgCss: 'rgba(30, 28, 25, 0.72)',
      backdropCss: 'blur(14px) saturate(1.2)',
      borderCss,
    };
  }
  if (tb.style === 'solid') {
    return {
      bgCss: `rgba(${r}, ${g}, ${b}, ${tb.opacity.toFixed(2)})`,
      backdropCss: 'none',
      borderCss,
    };
  }
  if (tb.style === 'acrylic') {
    return {
      bgCss: `rgba(${r}, ${g}, ${b}, ${(0.25 + tb.opacity * 0.65).toFixed(2)})`,
      backdropCss: 'blur(16px) saturate(1.35)',
      borderCss,
    };
  }

  // blur
  return {
    bgCss: `rgba(${r}, ${g}, ${b}, ${(tb.opacity * 0.38).toFixed(2)})`,
    backdropCss: 'blur(12px) saturate(1.1)',
    borderCss,
  };
}

function normalizeSideMarginPct(raw: number): number {
  return Math.max(0, Math.min(100, Math.round(raw)));
}

function applyPreviewVars(stage: HTMLElement | null, tb: TaskbarSettings): void {
  if (!stage) return;
  const visuals = getEffectivePreviewVisuals(tb);
  const effectiveLayout: TaskbarLayout = tb.enabled ? tb.layout : 'full_width';
  stage.dataset.layout = effectiveLayout;
  stage.dataset.enabled = tb.enabled ? 'true' : 'false';

  const scaledRadius = effectiveLayout === 'full_width' ? 0 : Math.min(18, tb.cornerRadius);
  const scaledBottom = effectiveLayout === 'full_width' ? 0 : tb.bottomMargin + 4;
  const tightness = normalizeSideMarginPct(tb.sideMargin);
  const previewSidePct = 2 + (tightness / 100) * 20;
  const scaledPad = Math.max(6, Math.round(tb.dockPadding * 0.85));

  stage.style.setProperty('--tb-bg', visuals.bgCss);
  stage.style.setProperty('--tb-backdrop', visuals.backdropCss);
  stage.style.setProperty('--tb-border', visuals.borderCss);
  stage.style.setProperty('--tb-radius', `${scaledRadius}px`);
  stage.style.setProperty('--tb-bottom', `${scaledBottom}px`);
  stage.style.setProperty('--tb-side', `${previewSidePct.toFixed(1)}%`);
  stage.style.setProperty('--tb-pad', `${scaledPad}px`);
}

function formatStatusBadge(tb: TaskbarSettings, status: TaskbarStatus): {
  label: string;
  tone: 'neutral' | 'active' | 'warn';
} {
  if (!tb.enabled) {
    return { label: 'Default Windows Taskbar', tone: 'neutral' };
  }
  if (status.message) {
    return { label: 'Diagnostics Unavailable', tone: 'warn' };
  }
  if (status.active) {
    const count = status.trackedFrames;
    return {
      label: count > 0 ? `Active · ${count} ${count === 1 ? 'monitor' : 'monitors'}` : 'Active',
      tone: 'active',
    };
  }
  return { label: 'Connecting...', tone: 'neutral' };
}

export function updateTaskbarStatusBadge(container: HTMLElement, settings: AppSettings, status: TaskbarStatus): void {
  const pill = container.querySelector<HTMLElement>('[data-tb-status-pill]');
  if (pill) {
    const info = formatStatusBadge(settings.taskbar, status);
    pill.textContent = info.label;
    pill.dataset.tone = info.tone;
  }

  const noticeHost = container.querySelector<HTMLElement>('[data-tb-notice]');
  if (noticeHost) {
    if (settings.taskbar.enabled && status.message) {
      noticeHost.hidden = false;
      noticeHost.textContent = status.message;
    } else {
      noticeHost.hidden = true;
      noticeHost.textContent = '';
    }
  }
}

export function renderTaskbarView(container: HTMLElement, props: TaskbarViewProps): void {
  const { settings, status } = props;
  const draft: TaskbarSettings = {
    ...settings.taskbar,
    sideMargin: normalizeSideMarginPct(settings.taskbar.sideMargin),
  };
  const statusBadge = formatStatusBadge(draft, status);
  const colorMuted = draft.style === 'default' || draft.style === 'transparent';
  const radiusDisabled = draft.layout === 'full_width';
  const pct = Math.round(draft.opacity * 100);

  container.innerHTML = `
    <div class="section-stack">
      <section class="panel">
        <div class="panel-header">
          <div>
            <h2 class="panel-title">Taskbar Styler</h2>
            <p class="panel-desc">Customize Windows 11 backdrop material, tint color, margins, and floating dock geometry.</p>
          </div>
          <div class="tb-header-actions">
            <span class="tb-status-pill" data-tb-status-pill data-tone="${statusBadge.tone}">${escapeHtml(
              statusBadge.label
            )}</span>
            <button type="button" class="btn btn-sm btn-ghost" id="tb-reset-btn">Reset to Default</button>
          </div>
        </div>

        <div class="tb-notice" data-tb-notice ${
          draft.enabled && status.message ? '' : 'hidden'
        }>${escapeHtml(status.message ?? '')}</div>

        <div class="tb-preview-stage" data-tb-preview data-layout="${
          draft.enabled ? draft.layout : 'full_width'
        }" data-enabled="${draft.enabled ? 'true' : 'false'}">
          <div class="tb-preview-sky">
            <div class="tb-preview-sun"></div>
            <div class="tb-preview-hill tb-preview-hill-back"></div>
            <div class="tb-preview-hill tb-preview-hill-front"></div>
            <span class="tb-preview-caption">${
              draft.enabled
                ? `Live Preview · ${
                    LAYOUT_OPTIONS.find((l) => l.id === draft.layout)?.title ?? 'Taskbar'
                  }`
                : 'Previewing native Windows taskbar (enable below to apply)'
            }</span>
          </div>
          <div class="tb-preview-bar-wrap">
            <div class="tb-preview-dock">
              <span class="tb-preview-start"></span>
              <span class="tb-preview-icon"></span>
              <span class="tb-preview-icon tb-preview-icon-accent"></span>
              <span class="tb-preview-icon"></span>
              <span class="tb-preview-icon"></span>
            </div>
            <div class="tb-preview-tray">
              <span class="tb-preview-tray-dots"></span>
              <span class="tb-preview-clock"></span>
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Enable Taskbar Customization</div>
            <div class="setting-help">Restores the default Windows 11 taskbar automatically when disabled or when Papyrus closes.</div>
          </div>
          <input type="checkbox" class="switch" id="tb-enabled" ${draft.enabled ? 'checked' : ''} />
        </div>
      </section>

      <section class="panel">
        <div>
          <h2 class="panel-title">Layout &amp; Geometry</h2>
          <p class="panel-desc">Choose a full-width bar, split floating dock pills, or a centered compact bar.</p>
        </div>

        <div class="tb-layout-grid" role="group" aria-label="Taskbar layout mode">
          ${LAYOUT_OPTIONS.map(
            (opt) => `
            <button
              type="button"
              class="tb-layout-card"
              data-tb-layout="${opt.id}"
              aria-pressed="${draft.layout === opt.id}"
            >
              ${opt.svg}
              <div class="tb-layout-title-row">
                <span class="tb-layout-title">${opt.title}</span>
                ${opt.id === 'compact_bar' ? '<span class="tb-badge-exp">Experimental</span>' : ''}
              </div>
              <div class="tb-layout-desc">${opt.desc}</div>
            </button>`
          ).join('')}
        </div>

        <div class="setting-row ${radiusDisabled ? 'tb-row-muted' : ''}">
          <div>
            <label class="setting-label" for="tb-radius">Corner Radius</label>
            <div class="setting-help">${
              radiusDisabled
                ? 'Switch to Split Floating Dock or Compact Bar to round taskbar corners.'
                : 'Roundness of floating bar or pill corners.'
            }</div>
          </div>
          <div class="tb-slider-wrap">
            <input
              type="range"
              id="tb-radius"
              class="tb-range"
              min="0"
              max="22"
              step="1"
              value="${draft.cornerRadius}"
              ${radiusDisabled ? 'disabled' : ''}
            />
            <output for="tb-radius" id="tb-radius-out" class="tb-output">${draft.cornerRadius} px</output>
          </div>
        </div>

        ${
          draft.layout !== 'full_width'
            ? `<div class="setting-row">
                <div>
                  <label class="setting-label" for="tb-bottom-margin">Bottom Margin</label>
                  <div class="setting-help">Gap between floating pills and the bottom edge of the screen.</div>
                </div>
                <div class="tb-slider-wrap">
                  <input
                    type="range"
                    id="tb-bottom-margin"
                    class="tb-range"
                    min="0"
                    max="10"
                    step="1"
                    value="${draft.bottomMargin}"
                  />
                  <output for="tb-bottom-margin" id="tb-bottom-out" class="tb-output">${draft.bottomMargin} px</output>
                </div>
              </div>`
            : ''
        }

        ${
          draft.layout === 'compact_bar'
            ? `<div class="tb-inline-note" role="note">
                <strong>Note:</strong> Compact Bar is experimental — it may lag or be non-functional on some Windows builds or display layouts. An automatic overlap limiter caps maximum compactness to keep app icons separate from the clock &amp; system tray. For the smoothest floating look, use <strong>Split Floating Dock</strong>.
              </div>
              <div class="setting-row">
                <div>
                  <label class="setting-label" for="tb-side-margin">Bar Compactness</label>
                  <div class="setting-help">Tightens the compact bar smoothly within each monitor's safe non-overlapping range.</div>
                </div>
                <div class="tb-slider-wrap">
                  <input
                    type="range"
                    id="tb-side-margin"
                    class="tb-range"
                    min="0"
                    max="100"
                    step="1"
                    value="${draft.sideMargin}"
                  />
                  <output for="tb-side-margin" id="tb-side-out" class="tb-output">${draft.sideMargin}%</output>
                </div>
              </div>`
            : ''
        }

        ${
          draft.layout === 'split_dock'
            ? `<div class="setting-row">
                <div>
                  <label class="setting-label" for="tb-dock-padding">Pill Horizontal Padding</label>
                  <div class="setting-help">Breathing room around your taskbar icons and system tray inside each pill.</div>
                </div>
                <div class="tb-slider-wrap">
                  <input
                    type="range"
                    id="tb-dock-padding"
                    class="tb-range"
                    min="4"
                    max="24"
                    step="1"
                    value="${draft.dockPadding}"
                  />
                  <output for="tb-dock-padding" id="tb-pad-out" class="tb-output">${draft.dockPadding} px</output>
                </div>
              </div>`
            : ''
        }

        <div class="setting-row">
          <div>
            <div class="setting-label">Show Border Line</div>
            <div class="setting-help">Display a crisp hairline border around the taskbar or floating pills.</div>
          </div>
          <input type="checkbox" class="switch" id="tb-border" ${draft.showBorder ? 'checked' : ''} />
        </div>
      </section>

      <section class="panel">
        <div>
          <h2 class="panel-title">Backdrop Style &amp; Tint</h2>
          <p class="panel-desc">Blend your taskbar cleanly into light, dark, or animated live wallpapers.</p>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Material Style</div>
            <div class="setting-help">Choose clear glass, acrylic blur, solid tint, or Windows default chrome.</div>
          </div>
          <div class="segmented" role="group" aria-label="Taskbar backdrop style">
            ${STYLE_OPTIONS.map(
              (o) => `
              <button type="button" data-tb-style="${o.id}" aria-pressed="${
                draft.style === o.id
              }">${o.label}</button>`
            ).join('')}
          </div>
        </div>

        <div class="setting-row ${colorMuted ? 'tb-row-muted' : ''}">
          <div>
            <label class="setting-label" for="tb-tint-picker">Tint Color</label>
            <div class="setting-help">${
              colorMuted
                ? 'Select Solid, Translucent, or Blur to customize tint color.'
                : 'Base color mixed with the taskbar backdrop.'
            }</div>
          </div>
          <div class="tb-color-controls">
            <div class="tb-swatch-list" role="group" aria-label="Preset tint swatches">
              ${SWATCHES.map(
                (sw) => `
                <button
                  type="button"
                  class="tb-swatch"
                  data-tb-swatch="${sw.hex}"
                  title="${sw.name}"
                  aria-label="${sw.name} (${sw.hex})"
                  aria-pressed="${draft.tintColor.toUpperCase() === sw.hex}"
                  style="background:${sw.hex};"
                  ${colorMuted ? 'disabled' : ''}
                ></button>`
              ).join('')}
            </div>
            <label class="tb-color-input-pill" title="Custom color">
              <input
                type="color"
                id="tb-tint-picker"
                value="${escapeHtml(draft.tintColor)}"
                ${colorMuted ? 'disabled' : ''}
              />
              <code id="tb-tint-code">${escapeHtml(draft.tintColor.toUpperCase())}</code>
            </label>
          </div>
        </div>

        <div class="setting-row ${colorMuted ? 'tb-row-muted' : ''}">
          <div>
            <label class="setting-label" for="tb-opacity">Tint Opacity</label>
            <div class="setting-help">Balance between wallpaper visibility and icon contrast.</div>
          </div>
          <div class="tb-slider-wrap">
            <input
              type="range"
              id="tb-opacity"
              class="tb-range"
              min="0"
              max="100"
              step="1"
              value="${pct}"
              ${colorMuted ? 'disabled' : ''}
            />
            <output for="tb-opacity" id="tb-opacity-out" class="tb-output">${pct}%</output>
          </div>
        </div>
      </section>

      <section class="panel">
        <div>
          <h2 class="panel-title">Displays &amp; Dynamic Window Rules</h2>
          <p class="panel-desc">Control multi-monitor taskbars and automatically adapt when apps are maximized.</p>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Apply to secondary monitor taskbars</div>
            <div class="setting-help">Style secondary display taskbars in addition to the primary monitor.</div>
          </div>
          <input type="checkbox" class="switch" id="tb-secondary" ${
            draft.applyToSecondary ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Adapt when a window is maximized</div>
            <div class="setting-help">Override taskbar style on any monitor that has a maximized window.</div>
          </div>
          <input type="checkbox" class="switch" id="tb-max-override" ${
            draft.maximizedOverrideEnabled ? 'checked' : ''
          } />
        </div>

        ${
          draft.maximizedOverrideEnabled
            ? `<div class="setting-row">
                <div>
                  <div class="setting-label">Maximized Style</div>
                  <div class="setting-help">Backdrop material used when an app window fills the display.</div>
                </div>
                <div class="segmented" role="group" aria-label="Maximized taskbar style">
                  ${STYLE_OPTIONS.map(
                    (o) => `
                    <button type="button" data-tb-max-style="${o.id}" aria-pressed="${
                      draft.maximizedStyle === o.id
                    }">${o.label}</button>`
                  ).join('')}
                </div>
              </div>
              <div class="setting-row">
                <div>
                  <div class="setting-label">Snap to Full Width when maximized</div>
                  <div class="setting-help">Temporarily expand floating Split Dock or Compact Bar back to full width while maximized.</div>
                </div>
                <input type="checkbox" class="switch" id="tb-max-fullwidth" ${
                  draft.maximizedFullWidth ? 'checked' : ''
                } />
              </div>`
            : ''
        }
      </section>
    </div>
  `;

  const previewStage = container.querySelector<HTMLElement>('[data-tb-preview]');
  applyPreviewVars(previewStage, draft);

  let previewTimer: number | null = null;
  let lastPreviewSent = 0;

  const flushPreview = () => {
    previewTimer = null;
    lastPreviewSent = performance.now();
    if (draft.enabled) {
      props.onPreviewTaskbar({ ...draft });
    }
  };

  const schedulePreview = () => {
    applyPreviewVars(previewStage, draft);
    if (!draft.enabled) return;
    const elapsed = performance.now() - lastPreviewSent;
    if (elapsed >= 55) {
      if (previewTimer !== null) {
        window.clearTimeout(previewTimer);
        previewTimer = null;
      }
      flushPreview();
    } else if (previewTimer === null) {
      previewTimer = window.setTimeout(flushPreview, 55 - elapsed);
    }
  };

  const commit = (patch: Partial<TaskbarSettings>) => {
    if (previewTimer !== null) {
      window.clearTimeout(previewTimer);
      previewTimer = null;
    }
    const nextTb: TaskbarSettings = { ...draft, ...patch };
    props.onUpdateSettings({
      ...settings,
      taskbar: nextTb,
    });
  };

  container.querySelector('#tb-reset-btn')?.addEventListener('click', props.onResetDefaults);

  container.querySelector<HTMLInputElement>('#tb-enabled')?.addEventListener('change', (e) => {
    commit({ enabled: (e.target as HTMLInputElement).checked });
  });

  container.querySelector<HTMLInputElement>('#tb-border')?.addEventListener('change', (e) => {
    commit({ showBorder: (e.target as HTMLInputElement).checked });
  });

  container.querySelector<HTMLInputElement>('#tb-secondary')?.addEventListener('change', (e) => {
    commit({ applyToSecondary: (e.target as HTMLInputElement).checked });
  });

  container.querySelector<HTMLInputElement>('#tb-max-override')?.addEventListener('change', (e) => {
    commit({ maximizedOverrideEnabled: (e.target as HTMLInputElement).checked });
  });

  container.querySelector<HTMLInputElement>('#tb-max-fullwidth')?.addEventListener('change', (e) => {
    commit({ maximizedFullWidth: (e.target as HTMLInputElement).checked });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-tb-layout]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const layout = btn.dataset.tbLayout as TaskbarLayout;
      commit({ layout, enabled: true });
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-tb-style]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const style = btn.dataset.tbStyle as TaskbarStyle;
      commit({
        style,
        enabled: style !== 'default' ? true : draft.enabled,
      });
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-tb-max-style]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const maximizedStyle = btn.dataset.tbMaxStyle as TaskbarStyle;
      commit({ maximizedStyle });
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-tb-swatch]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const hex = btn.dataset.tbSwatch || '#181614';
      commit({ tintColor: hex, enabled: true });
    });
  });

  const colorInput = container.querySelector<HTMLInputElement>('#tb-tint-picker');
  const colorCode = container.querySelector<HTMLElement>('#tb-tint-code');
  colorInput?.addEventListener('input', () => {
    draft.tintColor = colorInput.value.toUpperCase();
    if (colorCode) colorCode.textContent = draft.tintColor;
    schedulePreview();
  });
  colorInput?.addEventListener('change', () => {
    commit({ tintColor: colorInput.value.toUpperCase(), enabled: true });
  });

  const bindRange = (
    selector: string,
    outSelector: string,
    format: (v: number) => string,
    applyDraft: (v: number) => void,
    commitPatch: (v: number) => Partial<TaskbarSettings>
  ) => {
    const input = container.querySelector<HTMLInputElement>(selector);
    const out = container.querySelector<HTMLElement>(outSelector);
    if (!input) return;
    input.addEventListener('input', () => {
      const v = Number(input.value);
      applyDraft(v);
      if (out) out.textContent = format(v);
      schedulePreview();
    });
    input.addEventListener('change', () => {
      const v = Number(input.value);
      commit(commitPatch(v));
    });
  };

  bindRange(
    '#tb-radius',
    '#tb-radius-out',
    (v) => `${v} px`,
    (v) => {
      draft.cornerRadius = v;
    },
    (v) => ({ cornerRadius: v })
  );

  bindRange(
    '#tb-bottom-margin',
    '#tb-bottom-out',
    (v) => `${v} px`,
    (v) => {
      draft.bottomMargin = v;
    },
    (v) => ({ bottomMargin: v })
  );

  bindRange(
    '#tb-side-margin',
    '#tb-side-out',
    (v) => `${v}%`,
    (v) => {
      draft.sideMargin = v;
    },
    (v) => ({ sideMargin: v })
  );

  bindRange(
    '#tb-dock-padding',
    '#tb-pad-out',
    (v) => `${v} px`,
    (v) => {
      draft.dockPadding = v;
    },
    (v) => ({ dockPadding: v })
  );

  bindRange(
    '#tb-opacity',
    '#tb-opacity-out',
    (v) => `${v}%`,
    (v) => {
      draft.opacity = v / 100;
    },
    (v) => ({ opacity: v / 100 })
  );
}
