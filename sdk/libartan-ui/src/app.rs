//! # Ring 3 Artan Application & Window Lifecycle (`sdk/libartan-ui/src/app.rs`)
//!
//! Encapsulates SHM surface management, dynamic resizing, live Light/Dark theme,
//! TrueType font, and `.artloc` language synchronization, plus the formal Artan
//! camelCase lifecycle contract (`onCreate`, `onStart`, `onResume`, `onPause`,
//! `onResize`, `onMouseMove`, `onMouseDown`, `onMouseUp`, `onMouseScroll`, `onKey`,
//! `onThemeChanged`, `onFontChanged`, `onLanguageChanged`, `onTick`, `onRender`,
//! `onSaveState`, `onClose`).

#![allow(non_snake_case)]

use alloc::string::String;
use core::sync::atomic::{AtomicU8, Ordering};
use artan_ui::{register_runtime, UiCursorHost, UiRuntime};
use libartan::{
    clipboard_get, clipboard_set, cursor_kind, dialog_kind, dialog_open, dialog_take_result,
    dnd_begin, dnd_take_drop, get_theme, input_poll, logger::AppLogger, shm_create, shm_map,
    shm_unmap, sleep_ms, tray_register, tray_unregister, uptime_ms, win_begin_drag, win_close,
    win_create_with_flags, win_event, win_flags, win_minimize, win_open_window_menu,
    win_poll_event, win_present, win_present_rect, win_request_close_wm, win_set_cursor,
    win_set_pointer_lock,
    win_set_title, win_toggle_always_on_top, win_toggle_fullscreen, win_toggle_maximize,
    window_take_open_args, RawInputState,
};

use crate::canvas::{clear_font_cache, Canvas};

pub use artan_ui::Theme;

/// Live modifier key bitmask mirrored from Ring 0 (`bit0=Shift, bit1=Ctrl, bit2=Alt, bit3=Super`).
static MOD_STATE: AtomicU8 = AtomicU8::new(0);

/// Returns the live modifier key bitmask (`bit0=Shift, bit1=Ctrl, bit2=Alt, bit3=Super`).
#[inline]
pub fn modifiers_mask() -> u8 {
    MOD_STATE.load(Ordering::Relaxed)
}

/// Returns `true` if either Shift key was held on the most recent keyboard or mouse event.
#[inline]
pub fn shift_held() -> bool {
    (MOD_STATE.load(Ordering::Relaxed) & 1) != 0
}

/// Returns `true` if either Ctrl key was held on the most recent keyboard or mouse event.
#[inline]
pub fn ctrl_held() -> bool {
    (MOD_STATE.load(Ordering::Relaxed) & 2) != 0
}

/// Returns `true` if Left Alt was held on the most recent keyboard or mouse event.
#[inline]
pub fn alt_held() -> bool {
    (MOD_STATE.load(Ordering::Relaxed) & 4) != 0
}

static RING3_UI_RUNTIME: UiRuntime = UiRuntime {
    measure_text: Canvas::measure_text,
    clipboard_get,
    clipboard_set: |s| {
        let _ = clipboard_set(s);
    },
    uptime_ms,
    shift_held,
    ctrl_held,
};

/// Fetches the active Artan OS Light/Dark theme from the kernel via `SYS_GET_THEME`.
pub fn current_theme() -> Theme {
    if let Some(info) = get_theme() {
        Theme::from_shared(info)
    } else {
        Theme::dark_default()
    }
}

/// Configuration passed when opening an [`ArtanWindow`].
pub struct WindowConfig<'a> {
    pub app_id: &'a str,
    pub title: &'a str,
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
}

/// Managed Ring 3 GUI window backed by double-buffered shared-memory pixel surfaces.
pub struct ArtanWindow {
    handle: u64,
    shm_ids: [u64; 2],
    shm_ptrs: [*mut u32; 2],
    back_idx: core::cell::Cell<usize>,
    width: u32,
    height: u32,
    flags: u32,
    cur_cursor: u32,
    pub theme: Theme,
    should_close: bool,
    close_pending: bool,
}

