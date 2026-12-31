# Artan OS Developer SDK Guide (`sdk/libartan` & `sdk/libartan-ui`)

Build standalone Ring 3 Artan OS GUI applications in pure `#![no_std]` + `alloc` Rust with zero external crates.

---

## 1. Core SDK (`sdk/libartan`)

- **Entry & Runtime:** `libartan::entry_point!(main_fn)` wires:
  - ELF64 `_start` receiving command-line `args: &str`,
  - Coalescing `#[global_allocator]` backed by `SYS_BRK` (`Vec`, `String`, `Box`, `format!`),
  - Automatic `#[panic_handler]` reporting panics via `SYS_REPORT_CRASH` before exiting cleanly.
- **App Data & Settings Persistence:** `libartan::settings::AppSettings::load("com.example.myapp")` persists `key=value` pairs to `/Data/Apps/{app.id}/settings.cfg` (`app_data_dir` / `ensure_app_data_dir` expose `/Data/Apps/{app.id}/` for custom app data/state files).
- **Per-App Persistent Logging:** `libartan::logger::AppLogger::new("com.example.myapp")` (`log_info`, `log_warn`, `log_error`) writes timestamped entries to `/Data/Logs/{app.id}/log.txt` (automatically invoked by `ArtanApp::run` on start/close; system crash dumps live in `/Data/Logs/System/crash*`).
- **Localization (`.artloc`):** `libartan::locale` gives apps seamless access to Artan OS system keys (`/System/Languages/*.artloc`), bundled per-app `locales/*.artloc` files inside `.artapp`, external `/Data/Apps/{app.id}/locales/*.artloc` overrides, and inline custom keys (`LocaleCatalog::for_current_app`, `tr_sys`, `tr_sys_fmt`, `set_for`, `load_artloc_file`).
- **Syscalls (58 defined syscalls):**
  - Process & Console: `getpid`, `uptime_ms`, `sleep_ms`, `yield_now`, `print!`, `println!`, `report_crash`, `exit`, `exec_path`
  - Storage, Large-File I/O, Async File Ops & Time: `read_file`, `read_file_vec`, `write_file`, `list_dir`, `create_dir`, `remove`, `sync`, `datetime`, and `SYS_FS_OP (55)` (`STAT`, `RENAME`, `READ_RANGE`, `WRITE_CHUNK`, plus async `JOB_SUBMIT`, `JOB_STATUS`, `JOB_CTL`)
  - Memory & SHM: `brk`, `shm_create`, `shm_map`, `shm_unmap`
  - Localization: `get_locale`, `translate_system`, `list_locales_raw`
  - Window IPC, CSD, Clipboard, DnD & Shell: `win_create`, `win_present`, `win_present_rect` (`SYS_WIN_PRESENT_RECT = 58` partial dirty-rect SHM commit), `win_poll_event`, `win_set_title`, `win_close`, `SYS_WIN_CTL (48)`, `get_theme`, `get_glyph`, `clipboard` (including `FILE_CUT`), `dnd`, `SYS_SHELL_OP (52)` (`tray_register`, `hit_test_window`), `SYS_DIALOG (53)` (incl. `dialog_kind::PROPERTIES = 7` via `ArtanWindow::propertiesDialog`), `SYS_INPUT_POLL (54)`
  - Media, Audio Mixer, Camera & Location: `SYS_CAPTURE_CTL (45)`, `SYS_VIDEO_OP (46)`, `SYS_AUDIO_OP (47)` (playback including MP3/Vorbis, real per-app mixer **Pause/Resume/Stop/State** via `audio_op::{STOP, SET_PAUSE, PLAY_STATE}` / `libartan::{audio_stop, audio_set_paused, audio_play_state}`, 8-channel per-app mixer `GET_MIXER`/`SET_APP_VOL`, `SET_OUTPUT`, `SET_MIC`, `MIC_START`/`MIC_STOP`/`MIC_SAVE_WAV`, `GET_ENDPOINTS`), `SYS_IMAGE_OP (49)`, `SYS_CAMERA_OP (56)` (`STATUS`, `OPEN`, `CLOSE`, `GRAB_FRAME`, `CAPTURE_PHOTO`, `START_VIDEO`, `STOP_VIDEO`, `SET_CONFIG` — requires `AppCapabilities::CAMERA`), and **`SYS_LOCATION_OP (57)`** (`location_op::{GET_FIX, STATUS, SET_CONFIG, SET_APP_PERM, LIST_APP_PERMS}`, `libartan::{location_get_fix, location_status}`)
  - Packaging & System: `install_app`, `get_sysinfo`, `list_tasks` (7 columns including per-PID `mem_kib`), `kill_task`, `query_hw`, `spawn_app`, `sys_config`, `exec_shell`, `poll_console`, `SYS_DRV_OP (51)`

