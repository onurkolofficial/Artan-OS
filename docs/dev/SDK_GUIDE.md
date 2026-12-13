# Artan OS Developer SDK Guide (`sdk/libartan` & `sdk/libartan-ui`)

Build standalone Ring 3 Artan OS GUI applications in pure `#![no_std]` + `alloc` Rust with zero external crates.

---

## 1. Core SDK (`sdk/libartan`)

- **Entry & Runtime:** `libartan::entry_point!(main_fn)` wires:
  - ELF64 `_start` receiving command-line `args: &str`,
  - Coalescing `#[global_allocator]` backed by `SYS_BRK` (`Vec`, `String`, `Box`, `format!`),
  - Automatic `#[panic_handler]` reporting panics via `SYS_REPORT_CRASH` before exiting cleanly.
- **Settings Persistence:** `libartan::settings::AppSettings::load("com.example.myapp")` saves `key=value` pairs to `/Data/Artan/apps/<app_id>.cfg`.
- **Syscalls:**
  - Process & Console: `getpid`, `uptime_ms`, `sleep_ms`, `yield_now`, `print!`, `println!`, `report_crash`, `exit`
  - Storage & Time: `read_file`, `read_file_vec`, `write_file`, `list_dir`, `create_dir`, `remove`, `sync`, `datetime`
  - Memory & SHM: `brk`, `shm_create`, `shm_map`, `shm_unmap`
  - Window IPC, Fonts & Packaging: `win_create`, `win_present`, `win_poll_event`, `win_set_title`, `win_close`, `get_theme`, `get_glyph`, `install_app`, `get_sysinfo`, `list_tasks`, `kill_task`, `query_hw`, `spawn_app`, `sys_config`, `exec_shell`, `poll_console`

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
        canvas.clear(Color::TRANSPARENT); // Artan 1.0 frosted glass pass-through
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

`onCreate`, `onStart`, `onResume`, `onPause`, `onResize`, `onMouseMove`, `onMouseDown`, `onMouseUp`, `onMouseScroll`, `onKey`, `onThemeChanged`, `onFontChanged`, `onTick`, `onRender`, `onSaveState`, `onClose`.

---

## 3. Building & Packaging (Runnable & Optional Setup Installer)

```powershell
# Standard runnable .artapp package
.\scripts\build-app.ps1 apps\my_app -Release

# Optional Windows setup.exe-style self-extracting installer (`my_app-setup.artapp`)
.\scripts\build-app.ps1 apps\my_app -Release -Installer
```
Copy `my_app.artapp` into `/Artan/Apps/` for immediate discovery, or double-click `my_app-setup.artapp` inside Artan OS File Manager to launch the graphical **Artan App Installer** wizard!
