# Papyrus

A minimalist, lightweight live wallpaper engine for Windows built with Tauri v2 (Rust + WebView2) and TypeScript.

## Features

- Supports videos, images, animated GIFs/WebP, interactive HTML bundles, and web URLs
- Includes 9 interactive built-in Papyrus wallpapers
- Multi-monitor independent, duplicate, and span modes with zoom and shift framing
- Live cursor forwarding, Open-Meteo weather, location, and clock signals (`window.papyrus`)
- Automatic pause on fullscreen/maximized windows, battery, or screen lock, plus FPS and quality scaling
- System tray background mode and optional Windows startup toggle

## Build & Run

**Requirements:** Windows 10/11 (with WebView2), Node.js, Rust, and Visual Studio C++ Build Tools.

```powershell
npm install
npm run tauri dev
```

To build a standalone installer (`.exe` / `.msi` under `src-tauri/target/release/bundle/`):

```powershell
npm run tauri build
```

## Project Structure

```text
.
├── src/                  # Frontend UI & wallpaper host (TypeScript + Vite)
├── src-tauri/            # Rust backend, Win32 desktop embedding & Tauri config
├── wallpapers-builtin/   # 9 starter interactive wallpapers
└── .github/workflows/    # Windows CI build & test workflow
```

## Copyright & Third-Party Services

- **Code & Built-in Wallpapers:** All original Papyrus source code, UI, and the 9 wallpapers in `wallpapers-builtin/` are released under the [MIT License](LICENSE).
- **User-Imported Media:** Users are responsible for respecting the licenses and copyrights of any videos, images, HTML bundles, or web pages they add to Papyrus.
- **Dependencies:** Open-source packages in `package.json` and `src-tauri/Cargo.toml` remain under their respective licenses.
- **Weather & Geolocation:** Weather and city search use [Open-Meteo](https://open-meteo.com/) (free non-commercial use, data under CC BY 4.0). Optional automatic IP location uses [ipwho.is](https://ipwho.is/) with [GeoJS](https://www.geojs.io/) as fallback.

## AI Usage Disclosure

This project—including the Rust/Win32 backend, TypeScript/CSS frontend, the 9 built-in starter wallpapers, tests, and documentation—was created with AI assistance (Google Antigravity / Gemini), guided, tested, and iteratively refined by the repository author.