impl ArtanWindow {
    pub fn open(cfg: WindowConfig<'_>) -> Option<Self> {
        Self::open_with_flags(cfg, 0)
    }

    pub fn open_with_flags(cfg: WindowConfig<'_>, flags: u32) -> Option<Self> {
        register_runtime(&RING3_UI_RUNTIME);
        let min_h_floor = if (flags
            & (win_flags::BORDERLESS
                | win_flags::HIDE_TITLEBAR
                | win_flags::LAYER_BACKGROUND
                | win_flags::LAYER_PANEL
                | win_flags::LAYER_OVERLAY))
            != 0
        {
            32
        } else {
            120
        };
        let w = cfg.width.clamp(160, 1920);
        let h = cfg.height.clamp(min_h_floor, 1080);
        let byte_len = (w as usize) * (h as usize) * 4;
        let shm0 = shm_create(byte_len)?;
        let ptr0 = shm_map(shm0)? as *mut u32;
        let handle = win_create_with_flags(
            cfg.title,
            cfg.app_id,
            w,
            h,
            cfg.min_width,
            cfg.min_height,
            shm0,
            flags,
        )?;
        // Optional second SHM surface for tear-free atomic double-buffering
        let (shm1, ptr1, back_idx) = match shm_create(byte_len) {
            Some(id1) => match shm_map(id1) {
                Some(p1) => (id1, p1 as *mut u32, 1usize),
                None => {
                    let _ = shm_unmap(id1);
                    (0, core::ptr::null_mut(), 0usize)
                }
            },
            None => (0, core::ptr::null_mut(), 0usize),
        };
        Some(Self {
            handle,
            shm_ids: [shm0, shm1],
            shm_ptrs: [ptr0, ptr1],
            back_idx: core::cell::Cell::new(back_idx),
            width: w,
            height: h,
            flags,
            cur_cursor: cursor_kind::ARROW,
            theme: current_theme(),
            should_close: false,
            close_pending: false,
        })
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.width as i32
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.height as i32
    }

    /// Returns `true` if this window uses Client-Side Decorations (`win_flags::HIDE_TITLEBAR`).
    #[inline]
    pub fn isCsd(&self) -> bool {
        (self.flags & win_flags::HIDE_TITLEBAR) != 0
    }

    pub fn setTitle(&self, title: &str) {
        let _ = win_set_title(self.handle, title);
    }

    /// Initiates native compositor window dragging from any CSD header or designated empty area (`Phase 19A`).
    pub fn beginWindowDrag(&self) -> bool {
        win_begin_drag(self.handle)
    }

    /// Minimizes the window to the Dockbar (`Phase 19A`).
    pub fn minimize(&self) -> bool {
        win_minimize(self.handle)
    }

    /// Toggles between Normal and Maximized window states (`Phase 19A`).
    pub fn toggleMaximize(&self) -> bool {
        win_toggle_maximize(self.handle)
    }

    /// Toggles Always-on-Top pinning (`Phase 19A`).
    pub fn toggleAlwaysOnTop(&self) -> bool {
        win_toggle_always_on_top(self.handle)
    }

    /// Opens the native Window Actions context menu at the current cursor position (`Phase 19A`).
    pub fn openWindowMenu(&self) -> bool {
        win_open_window_menu(self.handle)
    }

    #[inline]
    pub fn handle(&self) -> u64 {
        self.handle
    }

    /// Toggles edge-to-edge F11 Fullscreen mode.
    pub fn toggleFullscreen(&self) -> bool {
        win_toggle_fullscreen(self.handle)
    }

    /// Enables or disables focus-scoped relative Pointer Lock for games.
    pub fn setPointerLock(&self, locked: bool) -> bool {
        win_set_pointer_lock(self.handle, locked)
    }

    /// Registers or updates an application System Tray icon beside Quick Settings.
    pub fn registerTrayIcon(&self, icon: &str, tooltip: &str) -> bool {
        tray_register(self.handle, icon, tooltip)
    }

