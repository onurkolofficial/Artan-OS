# Artan UI Desktop Architecture: Panels, Windows & Application Lifecycle

Ahead of Phase 7C (**Start Menu & Wallpaper Manager**) and Phase 7E (**Artan UI Widget Toolkit**), the `kernel/src/ui/` subsystem has been refactored into clean modular components establishing a 3-mode panel manager, a dynamic 8-way resizable window manager, and a formal application lifecycle (`DesktopApp`).

## 1. Modular `kernel/src/ui/` Layout

| File | Responsibility |
| :--- | :--- |
| `kernel/src/ui/mod.rs` | Interrupt-driven (`sti; hlt`) UI loop, fast `O(1)` cursor sprite restoration (`scene_cache`), and scanline diff blitter (`present_diff`). |
| `kernel/src/ui/theme.rs` | `Rect` geometry helpers and `/System/ui/Themes/artan-ui.cfg` palette loader (`ArtanTheme`). |
| `kernel/src/ui/lifecycle.rs` | Formal `DesktopApp` trait (`onCreate`, `onStart`, `onResume`, `onPause`, `onSaveState`, `onClose`), `AppState`, and `AppContext`. |
| `kernel/src/ui/panel.rs` | 3-mode `PanelManager`, usable `WorkArea` computation, quick-launch controls, dynamic taskbar pills, and RTC clock badge. |
| `kernel/src/ui/dock_preview.rs` | Animated frosted-glass live thumbnail hover preview card (`Layer 4`) triggered after `250 ms` dwell over any dockbar/taskbar window pill. |
| `kernel/src/ui/task_switcher.rs` | Centered frosted-glass `Alt+Tab` / `Alt+Shift+Tab` MRU live-preview task switcher (`Layer 5`) with arrow-key, Alt-release commit, and mouse card selection. |
| `kernel/src/ui/surface.rs` | Interactive `DesktopSurface` (`Layer 1`), explicit `FocusTarget` model, pointer capture, and `WorkArea` shortcut grid foundation. |
| `kernel/src/ui/window.rs` | Dynamic `Vec<Window>` manager, explicit `active_focus`, `z_order` stacking, 3 title-bar controls (`—`, `□`, `×`), and 8-way edge/corner resizing. |
| `kernel/src/ui/apps/terminal.rs` | Non-blocking Ring 3 process-tracking `Artan Terminal` application. |
| `kernel/src/ui/apps/filemanager.rs` | Responsive `File Manager` persisting its last directory in `/Data/Artan/filemanager.state`. |
| `kernel/src/ui/apps/monitor.rs` | Resize-aware live `System Monitor` dashboard. |
| `kernel/src/ui/desktop.rs` | Top-level desktop coordinator (`ArtanDesktop`) uniting theme, `PanelManager`, and `WindowManager`. |

---

## 2. Three-Mode Panel Layout (`PanelManager`)

Users can switch the desktop panel layout live at runtime either by clicking the `[P:Ust]` / `[P:Alt]` / `[P:Ust+Alt]` tray badge or running the `panel` shell command. The chosen mode persists across cold reboots in `/Data/System/desktop.cfg`.

1. **Top Only (`PanelMode::TopOnly` — `panel top`):**
   - Single `34 px` frosted-glass bar along the top edge (`WorkArea = [0, 34, W, H - 34]`) containing the brand pill, quick launchers (`+T`, `+D`, `+S`), open window pills, telemetry, mode badge, and RTC clock.
2. **Bottom Only (`PanelMode::BottomOnly` — `panel bottom`):**
   - Single `38 px` frosted-glass taskbar along the bottom edge (`WorkArea = [0, 0, W, H - 38]`), allowing windows to extend all the way to `y = 0`.
3. **Top and Bottom (`PanelMode::TopAndBottom` — `panel both`):**
   - **Top Status Bar (`30 px`):** `ARTAN OS` pill, active foreground window title + lifecycle badge (e.g. `Artan Terminal [onResume]`), telemetry, mode badge, and RTC clock.
   - **Bottom Taskbar (`38 px`):** Full-label quick-launch buttons (`+Terminal`, `+Dosyalar`, `+Sistem`) alongside spacious open-window pills (`WorkArea = [0, 30, W, H - 68]`).

Switching panel modes or toggling **Floating Panels** (`panel_floating=true|false` — `12 px` side margins, `8 px` top/bottom margins, `10 px` rounded glass corners, and ambient shadow; toggleable live via **Wallpaper & Appearance** or `panel float [on|off]`) triggers `WindowManager::on_work_area_changed`, automatically reflowing maximized and floating windows to fit cleanly inside the updated `WorkArea`.

---

## 3. Dynamic Window Manager & 8-Way Resizing (`WindowManager`)

