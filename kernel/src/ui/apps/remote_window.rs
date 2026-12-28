//! # Remote Ring 3 Desktop Application Proxy (`kernel/src/ui/apps/remote_window.rs`)
//!
//! Hosts any standalone Ring 3 GUI application inside the Artan UI `WindowManager`
//! as a first-class [`DesktopApp`].
//!
//! Because `RemoteWindowApp` implements `DesktopApp`, every Ring 3 `.elf`/`.artapp`
//! GUI program automatically inherits Artan's frosted-glass title bar, glowing
//! focus border, 8-way interactive resize, Dockbar pill & live thumbnail preview,
//! Alt+Tab switcher, and automatic zero-orphan cleanup when the process exits or crashes!

use alloc::string::String;
use alloc::vec::Vec;

use artan_shared::{win_event, WinEvent};

use crate::task;
use crate::ui::compositor::Compositor;
use crate::ui::icons::{AppIcon, IconId};
use crate::image::ImageBuffer;
use crate::ui::ipc;
use crate::ui::lifecycle::{AppContext, AppMouseEvent, DesktopAction, DesktopApp};
use crate::ui::theme::{ArtanTheme, Rect};

/// `WindowManager` proxy hosting an isolated Ring 3 GUI application backed by SHM.
pub struct RemoteWindowApp {
    handle: u64,
    owner_pid: u64,
    app_id: String,
    title: String,
    min_w: i32,
    min_h: i32,
    hide_titlebar: bool,
    icon_id: Option<u32>,
    last_present_seq: u64,
    buf_w: u32,
    buf_h: u32,
    pixels: Vec<u32>,
    last_mouse_x: i32,
    last_mouse_y: i32,
    closing: bool,
}

impl RemoteWindowApp {
    /// Creates a new proxy for a Ring 3 window created via `SYS_WIN_CREATE`.
    pub fn new(
        handle: u64,
        owner_pid: u64,
        app_id: String,
        title: String,
        min_w: i32,
        min_h: i32,
        hide_titlebar: bool,
        custom_icon: Option<ImageBuffer>,
    ) -> Self {
        let icon_id = custom_icon.map(crate::ui::icons::register_dynamic_icon);
        Self {
            handle,
            owner_pid,
            app_id,
            title,
            min_w: min_w.max(160),
            min_h: min_h.max(40),
            hide_titlebar,
            icon_id,
            last_present_seq: 0,
            buf_w: 0,
            buf_h: 0,
            pixels: Vec::new(),
            last_mouse_x: -1,
            last_mouse_y: -1,
            closing: false,
        }
    }
}

impl DesktopApp for RemoteWindowApp {
    fn app_id(&self) -> &str {
        if self.app_id.is_empty() {
            "artan.remote"
        } else {
            &self.app_id
        }
    }

    fn default_title(&self) -> &str {
        &self.title
    }

    fn ipc_handle(&self) -> Option<u64> {
        Some(self.handle)
    }

    fn app_icon(&self) -> AppIcon {
        if let Some(id) = self.icon_id {
            AppIcon::Dynamic {
                id,
                fallback: IconId::ArtanLogo,
            }
        } else {
            AppIcon::Pack(IconId::ArtanLogo)
        }
    }

    fn min_size(&self) -> (i32, i32) {
        if self.hide_titlebar {
            (self.min_w + 2, self.min_h + 2)
        } else {
            (self.min_w + 16, self.min_h + 46)
        }
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        crate::crash::register_window_owner(ctx.window_id, self.owner_pid, &self.title, "");
    }

    fn onResize(&mut self, _ctx: &mut AppContext, width: i32, height: i32) {
        ipc::push_event(
            self.handle,
            WinEvent {
                kind: win_event::RESIZE,
                a: width.max(1),
                b: height.max(1),
                ..WinEvent::default()
            },
        );
    }

    fn onResume(&mut self, _ctx: &mut AppContext) {
        ipc::push_event(
            self.handle,
            WinEvent {
                kind: win_event::FOCUS,
                a: 1,
                ..WinEvent::default()
            },
        );
    }

    fn onPause(&mut self, _ctx: &mut AppContext) {
        ipc::push_event(
            self.handle,
            WinEvent {
                kind: win_event::BLUR,
                a: 0,
                ..WinEvent::default()
            },
        );
    }

