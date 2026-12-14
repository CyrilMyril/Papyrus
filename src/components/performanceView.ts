import type { AppSettings, RuntimeStatus } from '../types';
import { escapeHtml, IS_MACOS } from '../utils';

interface PerformanceViewProps {
  settings: AppSettings;
  runtime: RuntimeStatus;
  onUpdateSettings: (next: AppSettings) => void;
}

const FPS_OPTIONS = [
  { val: 15, label: '15 FPS' },
  { val: 24, label: '24 FPS' },
  { val: 30, label: '30 FPS' },
  { val: 60, label: '60 FPS' },
  { val: 0, label: 'Native' },
];

const QUALITY_OPTIONS = [
  { val: 0.5, label: 'Eco (0.5×)' },
  { val: 0.75, label: 'Balanced (0.75×)' },
  { val: 1.0, label: 'Native (1.0×)' },
];

export function renderPerformanceView(
  container: HTMLElement,
  props: PerformanceViewProps
): void {
  const { settings, runtime } = props;

  container.innerHTML = `
    <div class="section-stack">
      <section class="panel">
        <div class="panel-header">
          <div>
            <h2 class="panel-title">Power &amp; Resource Guard</h2>
            <p class="panel-desc">
              ${
                runtime.paused
                  ? `Currently paused: ${escapeHtml(runtime.pauseReason || 'Auto-paused')}`
                  : runtime.pausedMonitors.length > 0 && runtime.pauseReason
                  ? escapeHtml(runtime.pauseReason)
                  : runtime.onBattery
                  ? 'Running on battery power'
                  : 'Running smoothly with low-overhead scheduling'
              }
            </p>
          </div>
          <span class="cap-pill">${runtime.onBattery ? 'On Battery' : 'AC Power'}</span>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Pause when a fullscreen app or game is active</div>
            <div class="setting-help">Frees GPU &amp; CPU automatically while gaming, watching fullscreen video, or using fullscreen Split View.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-fullscreen" ${
            settings.pauseOnFullscreen ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Pause when a window is maximized</div>
            <div class="setting-help">Halts rendering whenever maximized or split-view windows cover the screen.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-maximized" ${
            settings.pauseOnMaximized ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Pause on battery / Energy Saver</div>
            <div class="setting-help">Protects laptop battery life when unplugged.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-battery" ${
            settings.pauseOnBattery ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Pause when workstation is locked or screensaver runs</div>
            <div class="setting-help">Stops rendering and cursor polling while away from your desk.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-lock" ${
            settings.pauseOnLock ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Per-monitor smart pause</div>
            <div class="setting-help">Only pause the monitor covered by a fullscreen app instead of all displays.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-permon" ${
            settings.pausePerMonitor ? 'checked' : ''
          } />
        </div>
      </section>

      <section class="panel">
        <h2 class="panel-title">Frame Rate &amp; Render Quality</h2>

        <div class="setting-row">
          <div>
            <div class="setting-label">Global FPS Cap</div>
            <div class="setting-help">Caps interactive animation frames &amp; cursor polling rate to keep CPU/GPU usage tiny.</div>
          </div>
          <div class="segmented" role="group" aria-label="Global FPS cap">
            ${FPS_OPTIONS.map(
              (o) => `
              <button type="button" data-fps="${o.val}" aria-pressed="${
                settings.globalFpsCap === o.val
              }">${o.label}</button>`
            ).join('')}
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Render Resolution Scale</div>
            <div class="setting-help">Scales canvas/shader pixel density via <code>window.papyrus.getEffectiveDpr()</code>.</div>
          </div>
          <div class="segmented" role="group" aria-label="Render quality scale">
            ${QUALITY_OPTIONS.map(
              (o) => `
              <button type="button" data-quality="${o.val}" aria-pressed="${
                Math.abs(settings.qualityScale - o.val) < 0.05
              }">${o.label}</button>`
            ).join('')}
          </div>
        </div>

        ${
          IS_MACOS
            ? ''
            : `
        <div class="setting-row">
          <div>
            <div class="setting-label">Hardware Acceleration (GPU)</div>
            <div class="setting-help">Use GPU acceleration for smoother rendering and lower CPU usage. Turn off to render wallpapers on the CPU and avoid GPU usage.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-hw-accel" ${
            settings.hardwareAcceleration ? 'checked' : ''
          } />
        </div>`
        }

        <div class="setting-row">
          <div>
            <div class="setting-label">Global Cursor Tracking</div>
            <div class="setting-help">Forward desktop cursor movement &amp; clicks to interactive wallpapers.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-cursor" ${
            settings.cursorTrackingGlobal ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Track cursor only when desktop is focused</div>
            <div class="setting-help">Ignore mouse movement while working inside other application windows.</div>
          </div>
          <input type="checkbox" class="switch" id="perf-cursor-desk" ${
            settings.cursorOnlyOnDesktop ? 'checked' : ''
          } />
        </div>
      </section>
    </div>
  `;

  const bindToggle = (id: string, key: keyof AppSettings) => {
    container.querySelector<HTMLInputElement>(id)?.addEventListener('change', (e) => {
      props.onUpdateSettings({
        ...settings,
        [key]: (e.target as HTMLInputElement).checked,
      });
    });
  };

  bindToggle('#perf-fullscreen', 'pauseOnFullscreen');
  bindToggle('#perf-maximized', 'pauseOnMaximized');
  bindToggle('#perf-battery', 'pauseOnBattery');
  bindToggle('#perf-lock', 'pauseOnLock');
  bindToggle('#perf-permon', 'pausePerMonitor');
  bindToggle('#perf-hw-accel', 'hardwareAcceleration');
  bindToggle('#perf-cursor', 'cursorTrackingGlobal');
  bindToggle('#perf-cursor-desk', 'cursorOnlyOnDesktop');

  container.querySelectorAll<HTMLButtonElement>('[data-fps]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onUpdateSettings({ ...settings, globalFpsCap: Number(btn.dataset.fps) });
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-quality]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onUpdateSettings({ ...settings, qualityScale: Number(btn.dataset.quality) });
    });
  });
}