    /// Removes this window's System Tray icon.
    pub fn unregisterTrayIcon(&self) -> bool {
        tray_unregister(self.handle)
    }

    /// Opens a native `Layer 5` File Open dialog.
    pub fn openFileDialog(&self, tag: u32, title: &str, initial_dir: &str) -> bool {
        dialog_open(self.handle, dialog_kind::FILE_OPEN, 0, tag, 0, title, initial_dir, "")
    }

    /// Opens a native `Layer 5` File Save As dialog.
    pub fn saveFileDialog(&self, tag: u32, title: &str, initial_dir: &str, initial_name: &str) -> bool {
        dialog_open(
            self.handle,
            dialog_kind::FILE_SAVE,
            0,
            tag,
            0,
            title,
            initial_dir,
            initial_name,
        )
    }

    /// Opens a native `Layer 5` Confirmation dialog (`tone`: `0=Info, 1=Warn, 2=Err, 3=Question, 4=Security`).
    pub fn confirmDialog(&self, tag: u32, tone: u32, title: &str, body: &str, ok_label: &str) -> bool {
        dialog_open(self.handle, dialog_kind::CONFIRM, tone, tag, 0, title, body, ok_label)
    }

    /// Opens a native `Layer 5` Message / Error dialog.
    pub fn messageDialog(&self, tag: u32, tone: u32, title: &str, body: &str) -> bool {
        dialog_open(self.handle, dialog_kind::MESSAGE, tone, tag, 0, title, body, "")
    }

    /// Opens a native `Layer 5` Single-Line Text Input dialog (`tone`: `0=Info..4=Security`).
    pub fn inputDialog(
        &self,
        tag: u32,
        tone: u32,
        title: &str,
        prompt: &str,
        initial: &str,
    ) -> bool {
        dialog_open(self.handle, dialog_kind::INPUT, tone, tag, 0, title, prompt, initial)
    }

    /// Opens a native `Layer 5` Masked Password Input dialog (`tone`: `0=Info..4=Security`).
    pub fn passwordDialog(&self, tag: u32, tone: u32, title: &str, prompt: &str) -> bool {
        dialog_open(self.handle, dialog_kind::INPUT, tone, tag, 1, title, prompt, "")
    }

    /// Opens a native `Layer 5` Administrator Authentication (UAC) dialog.
    pub fn adminAuthDialog(&self, tag: u32, title: &str, prompt: &str, app_name: &str) -> bool {
        dialog_open(
            self.handle,
            dialog_kind::ADMIN_AUTH,
            4,
            tag,
            0,
            title,
            prompt,
            app_name,
        )
    }

    /// Opens a native `Layer 5` Color Picker dialog.
    pub fn colorPickerDialog(&self, tag: u32, title: &str, initial_rgb: u32) -> bool {
        dialog_open(
            self.handle,
            dialog_kind::COLOR_PICKER,
            0,
            tag,
            initial_rgb,
            title,
            "",
            "",
        )
    }

    /// Opens a native `Layer 5` File / Shortcut Properties & POSIX Permissions dialog.
    pub fn propertiesDialog(&self, tag: u32, path: &str) -> bool {
        dialog_open(
            self.handle,
            dialog_kind::PROPERTIES,
            0,
            tag,
            0,
            "",
            path,
            "",
        )
    }

    /// Opens a native `Layer 5` "Open With" application & command picker dialog for `path`.
    pub fn openWithDialog(&self, tag: u32, path: &str) -> bool {
        dialog_open(
            self.handle,
            dialog_kind::OPEN_WITH,
            0,
            tag,
            0,
            "",
            path,
            "",
        )
    }

    /// Opens the native `Layer 5` Rich Delete Confirmation dialog with horizontal target chips.
    /// `permanent`: `true` for permanent delete, `false` for Move to Trash.
    pub fn deleteConfirmDialog(
        &self,
        tag: u32,
        permanent: bool,
        title: &str,
        body: &str,
        paths: &[alloc::string::String],
    ) -> bool {
        let joined = paths.join("\n");
        dialog_open(
            self.handle,
            dialog_kind::DELETE_CONFIRM,
            2,
            tag,
            if permanent { 1 } else { 0 },
            title,
            body,
            &joined,
        )
    }