---

## 2. GUI Toolkit (`sdk/libartan-ui`)

Implement `libartan_ui::AppHandler` (standardized camelCase lifecycle & input callbacks matching Artan OS Desktop conventions) and launch via `ArtanApp::run`. Text rendering automatically syncs with Artan OS's active system TrueType (`.ttf`) font via `SYS_GET_GLYPH` + live `onFontChanged` notifications:

```rust
#![no_std]
#![no_main]
extern crate alloc;

use libartan_ui::{
    draw_button, draw_card, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, PointerEvent, Rect, Theme, UiState, WindowConfig,
};

libartan::entry_point!(run);

struct HelloWin { ui: UiState, count: u32 }

impl HelloWin {
    fn handle_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut dirty = false;
        if self.ui.interact(1, Rect::new(24, 60, 140, 32), ev) {
            self.count += 1;
            dirty = true;
        }
        self.ui.finish(ev) || dirty
    }
}

impl AppHandler for HelloWin {
    fn onMouseMove(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(PointerEvent::Move { x, y })
    }
    fn onMouseDown(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(PointerEvent::Down { x, y, button })
    }
    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(PointerEvent::Up { x, y, button })
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT); // Artan frosted glass pass-through
        draw_card(canvas, theme, Rect::new(12, 12, canvas.width() - 24, canvas.height() - 24), 10);
        draw_button(canvas, theme, &self.ui, 1, Rect::new(24, 60, 140, 32), "Click Me", ButtonVariant::Primary, 1);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "com.example.hello",
            title: "Hello Artan",
            width: 320, height: 200, min_width: 240, min_height: 160,
        },
        HelloWin { ui: UiState::new(), count: 0 },
    )
}
```

### Lifecycle & Event Callbacks (`AppHandler`)

`onCreate`, `onStart`, `onResume`, `onPause`, `onResize`, `onMouseMove`, `onMouseDown`, `onMouseUp`, `onMouseScroll`, `onKey`, `onThemeChanged`, `onFontChanged`, `onLanguageChanged`, `onDialogResult`, `onDrop`, `onShellCommand`, `onFullscreenChanged`, `onOpenArgs` (single-instance live argument delivery), `onCloseRequest` (unsaved-change close guard for `win_flags::CONFIRM_CLOSE` / `ArtanApp::run_csd_confirm_close` / `ArtanWindow::signalCloseRequest`), `onTick`, `onRender`, `onSaveState`, `onClose`.

### Unified Cross-Ring Artan UI Framework (`artan-ui/`)

All visual Artan UI components, theming, integer animation, and vector icons live in a single `#![no_std]` + `alloc` source-of-truth crate (**`artan-ui`**) shared by both **Ring 0 kernel shell features** (`kernel/src/ui/bridge.rs` → `KernelPainter`) and **Ring 3 applications** (`sdk/libartan-ui` → `Canvas: UiPainter`), with one dedicated file per component:

