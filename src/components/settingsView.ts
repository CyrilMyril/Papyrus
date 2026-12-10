import type { AppSettings, ThemePreference } from '../types';
import { escapeHtml, IS_MACOS } from '../utils';

interface SettingsViewProps {
  settings: AppSettings;
  libraryDir: string;
  onUpdateSettings: (next: AppSettings) => void;
  onToggleStartup: (enabled: boolean) => void;
  onChangeTheme: (theme: ThemePreference) => void;
  onOpenLibraryFolder: () => void;
}

export function renderSettingsView(container: HTMLElement, props: SettingsViewProps): void {
  const { settings } = props;
  const sysIsDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
  const systemLabel = `System (Currently ${sysIsDark ? 'dark' : 'light'})`;

  container.innerHTML = `
    <div class="section-stack">
      <section class="panel">
        <h2 class="panel-title">Startup &amp; ${IS_MACOS ? 'Menu Bar' : 'Tray'} Behavior</h2>

        <div class="setting-row">
          <div>
            <div class="setting-label">${
              IS_MACOS ? 'Launch at Login' : 'Run on Windows Startup'
            }</div>
            <div class="setting-help">${
              IS_MACOS
                ? 'Launches Papyrus silently into the menu bar when you sign in to macOS.'
                : 'Launches Papyrus silently into the system tray when you sign in to Windows.'
            }</div>
          </div>
          <input type="checkbox" class="switch" id="set-startup" ${
            settings.runOnStartup ? 'checked' : ''
          } />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Unload Manager UI when Closed (${
              IS_MACOS ? 'Keep in Menu Bar' : 'Minimize to Tray'
            })</div>
            <div class="setting-help">Destroys the manager WebView window on close so RAM stays near zero while wallpapers keep running.</div>
          </div>
          <input type="checkbox" class="switch" id="set-tray" ${
            settings.minimizeToTray ? 'checked' : ''
          } />
        </div>
      </section>

      <section class="panel">
        <h2 class="panel-title">Appearance</h2>
        <div class="setting-row">
          <div>
            <div class="setting-label">Color Theme</div>
            <div class="setting-help">Warm Parchment light mode and Sumi Charcoal dark mode.</div>
          </div>
          <div class="segmented" role="group" aria-label="Color theme">
            <button type="button" data-theme="system" aria-pressed="${
              settings.theme === 'system'
            }">${systemLabel}</button>
            <button type="button" data-theme="light" aria-pressed="${
              settings.theme === 'light'
            }">Light</button>
            <button type="button" data-theme="dark" aria-pressed="${
              settings.theme === 'dark'
            }">Dark</button>
          </div>
        </div>
      </section>

      <section class="panel">
        <h2 class="panel-title">Storage &amp; About</h2>
        <div class="setting-row">
          <div>
            <div class="setting-label">Papyrus Data Directory</div>
            <div class="setting-help"><code>${escapeHtml(props.libraryDir)}</code></div>
          </div>
          <button type="button" class="btn btn-sm" id="set-open-dir">Open Folder</button>
        </div>
        <div class="setting-row">
          <div>
            <div class="setting-label">Papyrus v1.1.1</div>
            <div class="setting-help">Built with Rust, Tauri v2, ${
              IS_MACOS ? 'WKWebView' : 'WebView2'
            }, and Open-Meteo keyless weather.</div>
          </div>
        </div>
      </section>
    </div>
  `;

  container.querySelector<HTMLInputElement>('#set-startup')?.addEventListener('change', (e) => {
    props.onToggleStartup((e.target as HTMLInputElement).checked);
  });

  container.querySelector<HTMLInputElement>('#set-tray')?.addEventListener('change', (e) => {
    props.onUpdateSettings({
      ...settings,
      minimizeToTray: (e.target as HTMLInputElement).checked,
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-theme]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onChangeTheme(btn.dataset.theme as ThemePreference);
    });
  });

  container.querySelector('#set-open-dir')?.addEventListener('click', props.onOpenLibraryFolder);
}
