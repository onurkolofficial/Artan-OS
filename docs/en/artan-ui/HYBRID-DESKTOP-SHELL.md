# Phase 22 — Hybrid Desktop Shell Architecture (`desktop.artapp` & `shell.artapp`)

This document describes Artan OS's complete **Ring 0 Compositor + Dual Isolated Ring 3 System Shells** (*Hybrid Model — Stage A + Stage B*), the Layer-Shell ABI (`SYS_SHELL_OP = 52`), the `ShellRegion` real frosted-glass blur contract, `[SVC]` protection, and dual **Shell Watchdog** crash recovery.

## 1. Layer Separation (Hybrid Model)

- **Ring 0 Core (Performance & Security Boundary):**
  - `compositor.rs` & `effects.rs`: Real-time frosted-glass backdrop blur, soft drop shadows, `scene_cache` O(1) cursor fast-path, and subrect-clipped `ARGB32` blitting.
  - `window.rs`, `snap_flyout.rs`, `task_switcher.rs`, `context_menu.rs`, `dialog.rs`: SHM window lifecycle, 8-way resize, virtual workspaces (`1–4`), Snap Layouts, and `Alt+Tab`.
  - `boot_splash.rs` & `lock_screen.rs`: Trusted boot, recovery, and full-screen Lock/Sign-In surface.
- **Ring 3 Shell 1 — Desktop Workspace (`/System/Apps/desktop.artapp`, `artan.desktop`, Layer 1):**
  - `LAYER_BACKGROUND` transparent `ARGB32` surface implementing `.artcut` + `/Desktop` O(1) sync, rubber-band **Marquee** selection, multi-icon group dragging, `Enter`/`Delete`/`Ctrl+A`, and native desktop context menu routing.
- **Ring 3 Shell 2 — Panel, Dock, Launcher & Popups (`/System/Apps/shell.artapp`, `artan.shell`, Layers 3–4):**
  - `LAYER_PANEL` surface hosting the Top Status Bar, floating Dockbar (horizontal drag-reorder, unified pinned+running indicators, workspace capsule), 2-mode Start Menu + pure-integer **Spotlight** search (`256*4` + VFS file search), Quick Settings (2×3 toggles + draggable Volume/Brightness sliders), Calendar popup, and Notification Center / live Toast banners.
  - Declares active [`ShellRegion`] rects via `SYS_SHELL_OP (SET_REGIONS)` so Ring 0 applies real frosted-glass backdrop blur + soft shadows and blits strictly those subrects (zero cycles wasted on empty center screen).

## 2. Layer-Shell Protocol (`SYS_SHELL_OP = 52`)

- **Capability Gate:** Only official `/System/Apps/desktop.artapp` and `/System/Apps/shell.artapp` packages holding `AppCapabilities::SYSTEM_SHELL` may attach Layer-Shell surfaces or invoke `SYS_SHELL_OP (52)`.
- **Operations (`shell_op`):** `GET_WORK_AREA`, `GET_ACTIVE_USER`, `OPEN_PATH`, `OPEN_DESKTOP_MENU`, `REGISTER_DESKTOP`, `GET_DESKTOP_GEN`, `LIST_INSTALLED_APPS`, `TRIGGER_ACTION`, `LIST_WINDOWS`, `CONTROL_WINDOW`, `GET_SHELL_STATE`, `SET_REGIONS`, `SHELL_MUTATE`, `SEARCH_FILES`, `REGISTER_SHELL`.
- **Events:** `win_event::WORK_AREA_CHANGED (15)` and `win_event::SHELL_CMD (16)` (`TOGGLE_START_MENU`, `TOGGLE_CALENDAR`, `TOGGLE_QUICK_SETTINGS`, `TOGGLE_NOTIFICATIONS`, `DISMISS_OVERLAYS`, `STATE_CHANGED`, `SIMULATE_CRASH`).

## 3. Service Protection (`[SVC]`), Dual Watchdog & CLI

- Both `artan.desktop` and `artan.shell` reject direct `kill` / `SYS_KILL_TASK` (`SYSCALL_ERR_PROTECTED` + warning toast + System Monitor protection modal).
- If either Ring 3 shell crashes, the kernel, all open windows, and the sibling shell keep running uninterrupted while its **Shell Watchdog** auto-restarts it within ~150 ms (rate-limited to 5 restarts / 10 s).
- Management: **System Monitor -> Services** (`Start / Stop / Restart`), `service <list|start|stop|restart> artan.desktop|artan.shell`, and `shell [desktop|panel] <status|start|stop|restart|crash-test>`.
