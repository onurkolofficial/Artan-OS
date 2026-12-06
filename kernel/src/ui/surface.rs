//! # Artan Vitre Desktop Workspace Surface (`kernel/src/ui/surface.rs`)
//!
//! Represents the interactive desktop workspace layer (`Layer 1`) rendered directly
//! above the wallpaper (`Layer 0`) and strictly underneath floating windows (`Layer 2`)
//! and system panels (`Layer 3`).
//!
//! ## Architectural Responsibilities
//! - **Explicit Focus Target (`FocusTarget`):** Distinguishes whether active keyboard/mouse
//!   focus belongs to a window (`FocusTarget::Window(id)`) or to the desktop itself
//!   (`FocusTarget::Desktop`, unfocusing all open windows via `onPause` just like Windows).
//! - **Pointer Capture (`pointer_origin`):** Retains mouse ownership when a click-drag begins
//!   on empty desktop space so future rubber-band **marquee selection** drags never
//!   accidentally grab or click floating windows mid-gesture.
//! - **Shortcut Grid Geometry:** Pre-defines `WorkArea`-relative icon cell metrics (`86x90`)
//!   ready for desktop shortcuts in subsequent phases.

#![allow(non_snake_case)]

use alloc::vec::Vec;

use crate::drivers::mouse::MouseState;
use crate::serial_println;
use crate::ui::compositor::Compositor;
use crate::ui::lifecycle::{DesktopAction, WindowId};
use crate::ui::theme::{Rect, VitreTheme};

/// Width of a single desktop shortcut grid cell in pixels (reserved for post-7C desktop icons).
pub const DESKTOP_CELL_W: i32 = 86;

/// Height of a single desktop shortcut grid cell in pixels (reserved for post-7C desktop icons).
pub const DESKTOP_CELL_H: i32 = 90;

/// Horizontal & vertical outer margin around the desktop icon grid inside `WorkArea`.
pub const DESKTOP_GRID_PAD: i32 = 16;

/// Identifies which surface currently owns active user input focus across the desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    /// The desktop background workspace holds focus; all open application windows are unfocused (`Paused`).
    Desktop,
    /// A specific non-minimized application window holds focus (`Resumed`).
    Window(WindowId),
}

/// Interactive desktop surface managing workspace focus, pointer capture, and future icon/marquee state.
pub struct DesktopSurface {
    work_area: Rect,
    focused: bool,
    /// Screen coordinates `(x, y)` where a left-button press originated on empty desktop space.
    pointer_origin: Option<(i32, i32)>,
    /// Current drag endpoint `(x, y)` while `pointer_origin` is held (foundation for marquee box).
    pointer_current: Option<(i32, i32)>,
}

impl DesktopSurface {
    /// Creates a new `DesktopSurface` spanning `work_area`.
    pub fn new(work_area: Rect) -> Self {
        Self {
            work_area,
            focused: false,
            pointer_origin: None,
            pointer_current: None,
        }
    }

    /// Returns `true` if the desktop surface currently holds active input focus (`FocusTarget::Desktop`).
    #[inline]
    #[allow(dead_code)]
    pub const fn is_focused(&self) -> bool {
        self.focused
    }

    /// Returns `true` while a mouse press initiated on empty desktop space is still held down.
    #[inline]
    pub const fn is_pointer_captured(&self) -> bool {
        self.pointer_origin.is_some()
    }

    /// Updates usable workspace bounds whenever [`crate::ui::panel::PanelMode`] changes.
    pub fn onWorkAreaChanged(&mut self, work_area: Rect) {
        self.work_area = work_area;
    }

    /// Invoked when the user clicks empty desktop space or when the last visible window closes/minimizes.
    pub fn onFocus(&mut self) {
        if !self.focused {
            self.focused = true;
            serial_println!("[DESKTOP] Workspace surface gained focus (all app windows unfocused).");
        }
    }

    /// Invoked when any application window gains foreground focus (`FocusTarget::Window`).
    pub fn onBlur(&mut self) {
        if self.focused {
            self.focused = false;
            self.pointer_origin = None;
            self.pointer_current = None;
            serial_println!("[DESKTOP] Workspace surface lost focus.");
        }
    }