Fixed window arrays have been replaced by dynamic `Vec<Window>` storage indexed by unique `WindowId` handles and stacked via `z_order: Vec<WindowId>`:

- **3 Title-Bar Controls:**
  - **`—` (Minimize):** Transitions the window to `WindowState::Minimized`, invokes `onPause`, keeps its pill in the taskbar, and focuses the next visible window (`onResume`).
  - **`□` (Maximize / Restore):** Toggles between `WorkArea` bounds and floating `saved_rect` (`onResize`). Title-bar double-click and pull-down unmaximize are also supported.
  - **`×` (Close):** Executes `onSaveState -> onPause -> onClose`, removes the window from `WindowManager`, and frees its heap memory.
- **8-Way Edge & Corner Resizing (`ResizeEdge`):**
  - Normal windows can be resized interactively from all 4 edges (`N`, `S`, `E`, `W`) and all 4 corners (`NW`, `NE`, `SW`, `SE`) while enforcing per-app `(min_w, min_h)` limits.
  - Hovering over resize edges/corners dynamically switches `CursorShape` (`ResizeHorizontal`, `ResizeVertical`, `ResizeDiagNWSE`, `ResizeDiagNESW`) on the fast `O(1)` cursor path.

---

## 4. Formal Application Lifecycle (`DesktopApp`)

Every desktop application implements the `DesktopApp` lifecycle contract in `kernel/src/ui/lifecycle.rs`:

```text
spawn_window() ──► onCreate ──► onResize ──► onStart ──► onResume (Focused / Active)
                                                ▲            │
                                   (Unminimize) │            ▼ (Focus Lost / Minimize)
                                                └─────── onPause
                                                             │
                                                   [×] Close ▼
                                                       onSaveState (/Data/Artan/*)
                                                             │
                                                             ▼
                                                          onClose ──► Drop & Free
```

- **`onCreate(&mut self, ctx)`:** Invoked once on instantiation (e.g., `FileManagerApp` restores its last visited path from `/Data/Artan/filemanager.state`).
- **`onStart(&mut self, ctx)`:** Invoked when entering the visible workspace (initial launch or unminimize).
- **`onResume(&mut self, ctx)`:** Invoked when gaining foreground keyboard/mouse focus.
- **`onPause(&mut self, ctx)`:** Invoked when losing focus or minimizing to the taskbar.
- **`onSaveState(&mut self, ctx)`:** Invoked prior to closing or during `sync` to persist state under `/Data/Artan/*`.
- **`onClose(&mut self, ctx) -> bool`:** Final cleanup hook returning `true` to confirm destruction.
- **Event & Layout Hooks:** `onResize`, `onKey`, `onMouse`, `onTick`, and `onRender`.

## 5. Desktop Workspace Surface (`DesktopSurface`) & Focus Model (`FocusTarget`)

Composition and input dispatch follow a strict 4-layer stack:
`Layer 0: Wallpaper` ──► `Layer 1: DesktopSurface` ──► `Layer 2: WindowManager` ──► `Layer 3: PanelManager`.

- **Explicit Focus Semantics (`FocusTarget::Desktop` vs `FocusTarget::Window(WindowId)`):**
  - Stacking order (`z_order`) and input focus (`WindowManager::active_focus`) are decoupled, matching Windows desktop behavior.
  - Clicking empty workspace space outside panels and windows transitions focus to `FocusTarget::Desktop` (`DesktopSurface::onFocus`) and invokes `WindowManager::unfocus_all()`, firing **`onPause`** on the previously active window.
  - All open windows visually transition to inactive slate title bars/borders and unselected taskbar pills (`Masaustu [Odakli]` in the top status bar), and keystrokes are routed to `DesktopSurface::onKey` so input never leaks into background terminals (`Tab` or clicking a window/taskbar pill restores window focus via `onResume`).
  - Minimizing or closing an unfocused background window preserves the current focus target; closing or minimizing the last visible window automatically returns focus to `FocusTarget::Desktop`.
- **Extensible Foundation for Post-7C Shortcuts & Marquee Selection (`surface.rs`):**
  - Left-button drags originating on empty desktop space retain pointer capture (`is_pointer_captured`) until mouse-up so future **marquee selection** boxes never accidentally trigger windows mid-drag.
  - `WorkArea`-aware `86x90` shortcut cell metrics (`grid_dimensions`, `cell_rect`, `cell_at`) are ready for desktop shortcut icons in subsequent phases.

## 6. New Shell Commands

- `panel [top | bottom | both]`: Displays or live-switches the active panel mode and persists it to `/Data/System/desktop.cfg`.
- `open <terminal | filemanager | monitor | settings>`: Spawns a new dynamic window instance for the specified built-in app.
- `wm` (or `windows`): Prints all open windows with their `WindowId`, geometry, `WindowState`, `AppState`, and active `focus=Desktop` / `focus=Window#N` state.
