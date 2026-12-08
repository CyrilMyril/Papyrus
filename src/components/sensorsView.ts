import { api } from '../api';
import type { AppSettings, LocationData, SensorSnapshot } from '../types';
import { escapeHtml, showToast } from '../utils';

interface SensorsViewProps {
  settings: AppSettings;
  sensors: SensorSnapshot;
  onUpdateSettings: (next: AppSettings) => void;
  onRefreshWeather: () => Promise<void>;
}

export function renderSensorsView(container: HTMLElement, props: SensorsViewProps): void {
  const { settings, sensors } = props;
  const wx = sensors.weather;
  const loc = sensors.location;
  const tempDisplay = wx
    ? settings.weatherUnit === 'f'
      ? `${Math.round(wx.temperatureF)}°F`
      : `${Math.round(wx.temperatureC)}°C`
    : '--°';

  const locDisplay = loc
    ? `${loc.city}${loc.region ? `, ${loc.region}` : ''}${loc.country ? `, ${loc.country}` : ''}`
    : 'Not resolved yet';

  let searchTimer: number | undefined;

  container.innerHTML = `
    <div class="section-stack">
      <section class="panel">
        <div class="weather-hero">
          <div>
            <div class="weather-temp">${escapeHtml(tempDisplay)}</div>
            <div class="setting-label" style="margin-top:6px;">${escapeHtml(
              wx ? wx.description : 'Waiting for live weather'
            )}</div>
            <div class="setting-help">${escapeHtml(locDisplay)}</div>
          </div>
          <div style="text-align:right; display:flex; flex-direction:column; gap:8px; align-items:flex-end;">
            <button type="button" class="btn btn-sm" id="wx-refresh-btn">Refresh Now</button>
            ${
              wx
                ? `<div class="setting-help">Humidity ${wx.humidity}% · Wind ${Math.round(
                    wx.windKph
                  )} km/h</div>`
                : ''
            }
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Temperature Unit</div>
            <div class="setting-help">Passed to weather-aware wallpapers via <code>window.papyrus.weather.unit</code>.</div>
          </div>
          <div class="segmented" role="group" aria-label="Temperature unit">
            <button type="button" data-unit="c" aria-pressed="${settings.weatherUnit === 'c'}">Celsius (°C)</button>
            <button type="button" data-unit="f" aria-pressed="${settings.weatherUnit === 'f'}">Fahrenheit (°F)</button>
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Location Mode</div>
            <div class="setting-help">Keyless Open-Meteo weather with automatic IP lookup or manual city pinning.</div>
          </div>
          <div class="segmented" role="group" aria-label="Location mode">
            <button type="button" data-locmode="auto" aria-pressed="${
              settings.locationMode === 'auto'
            }">Auto-Detect</button>
            <button type="button" data-locmode="manual" aria-pressed="${
              settings.locationMode === 'manual'
            }">Manual City</button>
          </div>
        </div>

        ${
          settings.locationMode === 'manual'
            ? `
          <div class="field">
            <label for="city-search">Search City (Open-Meteo Geocoding)</label>
            <input
              type="search"
              class="input"
              id="city-search"
              placeholder="Type a city name, e.g. Tokyo, London, Seattle..."
              value="${escapeHtml(settings.manualLocation?.city ?? '')}"
            />
            <div class="city-results" id="city-results"></div>
          </div>
        `
            : ''
        }

        <div class="setting-row">
          <div>
            <div class="setting-label">Weather Refresh Interval</div>
            <div class="setting-help">Background sync cadence (zero network activity when paused).</div>
          </div>
          <select class="select" id="wx-interval">
            ${[10, 15, 30, 60]
              .map(
                (m) =>
                  `<option value="${m}" ${
                    settings.weatherRefreshMinutes === m ? 'selected' : ''
                  }>Every ${m} min</option>`
              )
              .join('')}
          </select>
        </div>
      </section>

      <section class="panel">
        <h2 class="panel-title">Papyrus Creator SDK (<code>window.papyrus</code>)</h2>
        <p class="panel-desc">
          Interactive HTML/CSS/JS wallpapers automatically receive live cursor, weather, location, date/time, and FPS/pause events via <code>window.papyrus</code> — plus standard DOM <code>pointermove</code> and <code>click</code> events.
        </p>
        <pre class="code-block">window.papyrus.onCursor((c) =&gt; { /* c.x, c.y, c.normX, c.normY, c.down */ });
window.papyrus.onWeather((w) =&gt; { /* w.condition, w.temperatureC, w.unit */ });
window.papyrus.onLocation((l) =&gt; { /* l.city, l.latitude, l.longitude */ });
window.papyrus.onTime((t) =&gt; { /* t.hour, t.minute, t.formattedDate */ });
const dpr = window.papyrus.getEffectiveDpr();</pre>
      </section>
    </div>
  `;

  container.querySelector('#wx-refresh-btn')?.addEventListener('click', async (e) => {
    const btn = e.currentTarget as HTMLButtonElement;
    btn.disabled = true;
    btn.textContent = 'Refreshing…';
    try {
      await props.onRefreshWeather();
      showToast('Weather & location updated');
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err), true);
    } finally {
      btn.disabled = false;
      btn.textContent = 'Refresh Now';
    }
  });

  container.querySelectorAll<HTMLButtonElement>('[data-unit]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onUpdateSettings({
        ...settings,
        weatherUnit: btn.dataset.unit as 'c' | 'f',
      });
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-locmode]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onUpdateSettings({
        ...settings,
        locationMode: btn.dataset.locmode as 'auto' | 'manual',
      });
    });
  });

  container.querySelector<HTMLSelectElement>('#wx-interval')?.addEventListener('change', (e) => {
    props.onUpdateSettings({
      ...settings,
      weatherRefreshMinutes: Number((e.target as HTMLSelectElement).value),
    });
  });

  const cityInput = container.querySelector<HTMLInputElement>('#city-search');
  const resultsBox = container.querySelector<HTMLElement>('#city-results');
  cityInput?.addEventListener('input', () => {
    window.clearTimeout(searchTimer);
    const q = cityInput.value.trim();
    if (q.length < 2) {
      if (resultsBox) resultsBox.innerHTML = '';
      return;
    }
    searchTimer = window.setTimeout(async () => {
      try {
        const matches = await api.searchLocations(q);
        if (!resultsBox) return;
        resultsBox.innerHTML = matches
          .map(
            (loc: LocationData, idx: number) => `
            <button type="button" class="city-option" data-city-idx="${idx}">
              ${escapeHtml(loc.city)}${loc.region ? `, ${escapeHtml(loc.region)}` : ''}${
              loc.country ? `, ${escapeHtml(loc.country)}` : ''
            }
            </button>`
          )
          .join('');
        resultsBox.querySelectorAll<HTMLButtonElement>('[data-city-idx]').forEach((btn) => {
          btn.addEventListener('click', () => {
            const chosen = matches[Number(btn.dataset.cityIdx)];
            if (!chosen) return;
            props.onUpdateSettings({
              ...settings,
              locationMode: 'manual',
              manualLocation: chosen,
            });
            showToast(`Location pinned to ${chosen.city}`);
          });
        });
      } catch (_) {}
    }, 320);
  });
}
