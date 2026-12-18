# Phase 7C — 2-Mode Artan Launcher, Dockbar, Wallpapers & Light/Dark Themes

This document covers the **2-mode Artan Start Menu / Launcher (`start_menu.rs`)**, drag-to-reorder **Dockbar & Panels (`panel.rs`)**, live **Light / Dark Theme** engine (`theme.rs`), standalone **Settings (`apps/artan_settings`)**, and graphical power transition screens.

## 1. Dual Theme Engine: Light & Dark Modes (`kernel/src/ui/theme.rs`)

- **`ThemeMode::Dark` (*Artan UI Dark*):** Smoked-glass panels and window frames, cobalt accent (`#1F6FEB`), and procedural night-aurora backdrop.
- **`ThemeMode::Light` (*Artan UI Light*):** Frosted milk-glass panels and window frames, sapphire accent (`#0969DA`), porcelain client canvases (`#FAFCFF`), and high-contrast ink typography.
- **Instant Live Reflow:** Switching themes immediately updates native surfaces, Ring 3 `.artapp` windows (`WIN_EVENT_THEME_CHANGED`), Lock/Welcome screens, and terminal scrollback without restarting apps.

## 2. 2-Mode Artan Start Menu / Launcher (`kernel/src/ui/start_menu.rs`)

Dynamically discovers all built-in and installed `.artapp` packages across `/System/Apps` and `/Artan/Apps`:

- **Two Presentation Modes:**
  - **Panel Mode (`panel`):** Compact frosted-glass popup anchored to the active panel edge.
  - **Full-Screen Mode (`fullscreen`):** Full-viewport frosted-glass overlay with multi-column app browsing.
- **View, Sorting & Icon Sizes:**
  - **Views:** `List` (`list`) and `Grid` (`grid`).
  - **Sorting:** `A–Z Alphabet` (`alphabet`, with locale-aware Turkish `'İ'` grouping under `tr-TR`) and `Flat List` (`flat`).
  - **Icon Sizes:** `Small` (`small`), `Medium` (`medium`), and `Large` (`large`).
- **Search, Scrolling & Session Footer:** Leading-icon live search box, mouse-wheel/keyboard/scrollbar scrolling clipped via `Compositor::set_clip`, active user session card, and **Lock / Sign Out / Restart / Shut Down** actions.
- **Power Transition Screens (`kernel/src/arch/power.rs` + `boot_splash.rs`):** Shutdown and Reboot save window states, flush VFS (`fs::sync`), present a minimal full-screen **`Shutting down...`** / **`Restarting...`** spinning-ring screen, and cleanly power off or reset hardware.

## 3. Panels, Drag-to-Reorder Dockbar & Settings (`panel.rs`, `apps/artan_settings/`)

- **Panel Options:** 3 panel layouts (`top`, `bottom`, `both`), toggleable **Floating Panels (`panel_floating`)**, Dockbar display mode (`icon_only` / `icon_title`), width mode (`full` / `content`), and alignment (`left` / `center` / `right`).
- **Dockbar Drag-to-Reorder:** Both pinned shortcuts and unpinned running windows can be reordered left/right by dragging (`6 px` click-vs-drag threshold, lifted floating preview, drop-zone slot, and `Esc`/right-click cancel) with per-user `dock_order` persistence across reboots.
- **Settings (`apps/artan_settings`):** Isolated Ring 3 `.artapp` with 3 tabs (**Appearance**, **Effects FX**, **System**).

## 4. Persistent Per-User Profile (`desktop.cfg` & `constants.rs`)

All appearance, panel, Dockbar, Launcher, and per-surface effects settings persist per user (`/Artan/Users/<user>/desktop.cfg` or `/Data/System/desktop.cfg`) using canonical keys and values from `kernel/src/ui/constants.rs` (`PANEL.*`, `LAUNCHER.*`, `THEME.*`, `CFG_KEY.*`):

```ini
panel_mode=both
panel_floating=true
dock_mode=icon_only
dock_width=full
dock_align=center
dock_order=artan.filemanager,artan.terminal,artan.settings,artan.devices
theme_mode=dark
launcher_mode=panel
launcher_view=list
launcher_sort=alphabet
launcher_icon_size=medium
fx_panel_blur=8
fx_panel_alpha=186
fx_window_blur=10
fx_window_alpha=220
fx_launcher_blur=12
fx_launcher_alpha=210
wallpaper=/System/ui/Wallpapers/wallpaper_05.jpg
```

## 5. Shell Commands (`kernel/src/shell.rs`)

- `theme [dark | light | toggle]`
- `panel <top|bottom|both | float [on|off] | dock <icon|title> | dockwidth <full|content> | dockalign <left|center|right>>`
- `start [open|close | panel|fullscreen | list|grid | alphabet|flat | small|medium|large]`
- `open settings` | `shutdown` | `reboot`