- Core modules (`artan-ui/src/`): `color.rs` (`ThemeMode`, `Theme`, `Color`, `Rect`), `animation.rs` (`Easing`, `ScalarTween`, `RectTween`, `HoverTransition`), `icons.rs` (**105 semantic `IconId`s**, `draw_icon`, theme-adaptive outline **`draw_outline_icon`**, incl. `Rename`), `painter.rs` (`UiPainter`), `runtime.rs` (`UiRuntime`: `clipboard_*`, `shift_held`, `ctrl_held`), `state.rs` (`UiContext`, `UiState`, `MouseInput`, `PointerEvent`, `WidgetEvent`), `keys.rs`
- Component kit (**39 modules** in `artan-ui/src/kit/`): `breadcrumb.rs`, `button.rs` (`44px`), `card.rs`, `checkbox.rs` (`44px`), `colorpicker.rs`, `contextmenu.rs` (`38px` outline SVG icons, cascading submenus, keyboard navigation, disabled states, frosted blur), `dialog.rs`, `gridview.rs`, `imageview.rs`, `label.rs`, `layout.rs`, `listview.rs` (`44px` rows), `modal.rs`, `number_input.rs` (frosted `<input type="number">` stepper), `option_list.rs`, `option_row.rs`, `osd.rs` (Layer 5 `Fn+` HUD), `progressbar.rs`, `radio.rs` (`44px`), `scrollview.rs`, `segmented.rs` (Ring 3 `UiState` & Ring 0 `UiContext`), `selectbox.rs` (scrollable + keyboard + frosted blur), `sidebar.rs` (`Card` & `Docked` SVG-style outline icons), `slider.rs`, `snapflyout.rs`, `spinner.rs`, `splitpane.rs`, `stackedbar.rs`, `subpage.rs`, `tabbar.rs` (`44px`), `tableview.rs`, `tabstrip.rs` (scrollable CSD tab strip), `textbox.rs` (64-level coalesced Undo, `word_wrap`, `Ctrl+Left/Right`, `find_prev`, `case_sensitive`), `textinput.rs`, `textview.rs`, `tile.rs`, `toast.rs`, `toggle.rs` (`44px`), `tooltip.rs`
- `sdk/libartan/src/ctx_menu.rs` & `libartan::capture_set_config`: Application context-menu extension registry (registering cascading submenu actions into Desktop & File Manager right-click menus) and Screen Capture format/save-folder configuration (`capture_cmd::SET_CONFIG`)
- `sdk/libartan-ui/src/canvas.rs`: `Canvas::new_with_blur` (used automatically by `ArtanWindow::canvas()`), real 2-pass premultiplied integer backdrop blur (`blur_rounded_rect`), true Porter-Duff `SRC_OVER` alpha blending, and 3-shell soft drop shadows for Ring 3 context menus & dropdowns synced to `launcher_blur` / `launcher_alpha`
- `sdk/libartan-ui/src/chrome.rs` & `app.rs`: Ring 3 Client-Side Decorations (`ArtanApp::run_csd`, `ArtanApp::run_csd_confirm_close`, `ArtanWindow::signalCloseRequest`, `ArtanWindow::present_rect(x, y, w, h)` for dirty-rectangle SHM commits, `CsdState`, `DragRegionState`, `CSD_HEADER_H`, CSD SnapFlyout support), live Ring 0 → Ring 3 keyboard modifier state (`libartan_ui::{modifiers_mask, shift_held, ctrl_held, alt_held}`), and native modal dialog helpers (`openFileDialog`, `saveFileDialog`, `confirmDialog`, `messageDialog`, `inputDialog`, `passwordDialog`, `adminAuthDialog`, `colorPickerDialog`, **`propertiesDialog`**)

> **Note:** Keep `canvas.clear(Color::TRANSPARENT)` without filling an opaque background rectangle so the kernel compositor's live blurred frosted glass (`window_blur` & `window_alpha`) shines naturally through your application window.