    fn onClose(&mut self, ctx: &mut AppContext) -> bool {
        if !ipc::request_client_close(self.handle) {
            return false;
        }
        self.closing = true;
        crate::crash::unregister_window_owner(ctx.window_id);
        ipc::mark_wm_closed(self.handle);
        true
    }

    fn onKey(&mut self, _ctx: &mut AppContext, ch: char) -> bool {
        ipc::push_event(
            self.handle,
            WinEvent {
                kind: win_event::KEY_CHAR,
                a: (ch as u32) as i32,
                c: crate::drivers::keyboard::modifiers_mask() as i32,
                ..WinEvent::default()
            },
        );
        false
    }

    fn onMouse(&mut self, _ctx: &mut AppContext, ev: AppMouseEvent) -> bool {
        let buttons = (if ev.left_held { 1 } else { 0 }) | (if ev.right_pressed { 2 } else { 0 });
        let mods = crate::drivers::keyboard::modifiers_mask() as i32;
        let out_of_bounds = ev.x < 0 || ev.y < 0 || ev.x >= ev.client_w || ev.y >= ev.client_h;
        let mx = if out_of_bounds && !ev.left_held && !ev.left_released { -1 } else { ev.x };
        let my = if out_of_bounds && !ev.left_held && !ev.left_released { -1 } else { ev.y };

        if mx != self.last_mouse_x || my != self.last_mouse_y {
            self.last_mouse_x = mx;
            self.last_mouse_y = my;
            ipc::push_event(
                self.handle,
                WinEvent {
                    kind: win_event::MOUSE_MOVE,
                    a: mx,
                    b: my,
                    c: buttons,
                    d: mods,
                    ..WinEvent::default()
                },
            );
        }

        if ev.left_pressed || ev.right_pressed {
            ipc::push_event(
                self.handle,
                WinEvent {
                    kind: win_event::MOUSE_DOWN,
                    a: ev.x,
                    b: ev.y,
                    c: (if ev.left_pressed { 1 } else { 0 })
                        | (if ev.right_pressed { 2 } else { 0 }),
                    d: mods,
                    ..WinEvent::default()
                },
            );
        }

        if ev.left_released {
            ipc::push_event(
                self.handle,
                WinEvent {
                    kind: win_event::MOUSE_UP,
                    a: ev.x,
                    b: ev.y,
                    c: 1,
                    d: mods,
                    ..WinEvent::default()
                },
            );
        }

        if ev.scroll_y != 0 {
            ipc::push_event(
                self.handle,
                WinEvent {
                    kind: win_event::MOUSE_SCROLL,
                    a: ev.x,
                    b: ev.y,
                    c: ev.scroll_y as i32,
                    d: buttons,
                    ..WinEvent::default()
                },
            );
        }

        false
    }

    fn onTick(&mut self, ctx: &mut AppContext, _tick: u64) -> bool {
        if self.closing {
            return false;
        }

        // Auto-close orphaned window immediately if the Ring 3 owner exited or crashed!
        if !task::is_pid_running(self.owner_pid) {
            self.closing = true;
            ctx.emit(DesktopAction::CloseSelf(ctx.window_id));
            return true;
        }

        let (pixels_updated, new_title, client_closed) = ipc::sync_present(
            self.handle,
            &mut self.last_present_seq,
            &mut self.buf_w,
            &mut self.buf_h,
            &mut self.pixels,
        );

        if let Some(t) = new_title {
            self.title = t.clone();
            ctx.set_title(t);
        }

        if client_closed {
            self.closing = true;
            ctx.emit(DesktopAction::CloseSelf(ctx.window_id));
            return true;
        }

        pixels_updated
    }

    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        client: Rect,
        _focused: bool,
        _tick: u64,
    ) {
        if self.buf_w == 0 || self.buf_h == 0 || self.pixels.is_empty() {
            comp.draw_text_clipped(
                client.x + 12,
                client.y + 12,
                "Loading application...",
                theme.text_muted,
                client.w - 24,
            );
            return;
        }

        let rad = if self.hide_titlebar && client.w < comp.width() {
            11
        } else {
            0
        };
        comp.blit_argb_buffer_rounded(
            client.x,
            client.y,
            client.w,
            client.h,
            self.buf_w as i32,
            self.buf_h as i32,
            &self.pixels,
            rad,
        );
    }
}