    /// Polls low-latency raw keyboard & relative mouse state (focused window only).
    pub fn pollRawInput(&self) -> Option<RawInputState> {
        input_poll(self.handle)
    }

    /// Updates the dynamic pointer cursor shape (`cursor_kind::ARROW`, `IBEAM`, `HAND`, etc.) with deduplication.
    pub fn setCursor(&mut self, kind: u32) {
        if self.cur_cursor != kind {
            self.cur_cursor = kind;
            let _ = win_set_cursor(self.handle, kind);
        }
    }

    /// Initiates a cross-app drag-and-drop operation (`Phase 17A`) with `payload` and `mime`.
    pub fn beginDrag(&self, payload: &str, mime: u32) -> bool {
        dnd_begin(self.handle, payload, mime)
    }

    /// Requests a soft close that invokes [`AppHandler::onCloseRequest`] before exiting.
    pub fn signalCloseRequest(&mut self) {
        self.close_pending = true;
    }

    pub fn requestClose(&mut self) {
        let _ = win_request_close_wm(self.handle);
        self.should_close = true;
    }

    fn resize_surface(&mut self, new_w: u32, new_h: u32) {
        let w = new_w.clamp(120, 1920);
        let h = new_h.clamp(40, 1080);
        if w == self.width && h == self.height {
            return;
        }
        let byte_len = (w as usize) * (h as usize) * 4;
        if let Some(new_shm0) = shm_create(byte_len) {
            if let Some(new_ptr0) = shm_map(new_shm0) {
                let (new_shm1, new_ptr1, next_back) = match shm_create(byte_len) {
                    Some(id1) => match shm_map(id1) {
                        Some(p1) => (id1, p1 as *mut u32, 1usize),
                        None => {
                            let _ = shm_unmap(id1);
                            (0, core::ptr::null_mut(), 0usize)
                        }
                    },
                    None => (0, core::ptr::null_mut(), 0usize),
                };
                let old_ids = self.shm_ids;
                self.shm_ids = [new_shm0, new_shm1];
                self.shm_ptrs = [new_ptr0 as *mut u32, new_ptr1];
                self.back_idx.set(next_back);
                self.width = w;
                self.height = h;
                let _ = win_present(self.handle, new_shm0, self.width, self.height);
                if old_ids[0] != 0 {
                    let _ = shm_unmap(old_ids[0]);
                }
                if old_ids[1] != 0 {
                    let _ = shm_unmap(old_ids[1]);
                }
            } else {
                let _ = shm_unmap(new_shm0);
            }
        }
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        let idx = if self.shm_ids[1] != 0 {
            self.back_idx.get() & 1
        } else {
            0
        };
        let len = (self.width as usize) * (self.height as usize);
        let slice = unsafe { core::slice::from_raw_parts_mut(self.shm_ptrs[idx], len) };
        Canvas::new_with_blur(
            slice,
            self.width as i32,
            self.height as i32,
            self.theme.launcher_blur,
        )
    }

    pub fn present(&self) {
        let idx = if self.shm_ids[1] != 0 {
            self.back_idx.get() & 1
        } else {
            0
        };
        let _ = win_present(self.handle, self.shm_ids[idx], self.width, self.height);
        if self.shm_ids[1] != 0 {
            self.back_idx.set(idx ^ 1);
        }
    }

