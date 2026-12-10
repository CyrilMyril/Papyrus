# Papyrus

A minimalist, lightweight live wallpaper engine for Windows and macOS built with Tauri v2 (Rust + WebView2/WKWebView) and TypeScript.

## Features

- Supports videos, images, animated GIFs/WebP, interactive HTML bundles, and web URLs
- Includes 9 interactive built-in Papyrus wallpapers
- Multi-monitor independent, duplicate, and span modes with zoom and shift framing
- Live cursor forwarding, Open-Meteo weather, location, and clock signals (`window.papyrus`)
- Automatic pause on fullscreen/maximized windows, battery, or screen lock, plus FPS and quality scaling
- System tray / menu bar background mode and optional launch-at-login toggle
- Windows 11 taskbar customization (Windows only — full width, split floating dock, compact bar, material blur, and maximized window overrides)

## Build & Run

### Windows
**Requirements:** Windows 10/11 (with WebView2), Node.js, Rust, and Visual Studio C++ Build Tools.

```powershell
npm install
npm run tauri dev
```

To build a standalone Windows installer (`.exe` / `.msi` under `src-tauri/target/release/bundle/`):

```powershell
npm run tauri build
```

### macOS
**Requirements:** macOS 11+, Xcode Command Line Tools (`xcode-select --install`), Node.js, and Rust.

```bash
npm install
npm run tauri dev
```

To build a standalone macOS `.app` / `.dmg` under `src-tauri/target/release/bundle/` (or a Universal binary for Apple Silicon + Intel):

```bash
npm run tauri build -- --bundles app,dmg
# Universal (Apple Silicon + Intel):
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm run tauri build -- --target universal-apple-darwin --bundles app,dmg
```

## Project Structure

```text
.
├── src/                  # Frontend UI & wallpaper host (TypeScript + Vite)
├── src-tauri/            # Rust backend, Win32/macOS desktop embedding & Tauri config
├── wallpapers-builtin/   # 9 starter interactive wallpapers
└── .github/workflows/    # Windows & macOS CI test and GitHub Release installer workflows
```

## Copyright & Third-Party Services

- **Code & Built-in Wallpapers:** All original Papyrus source code, UI, and the 9 wallpapers in `wallpapers-builtin/` are released under the [MIT License](LICENSE).
- **User-Imported Media:** Users are responsible for respecting the licenses and copyrights of any videos, images, HTML bundles, or web pages they add to Papyrus.
- **Dependencies:** Open-source packages in `package.json` and `src-tauri/Cargo.toml` remain under their respective licenses.
- **Weather & Geolocation:** Weather and city search use [Open-Meteo](https://open-meteo.com/) (free non-commercial use, data under CC BY 4.0). Optional automatic IP location uses [ipwho.is](https://ipwho.is/) with [GeoJS](https://www.geojs.io/) as fallback.

## AI Usage Disclosure

This project—including the Rust/Win32 backend, TypeScript/CSS frontend, the 9 built-in starter wallpapers, tests, and documentation—was created with AI assistance (Google Antigravity / Gemini), guided, tested, and iteratively refined by the repository author.
