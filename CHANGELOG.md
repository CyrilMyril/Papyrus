# Changelog

All notable changes to Papyrus will be documented in this file.

## [1.1.3] - 2026-12-13

### Fixed
- **Split-View Auto-Pause Detection (Windows & macOS)**: Added exact sweep-line multi-window union coverage (`clipped_union_coverage`) in `power_guard.rs` so two or more tiled/split-view windows covering a monitor full-screen or across the desktop work area properly pause wallpapers under both *Pause on fullscreen* (including macOS native Split View with divider gap & notch inset and edge-to-edge Windows snaps) and *Pause on maximized*. Also added a `WS_EX_LAYERED` `alpha == 0` filter on Windows so invisible overlay windows are ignored.

## [1.1.2] - 2026-12-13

### Fixed
- **GitHub Release Windows Assets**: Updated `.github/workflows/release.yml` to use recursive globs (`release-assets/**/*.exe`, `release-assets/**/*.msi`, `release-assets/**/*.dmg`) and verify all three installer formats exist before publishing, fixing an issue where `nsis/` and `msi/` subdirectories were skipped and only the macOS `.dmg` was attached to GitHub Releases.

## [1.1.1] - 2026-12-10

### Fixed
- **macOS Gradient Banding**: Replaced un-dithered full-screen and radial Canvas 2D gradients across all 9 built-in wallpapers with float64 TPDF-dithered offscreen backdrops, pre-rendered dithered radial glow sprites, and multi-stop eased + noise-dithered CSS radial gradients (`Chrono Linen`), eliminating concentric color bands on macOS CoreGraphics/WKWebView.
- **macOS Wallpaper Jitter & App Nap Throttling**:
  - Acquired a latency-critical `NSProcessInfo` App Nap activity assertion (`NSActivityUserInitiatedAllowingIdleSystemSleep | NSActivityLatencyCritical`) while desktop wallpapers are actively unpaused so macOS no longer throttles behind-icon `WKWebView` rendering.
  - Added adaptive VSync period tolerance and phase-locked frame stepping to `requestAnimationFrame` in the wallpaper bridge (`protocol.rs`), preventing missed-VSync frame drops when capped at 60 FPS.
  - Coalesced synthetic cursor `mousemove`/`pointermove` DOM dispatches to one per animation frame while dispatching button press/release changes immediately, and throttled macOS `WKWebView` cursor-move `eval` IPC to ~30 Hz without delaying clicks.
  - Normalized cursor smoothing and particle/ripple velocities by clamped frame `dt` across all animated built-in wallpapers.
- **Cartographer's Relief Polygons & Click Jitter (Windows & macOS)**: Upgraded `topo-parchment` from disconnected line segments on a coarse grid to a higher-resolution `96×60` grid with asymptotic decider saddle disambiguation, integer-edge contour chaining, C¹ midpoint quadratic Bezier smoothing, aspect-corrected distances, and a broad alias-free click swell.

## [1.1.0] - 2026-12-10

### Added
- **macOS Support**: Desktop-level wallpaper embedding (`CGDesktopWindowLevelKey`), CoreGraphics display enumeration, global cursor tracking, IOKit/CG power guard, `LaunchAgents` startup toggle, `.icns` icon, and cross-platform CI + Universal `.dmg` release builds (with Windows-only Taskbar customization & WebView2 GPU flags excluded on macOS).
- **Windows 11 Taskbar Customization**: Full-width, Split Floating Dock, and Experimental Compact Bar layouts via native XAML Diagnostics (`papyrus_taskbar_tap.dll`), custom tint/opacity/radius/margins, secondary monitor support, and maximized-window rules.
- **Hardware Acceleration Toggle & Freeze-Frame Pause**: Added WebView2 GPU toggle in Efficiency settings and frame-accurate pause visuals instead of blank screens.

### Fixed
- **Windows 11 26H2 Boot Wallpaper Invisibility**: Ensured `0x052C` initializes `WorkerW` even when `Progman` boots with `WS_EX_NOREDIRECTIONBITMAP`, and added self-healing Z-order (`[SHELLDLL_DefView, Papyrus, WorkerW]`) detection and repair.
- **Minimum-Width Sidebar Layout Bug**: Fixed the `<= 860px` CSS breakpoint that collapsed the sidebar buttons (`Pause`, `Stop`, `Quit Papyrus`) at the minimum window width on both Windows and macOS.
- **Cursor Mapping & Fullscreen Auto-Pause**: Fixed vertical/multi-monitor cursor offset and fullscreen detection in Span and per-monitor modes.

## [1.0.0] - 2026-12-08

- Initial release of Papyrus live wallpaper engine with 9 built-in interactive wallpapers, video/image/HTML/web URL support, multi-monitor layouts, Open-Meteo sensors, and power guard.