    /// Computes how many `(columns, rows)` of shortcut cells fit inside the active `WorkArea`.
    #[allow(dead_code)]
    pub fn grid_dimensions(&self) -> (usize, usize) {
        let usable_w = (self.work_area.w - DESKTOP_GRID_PAD * 2).max(DESKTOP_CELL_W);
        let usable_h = (self.work_area.h - DESKTOP_GRID_PAD * 2).max(DESKTOP_CELL_H);
        (
            (usable_w / DESKTOP_CELL_W) as usize,
            (usable_h / DESKTOP_CELL_H) as usize,
        )
    }

    /// Maps a `(col, row)` grid slot to its screen `Rect` inside `WorkArea`.
    #[allow(dead_code)]
    pub fn cell_rect(&self, col: usize, row: usize) -> Rect {
        Rect::new(
            self.work_area.x + DESKTOP_GRID_PAD + (col as i32) * DESKTOP_CELL_W,
            self.work_area.y + DESKTOP_GRID_PAD + (row as i32) * DESKTOP_CELL_H,
            DESKTOP_CELL_W,
            DESKTOP_CELL_H,
        )
    }

    /// Maps screen coordinates `(mx, my)` to a desktop shortcut `(col, row)` cell if inside grid bounds.
    #[allow(dead_code)]
    pub fn cell_at(&self, mx: i32, my: i32) -> Option<(usize, usize)> {
        if !self.work_area.contains(mx, my) {
            return None;
        }
        let rel_x = mx - (self.work_area.x + DESKTOP_GRID_PAD);
        let rel_y = my - (self.work_area.y + DESKTOP_GRID_PAD);
        if rel_x < 0 || rel_y < 0 {
            return None;
        }
        let (cols, rows) = self.grid_dimensions();
        let col = (rel_x / DESKTOP_CELL_W) as usize;
        let row = (rel_y / DESKTOP_CELL_H) as usize;
        if col < cols && row < rows {
            Some((col, row))
        } else {
            None
        }
    }

    /// Processes mouse presses, drags, and releases on the empty desktop surface.
    pub fn onMouse(
        &mut self,
        mouse: MouseState,
        just_pressed: bool,
        _just_right_pressed: bool,
    ) -> (bool, Vec<DesktopAction>) {
        if !mouse.left {
            let had_capture = self.pointer_origin.is_some();
            self.pointer_origin = None;
            self.pointer_current = None;
            return (had_capture, Vec::new());
        }

        if just_pressed {
            let clamped_x = mouse.x.clamp(self.work_area.x, self.work_area.right() - 1);
            let clamped_y = mouse.y.clamp(self.work_area.y, self.work_area.bottom() - 1);
            self.pointer_origin = Some((clamped_x, clamped_y));
            self.pointer_current = Some((clamped_x, clamped_y));
            return (true, Vec::new());
        }

        if self.pointer_origin.is_some() {
            let clamped_x = mouse.x.clamp(self.work_area.x, self.work_area.right() - 1);
            let clamped_y = mouse.y.clamp(self.work_area.y, self.work_area.bottom() - 1);
            self.pointer_current = Some((clamped_x, clamped_y));
        }

        (false, Vec::new())
    }

    /// Consumes keyboard input while `FocusTarget::Desktop` is active so keystrokes never leak
    /// into unfocused background windows.
    pub fn onKey(&mut self, ch: char) -> (bool, Vec<DesktopAction>) {
        if ch == '\x1b' && self.pointer_origin.is_some() {
            self.pointer_origin = None;
            self.pointer_current = None;
            return (true, Vec::new());
        }
        (false, Vec::new())
    }

    /// Renders `Layer 1` desktop surface elements (shortcut icons & marquee selection in post-7C phases).
    pub fn onRender(&self, _comp: &mut Compositor, _theme: &VitreTheme, _tick: u64) {
        // Intentional clean Layer-1 hook: desktop shortcuts and marquee selection rectangle
        // will render here directly onto `WorkArea` beneath all floating windows.
    }
}