    /// Presents only the dirty sub-rectangle `(x, y, w, h)` without flipping double buffers
    /// so incremental partial repaints stay coherent while minimizing SHM bandwidth.
    pub fn present_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        let x0 = x.clamp(0, self.width as i32) as u32;
        let y0 = y.clamp(0, self.height as i32) as u32;
        let x1 = x.saturating_add(w).clamp(0, self.width as i32) as u32;
        let y1 = y.saturating_add(h).clamp(0, self.height as i32) as u32;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let cw = x1 - x0;
        let ch = y1 - y0;
        if x0 == 0 && y0 == 0 && cw == self.width && ch == self.height {
            self.present();
            return;
        }
        let idx = if self.shm_ids[1] != 0 {
            self.back_idx.get() & 1
        } else {
            0
        };
        let _ = win_present_rect(self.handle, self.shm_ids[idx], self.width, self.height, x0, y0, cw, ch);
    }

    pub fn close(self) {
        let _ = win_close(self.handle);
        if self.shm_ids[0] != 0 {
            let _ = shm_unmap(self.shm_ids[0]);
        }
        if self.shm_ids[1] != 0 {
            let _ = shm_unmap(self.shm_ids[1]);
        }
    }
}

impl UiCursorHost for ArtanWindow {
    #[inline]
    fn set_cursor(&mut self, kind: u32) {
        self.setCursor(kind);
    }
}

/// Formal Artan OS camelCase lifecycle & input trait implemented by all standalone Ring 3 GUI apps.
pub trait AppHandler {
    fn onCreate(&mut self, _win: &mut ArtanWindow) {}
    fn onStart(&mut self, _win: &mut ArtanWindow) {}
    fn onResume(&mut self, _win: &mut ArtanWindow) {}
    fn onPause(&mut self, _win: &mut ArtanWindow) {}
    fn onResize(&mut self, _win: &mut ArtanWindow, _width: i32, _height: i32) {}
    fn onMouseMove(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _left_held: bool) -> bool {
        false
    }
    fn onMouseDown(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _button: u8) -> bool {
        false
    }
    fn onMouseUp(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _button: u8) -> bool {
        false
    }
    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _delta_y: i32) -> bool {
        false
    }
    fn onKey(&mut self, _win: &mut ArtanWindow, _ch: char) -> bool {
        false
    }
    fn onDrop(
        &mut self,
        _win: &mut ArtanWindow,
        _x: i32,
        _y: i32,
        _mime: u32,
        _payload: &str,
    ) -> bool {
        false
    }
    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {}
    fn onFontChanged(&mut self, _win: &mut ArtanWindow) {}
    fn onLanguageChanged(&mut self, _win: &mut ArtanWindow) {}
    fn onWorkAreaChanged(
        &mut self,
        _win: &mut ArtanWindow,
        _x: i32,
        _y: i32,
        _width: i32,
        _height: i32,
    ) {
    }
    fn onShellCommand(&mut self, _win: &mut ArtanWindow, _cmd: i32) -> bool {
        false
    }
    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        _tag: u32,
        _accepted: bool,
        _color_rgb: u32,
        _value: &str,
    ) -> bool {
        false
    }
    fn onFullscreenChanged(&mut self, _win: &mut ArtanWindow, _fullscreen: bool) -> bool {
        false
    }
    /// Delivered to an already-open `single_instance` window when re-launched with new CLI arguments.
    fn onOpenArgs(&mut self, _win: &mut ArtanWindow, _args: &str) -> bool {
        false
    }
    fn onTick(&mut self, _win: &mut ArtanWindow, _uptime_ms: u64) -> bool {
        false
    }
    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme);
    /// Invoked before closing when the user clicks the CSD close button or `win_flags::CONFIRM_CLOSE`
    /// intercepts a WM close request (`Alt+F4` / Dockbar Close). Return `false` to cancel closing
    /// (e.g. to show an unsaved-changes confirmation dialog).
    fn onCloseRequest(&mut self, _win: &mut ArtanWindow) -> bool {
        true
    }
    fn onSaveState(&mut self) {}
    fn onClose(&mut self) {}
}

/// Top-level event-loop runner for any [`AppHandler`].
pub struct ArtanApp;

impl ArtanApp {
    pub fn run<H: AppHandler>(cfg: WindowConfig<'_>, handler: H) -> i32 {
        Self::run_with_flags(cfg, 0, handler)
    }

