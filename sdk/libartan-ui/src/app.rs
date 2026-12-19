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
use libartan::{
    dnd_begin, dnd_take_drop, get_theme, logger::AppLogger, shm_create, shm_map, shm_unmap,
    sleep_ms, uptime_ms, win_close, win_create, win_event, win_poll_event, win_present,
    win_set_title, SharedThemeInfo,
};

use crate::canvas::{clear_font_cache, Canvas, Color};

/// Active Artan UI Light/Dark palette converted to ARGB32 [`Color`]s.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub is_light: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub border_focus: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub ok_green: Color,
    pub warn_amber: Color,
    pub danger_red: Color,
}

impl Theme {
    pub fn from_shared(info: SharedThemeInfo) -> Self {
        Self {
            is_light: info.is_light != 0,
            bg: Color::from_rgb24(info.bg),
            surface: Color::from_rgb24(info.surface),
            surface_alt: Color::from_rgb24(info.surface_alt),
            border: Color::from_rgb24(info.border),
            border_focus: Color::from_rgb24(info.border_focus),
            accent: Color::from_rgb24(info.accent),
            accent_hover: Color::from_rgb24(info.accent_hover),
            text_primary: Color::from_rgb24(info.text_primary),
            text_muted: Color::from_rgb24(info.text_muted),
            ok_green: Color::from_rgb24(info.ok_green),
            warn_amber: Color::from_rgb24(info.warn_amber),
            danger_red: Color::from_rgb24(info.danger_red),
        }
    }

    pub fn current() -> Self {
        if let Some(info) = get_theme() {
            Self::from_shared(info)
        } else {
            Self {
                is_light: false,
                bg: Color::rgb(11, 14, 24),
                surface: Color::rgb(22, 27, 42),
                surface_alt: Color::rgb(34, 42, 62),
                border: Color::rgb(66, 78, 104),
                border_focus: Color::rgb(56, 189, 248),
                accent: Color::rgb(56, 189, 248),
                accent_hover: Color::rgb(125, 211, 252),
                text_primary: Color::rgb(241, 245, 252),
                text_muted: Color::rgb(148, 163, 184),
                ok_green: Color::rgb(52, 211, 153),
                warn_amber: Color::rgb(251, 191, 36),
                danger_red: Color::rgb(239, 68, 68),
            }
        }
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

/// Managed Ring 3 GUI window backed by a shared-memory pixel surface.
pub struct ArtanWindow {
    handle: u64,
    shm_id: u64,
    shm_ptr: *mut u32,
    width: u32,
    height: u32,
    pub theme: Theme,
    should_close: bool,
}

impl ArtanWindow {
    pub fn open(cfg: WindowConfig<'_>) -> Option<Self> {
        let w = cfg.width.clamp(160, 1200);
        let h = cfg.height.clamp(120, 660);
        let byte_len = (w as usize) * (h as usize) * 4;
        let shm_id = shm_create(byte_len)?;
        let shm_ptr = shm_map(shm_id)? as *mut u32;
        let handle = win_create(
            cfg.title,
            cfg.app_id,
            w,
            h,
            cfg.min_width,
            cfg.min_height,
            shm_id,
        )?;
        Some(Self {
            handle,
            shm_id,
            shm_ptr,
            width: w,
            height: h,
            theme: Theme::current(),
            should_close: false,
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

    pub fn setTitle(&self, title: &str) {
        let _ = win_set_title(self.handle, title);
    }

    /// Initiates a cross-app drag-and-drop operation (`Phase 17A`) with `payload` and `mime`.
    pub fn beginDrag(&self, payload: &str, mime: u32) -> bool {
        dnd_begin(self.handle, payload, mime)
    }

    pub fn requestClose(&mut self) {
        self.should_close = true;
    }

    fn resize_surface(&mut self, new_w: u32, new_h: u32) {
        let w = new_w.clamp(120, 1260);
        let h = new_h.clamp(100, 700);
        if w == self.width && h == self.height {
            return;
        }
        let byte_len = (w as usize) * (h as usize) * 4;
        if let Some(new_shm) = shm_create(byte_len) {
            if let Some(new_ptr) = shm_map(new_shm) {
                let old_shm = self.shm_id;
                self.shm_id = new_shm;
                self.shm_ptr = new_ptr as *mut u32;
                self.width = w;
                self.height = h;
                let _ = win_present(self.handle, self.shm_id, self.width, self.height);
                let _ = shm_unmap(old_shm);
            } else {
                let _ = shm_unmap(new_shm);
            }
        }
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        let len = (self.width as usize) * (self.height as usize);
        let slice = unsafe { core::slice::from_raw_parts_mut(self.shm_ptr, len) };
        Canvas::new(slice, self.width as i32, self.height as i32)
    }

    pub fn present(&self) {
        let _ = win_present(self.handle, self.shm_id, self.width, self.height);
    }

    pub fn close(self) {
        let _ = win_close(self.handle);
        let _ = shm_unmap(self.shm_id);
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
    fn onTick(&mut self, _win: &mut ArtanWindow, _uptime_ms: u64) -> bool {
        false
    }
    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme);
    fn onSaveState(&mut self) {}
    fn onClose(&mut self) {}
}

/// Top-level event-loop runner for any [`AppHandler`].
pub struct ArtanApp;

impl ArtanApp {
    pub fn run<H: AppHandler>(cfg: WindowConfig<'_>, mut handler: H) -> i32 {
        let app_id = String::from(cfg.app_id);
        let logger = AppLogger::new(&app_id);
        let Some(mut win) = ArtanWindow::open(cfg) else {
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
                            if handler.onMouseMove(&mut win, ev.a, ev.b, (ev.c & 1) != 0) {
                                dirty = true;
                            }
                        }
                        win_event::MOUSE_DOWN => {
                            let btn = if (ev.c & 1) != 0 { 1 } else if (ev.c & 2) != 0 { 2 } else { 0 };
                            if handler.onMouseDown(&mut win, ev.a, ev.b, btn) {
                                dirty = true;
                            }
                        }
                        win_event::MOUSE_UP => {
                            let btn = if (ev.c & 1) != 0 { 1 } else if (ev.c & 2) != 0 { 2 } else { 1 };
                            if handler.onMouseUp(&mut win, ev.a, ev.b, btn) {
                                dirty = true;
                            }
                        }
                        win_event::MOUSE_SCROLL => {
                            if handler.onMouseScroll(&mut win, ev.a, 0, ev.b) {
                                dirty = true;
                            }
                        }
                        win_event::KEY_CHAR => {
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
                            win.theme = Theme::current();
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
                        win_event::CLOSE_REQ => {
                            win.should_close = true;
                            break;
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