---

## 3. Localization with `.artloc` (`libartan::locale`)

Artan OS stores all system and application translations in UTF-8 **`.artloc`** catalogs (`shared/src/artloc.rs`).

### Using Shared System Keys Directly
```rust
use libartan::locale::{tr_sys, tr_sys_fmt};

let ok = tr_sys("common.ok", "OK");
let cancel = tr_sys("common.cancel", "Cancel");
let path_lbl = tr_sys_fmt("dialog.path", "Path: {path}", &[("path", "/Artan/Users")]);
```

### Custom App `.artloc` Files + Custom Code Keys + Live Switching
Place `locales/en-US.artloc` and `locales/tr-TR.artloc` inside your app folder (`build-app.ps1` and `artapp-pack --locales locales` automatically embed them into `section_kind::LOCALES`):

```ini
# apps/my_app/locales/tr-TR.artloc
@format=artloc/1
@locale=tr-TR
@name=Türkçe
@fallback=en-US

[myapp]
title=Benim Uygulamam
greeting=Merhaba {user}!
```

```rust
use libartan::locale::LocaleCatalog;

let mut loc = LocaleCatalog::for_current_app("com.example.myapp");
// Optional custom keys declared directly in Rust code:
loc.set_for("en-US", "myapp.hint", "Press Enter");
loc.set_for("tr-TR", "myapp.hint", "Enter tuşuna basın");

// Automatically searches: app custom keys -> app `.artloc` -> system `/System/Languages/*.artloc` -> fallback!
let title = loc.tr("myapp.title", "My App");
let ok    = loc.tr("common.ok", "OK"); // Reuses Artan OS system translation!
let hi    = loc.tr_fmt("myapp.greeting", "Hello {user}!", &[("user", "Onur")]);
```

Implement `onLanguageChanged` in `AppHandler` so your window re-translates live when the user changes OS language in Settings or `lang set <code>`:
```rust
fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
    self.loc.reload();
    win.setTitle(&self.loc.tr("myapp.title", "My App"));
}
```

---

## 4. Standard Artan MVC Architecture & Project Scaffolding

All Artan OS applications follow the standard MVC structure (`src/{main,app,id}.rs`, `src/{data,models,controllers,layouts,views}/`, root `assets/` and `locales/`):
- **Unified Element IDs & `ViewTree`:** Declare IDs with `artan_ids!` and look up elements via either `tree.getById(id::VIEW_ID)` or `tree.getById("view_id")`, with automatic `Tab`/`Shift+Tab` focus traversal (`focusNext`/`focusPrev`), z-ordered `hitTest`, and `tooltipAt`.
- **Navigation & Reusable Layouts (`sdk/libartan-ui/src/mvc.rs`):** `AppRouter<R>` plus `CsdToolbarLayout`, `TabWorkspaceLayout`, `SidebarDetailLayout`, and `SplitWorkspaceLayout`.
- **Instant Scaffolding:**
  ```bash
  python scripts/new-app.py my_app --layout csd --title "My App" --id "com.example.my_app"
  ```
  Supported presets: `csd`, `tabs`, `sidebar`, `split`, and `cli`. See [`MVC-ARCHITECTURE.md`](MVC-ARCHITECTURE.md) for the complete reference.

---

## 5. Building & Packaging (Runnable & Optional Setup Installer)

```powershell
# Standard runnable .artapp package
.\scripts\build-app.ps1 apps\my_app -Release
# Or cross-platform Python 3:
python scripts/build-app.py apps/my_app --release

# Optional Windows setup.exe-style self-extracting installer (`my_app-setup.artapp`)
.\scripts\build-app.ps1 apps\my_app -Release -Installer
```
Copy `my_app.artapp` into `/Artan/Apps/` for immediate discovery, or double-click `my_app-setup.artapp` inside Artan OS File Manager to launch the graphical **Artan App Installer** wizard!