    /// Launches a Client-Side Decorated (`win_flags::HIDE_TITLEBAR`) Artan UI application
    /// where the app draws its own Chrome-style header/tabs and handles free-area dragging.
    pub fn run_csd<H: AppHandler>(cfg: WindowConfig<'_>, handler: H) -> i32 {
        Self::run_with_flags(cfg, win_flags::HIDE_TITLEBAR, handler)
    }

    /// Launches a CSD application that intercepts WM close requests via [`AppHandler::onCloseRequest`].
    pub fn run_csd_confirm_close<H: AppHandler>(cfg: WindowConfig<'_>, handler: H) -> i32 {
        Self::run_with_flags(cfg, win_flags::HIDE_TITLEBAR | win_flags::CONFIRM_CLOSE, handler)
    }

    /// Launches a Hybrid Layer-Shell (`win_flags::LAYER_BACKGROUND`) Ring 3 Desktop Workspace surface.
    pub fn run_layer_background<H: AppHandler>(cfg: WindowConfig<'_>, handler: H) -> i32 {
        Self::run_with_flags(
            cfg,
            win_flags::LAYER_BACKGROUND
                | win_flags::BORDERLESS
                | win_flags::NO_RESIZE
                | win_flags::SKIP_TASKBAR,
            handler,
        )
    }

    /// Launches a Hybrid Layer-Shell (`win_flags::LAYER_PANEL`) Ring 3 Panel/Dock/Launcher surface.
    pub fn run_layer_panel<H: AppHandler>(cfg: WindowConfig<'_>, handler: H) -> i32 {
        Self::run_with_flags(
            cfg,
            win_flags::LAYER_PANEL
                | win_flags::BORDERLESS
                | win_flags::NO_RESIZE
                | win_flags::SKIP_TASKBAR,
            handler,
        )
    }

