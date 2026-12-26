# Hybrid Desktop Shell Architecture (`desktop.artapp` & `shell.artapp`)

This document describes Artan OS's **Ring 0 Compositor + Dual Isolated Ring 3 System Shells** (*Hybrid Model*), the Layer-Shell ABI (`SYS_SHELL_OP = 52`), the `ShellRegion` real frosted-glass blur contract, status capsule device/privacy indicators, Layer 5 `Fn+` OSD, `[SVC]` protection, and dual **Shell Watchdog** crash recovery.

## 1. Layer Separation (Hybrid Model)

- **Ring 0 Core (Performance & Security Boundary):**
  - `compositor.rs` & `effects.rs`: Real-time frosted-glass backdrop blur, soft drop shadows, `scene_cache` O(1) cursor fast-path, and subrect-clipped `ARGB32` blitting.
  - `window.rs`, `snap_flyout.rs`, `task_switcher.rs`, `context_menu.rs`, `dialog.rs`: SHM window lifecycle, 8-way resize, virtual workspaces (`1–4`), **Snap Layouts Flyout** for both decorated and **CSD (`HIDE_TITLEBAR`)** windows, `40px` outline SVG context menus, and `Alt+Tab`.
  - **Layer 5 System OSD & Tooltips (`osd.rs`, `tooltip.rs`):** Frosted-glass **Volume / Mute / Brightness OSD** triggered by `Fn+` / media hotkeys, plus delayed hover tooltips on window controls.
  - `boot_splash.rs` & `lock_screen.rs`: Trusted boot, recovery, and full-screen Lock/Sign-In surface.
- **Ring 3 Shell 1 — Desktop Workspace (`/System/Apps/desktop.artapp`, `artan.desktop`, Layer 1):**
  - `LAYER_BACKGROUND` transparent `ARGB32` surface implementing `.artcut` + `/Desktop` O(1) sync, rubber-band **Marquee** selection, multi-icon group dragging, **`F2` inline icon rename**, and `Ctrl+C` / `Ctrl+X` (`FILE_CUT`) / `Ctrl+V` / `Ctrl+A` / `Delete` shortcuts.
  - **Cross-App & Folder-Drop Drag-and-Drop (DnD):** Bidirectional file drag between Desktop and File Manager, dropping items directly into folders, and dragging apps from the Launcher onto the Desktop to create `.artcut` shortcuts.
  - **Desktop Context Menu:** `New Folder`, `New Text File` | `Paste` | `Icon Size`, `Appearance`, `Panel (Top / Bottom / Dual)` | `Open in Terminal`.
- **Ring 3 Shell 2 — Panel, Dock, Launcher & Popups (`/System/Apps/shell.artapp`, `artan.shell`, Layers 3–4):**
  - **Top/Bottom/Dual Panel & Status Capsule:** Dynamic **Audio / Headphones / Speaker / Muted** icon, **Microphone** active indicator, **Camera** live privacy dot, Wi-Fi signal strength, Battery/charging glyphs, system tray, and delayed hover **Tooltips** across controls (excluding Dock hover previews).
  - **Floating Dockbar:** Horizontal drag-reorder, unified icon grouping for multiple windows of the same app with side-by-side live hover previews, workspace capsule, and icon-only or titled icon modes.
  - **2-Mode App Launcher & Spotlight:** Panel and full-screen modes (clicking empty background dismisses), alphabetic **A-Z List** with `A --`, `B --` section headers, and pure-integer **Spotlight** search (`256*4` + VFS file search).
  - **Customizable Quick Settings (10 Tiles + Submenus):** Configurable 1/2/3-column and full-height layouts; Wi-Fi, Bluetooth, Display, Power, and the **Audio & Mixer** submenu (`SYS|` state lines + `MX|` 8-channel per-app mixer sliders, Headphones/Speakers output routing, and Microphone gain/mute).
  - **Calendar & Notification Center:** Live Toast banners, Do Not Disturb (*DND*), and zero-waste frosted backdrop blur via `SYS_SHELL_OP (SET_REGIONS)` strictly covering active `ShellRegion` rectangles.

## 2. Layer-Shell Protocol (`SYS_SHELL_OP = 52`)

- **Capability Gate:** Only official `/System/Apps/desktop.artapp` and `/System/Apps/shell.artapp` packages holding `AppCapabilities::SYSTEM_SHELL` may attach Layer-Shell surfaces or invoke `SYS_SHELL_OP (52)`.
- **Operations (`shell_op`):** `GET_WORK_AREA`, `GET_ACTIVE_USER`, `OPEN_PATH`, `OPEN_DESKTOP_MENU`, `REGISTER_DESKTOP`, `GET_DESKTOP_GEN`, `LIST_INSTALLED_APPS`, `TRIGGER_ACTION`, `LIST_WINDOWS`, `CONTROL_WINDOW`, `GET_SHELL_STATE` (including `SYS|` + `MX|` mixer rows), `SET_REGIONS`, `SHELL_MUTATE`, `SEARCH_FILES`, `REGISTER_SHELL`, `TRAY_REGISTER`, `HIT_TEST_WINDOW`.
- **Events:** `win_event::WORK_AREA_CHANGED (15)` and `win_event::SHELL_CMD (16)` (`TOGGLE_START_MENU`, `TOGGLE_CALENDAR`, `TOGGLE_QUICK_SETTINGS`, `TOGGLE_NOTIFICATIONS`, `DISMISS_OVERLAYS`, `STATE_CHANGED`, `SIMULATE_CRASH`).

## 3. Service Protection (`[SVC]`), Dual Watchdog & CLI

- Both `artan.desktop` and `artan.shell` reject direct `kill` / `SYS_KILL_TASK` (`SYSCALL_ERR_PROTECTED` + warning toast + System Monitor protection modal).
- If either Ring 3 shell crashes, the kernel, all open windows, and the sibling shell keep running uninterrupted while its **Shell Watchdog** auto-restarts it within ~150 ms (rate-limited to 5 restarts / 10 s). Explicitly stopping a shell service does not fall back to the retired legacy kernel panel.
- Management: **System Monitor -> Services** (`Start / Stop / Restart`), `service <list|start|stop|restart> artan.desktop|artan.shell`, and `shell [desktop|panel] <status|start|stop|restart|crash-test>`.