    pub fn run_with_flags<H: AppHandler>(cfg: WindowConfig<'_>, flags: u32, mut handler: H) -> i32 {
        let app_id = String::from(cfg.app_id);
        let logger = AppLogger::new(&app_id);
        let Some(mut win) = ArtanWindow::open_with_flags(cfg, flags) else {
            logger.error("Failed to open Artan UI window");
            return 1;
        };

        handler.onCreate(&mut win);
        let (init_w, init_h) = (win.width(), win.height());
        handler.onResize(&mut win, init_w, init_h);
        handler.onStart(&mut win);

        {
            let theme = win.theme;
            let mut canvas = win.canvas();
            handler.onRender(&mut canvas, &theme);
        }
        win.present();
        logger.info("Application started");

        let mut last_tick_ms = uptime_ms();

        while !win.should_close {
            let mut dirty = false;

            loop {
                match win_poll_event(win.handle) {
                    Ok(Some(ev)) => match ev.kind {
                        win_event::MOUSE_MOVE => {
                            MOD_STATE.store((ev.d & 0xFF) as u8, Ordering::Relaxed);
                            if handler.onMouseMove(&mut win, ev.a, ev.b, (ev.c & 1) != 0) {
                                dirty = true;
                            }
                        }
                        win_event::MOUSE_DOWN => {
                            MOD_STATE.store((ev.d & 0xFF) as u8, Ordering::Relaxed);
                            let btn = if (ev.c & 1) != 0 { 1 } else if (ev.c & 2) != 0 { 2 } else { 0 };
                            if handler.onMouseDown(&mut win, ev.a, ev.b, btn) {
                                dirty = true;
                            }
                        }
                        win_event::MOUSE_UP => {
                            MOD_STATE.store((ev.d & 0xFF) as u8, Ordering::Relaxed);
                            let btn = if (ev.c & 1) != 0 { 1 } else if (ev.c & 2) != 0 { 2 } else { 1 };
                            if handler.onMouseUp(&mut win, ev.a, ev.b, btn) {
                                dirty = true;
                            }
                        }
                        win_event::MOUSE_SCROLL => {
                            if handler.onMouseScroll(&mut win, ev.a, ev.b, ev.c) {
                                dirty = true;
                            }
                        }
                        win_event::KEY_CHAR => {
                            MOD_STATE.store((ev.c & 0xFF) as u8, Ordering::Relaxed);
                            if let Some(ch) = char::from_u32(ev.a as u32) {
                                if handler.onKey(&mut win, ch) {
                                    dirty = true;
                                }
                            }
                        }
                        win_event::RESIZE => {
                            let nw = ev.a.max(120) as u32;
                            let nh = ev.b.max(100) as u32;
                            win.resize_surface(nw, nh);
                            let (rw, rh) = (win.width(), win.height());
                            handler.onResize(&mut win, rw, rh);
                            dirty = true;
                        }
                        win_event::FOCUS => {
                            handler.onResume(&mut win);
                        }
                        win_event::BLUR => {
                            handler.onPause(&mut win);
                        }
                        win_event::THEME_CHANGED => {
                            win.theme = current_theme();
                            handler.onThemeChanged(&mut win);
                            dirty = true;
                        }
                        win_event::FONT_CHANGED => {
                            clear_font_cache();
                            handler.onFontChanged(&mut win);
                            dirty = true;
                        }
                        win_event::LANG_CHANGED => {
                            handler.onLanguageChanged(&mut win);
                            dirty = true;
                        }
                        win_event::DND_DROP => {
                            if let Some((payload, mime)) = dnd_take_drop(win.handle) {
                                if handler.onDrop(&mut win, ev.a, ev.b, mime, &payload) {
                                    dirty = true;
                                }
                            }
                        }
                        win_event::WORK_AREA_CHANGED => {
                            let nw = ev.c.max(160) as u32;
                            let nh = ev.d.max(64) as u32;
                            win.resize_surface(nw, nh);
                            let (rw, rh) = (win.width(), win.height());
                            handler.onWorkAreaChanged(&mut win, ev.a, ev.b, rw, rh);
                            handler.onResize(&mut win, rw, rh);
                            dirty = true;
                        }
                        win_event::SHELL_CMD => {
                            if handler.onShellCommand(&mut win, ev.a) {
                                dirty = true;
                            }
                        }
                        win_event::DIALOG_RESULT => {
                            if let Some((tag, accepted, color_rgb, val)) =
                                dialog_take_result(win.handle)
                            {
                                if handler.onDialogResult(&mut win, tag, accepted, color_rgb, &val)
                                {
                                    dirty = true;
                                }
                            }
                        }
                        win_event::FULLSCREEN_CHANGED => {
                            if handler.onFullscreenChanged(&mut win, ev.a != 0) {
                                dirty = true;
                            }
                        }
                        win_event::OPEN_ARGS => {
                            if let Some(args) = window_take_open_args(win.handle) {
                                if handler.onOpenArgs(&mut win, &args) {
                                    dirty = true;
                                }
                            }
                        }
                        win_event::CLOSE_REQ => {
                            if (win.flags & win_flags::CONFIRM_CLOSE) != 0 {
                                if handler.onCloseRequest(&mut win) {
                                    win.requestClose();
                                    break;
                                } else {
                                    dirty = true;
                                }
                            } else {
                                win.should_close = true;
                                break;
                            }
                        }
                        _ => {}
                    },
                    Ok(None) => break,
                    Err(()) => {
                        win.should_close = true;
                        break;
                    }
                }
            }

            if win.close_pending {
                win.close_pending = false;
                if handler.onCloseRequest(&mut win) {
                    win.requestClose();
                } else {
                    dirty = true;
                }
            }

            if win.should_close {
                break;
            }

            let now = uptime_ms();
            if now.saturating_sub(last_tick_ms) >= 100 {
                last_tick_ms = now;
                if handler.onTick(&mut win, now) {
                    dirty = true;
                }
            }

            if dirty {
                let theme = win.theme;
                let mut canvas = win.canvas();
                handler.onRender(&mut canvas, &theme);
                win.present();
            } else {
                sleep_ms(16);
            }
        }

        handler.onSaveState();
        handler.onClose();
        logger.info("Application closed");
        win.close();
        0
    }
}
