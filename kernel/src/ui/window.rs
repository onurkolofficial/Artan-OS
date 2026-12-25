//! # Artan UI Dynamic Window Manager (`kernel/src/ui/window.rs`)
//!
//! Manages an arbitrary number of floating, minimizable, maximizable, closable,
//! and 8-way edge/corner-resizable desktop windows hosting [`DesktopApp`] instances.
//!
//! ## Key Capabilities
//! - **Dynamic Window Lifecycle:** Drives exact `onCreate -> onStart -> onResume <-> onPause -> onSaveState -> onClose`
//!   transitions with serial diagnostics (`[LIFECYCLE]`).
//! - **3 Window Controls:** Minimize (`—`), Maximize / Restore (`□`), and real Close (`×`),
//!   plus title-bar double-click maximize and pull-down unmaximize.
//! - **8-Way Interactive Resize:** Grabbable `N`, `S`, `E`, `W`, `NW`, `NE`, `SW`, `SE` borders
//!   and corners with automatic cursor shape feedback and per-app `(min_w, min_h)` clamping.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::{mouse::MouseState, timer};
use crate::framebuffer::RgbColor;
use crate::serial_println;
use crate::ui::animation::{
    blend_rgb, blend_rgb_u8, lerp_u8, modulate_alpha, scaled_centered_rect, Easing,
    HoverTransition, RectTween, ScalarTween,
};
use crate::ui::compositor::{Compositor, CursorShape};
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons;
use crate::image::ImageBuffer;
use crate::ui::lifecycle::{
    AppContext, AppMouseEvent, AppState, DesktopAction, DesktopApp, WindowId,
};
use crate::ui::panel::PanelWindowEntry;
use crate::ui::theme::{scale_color, ArtanTheme, Rect};

/// Height of each window's draggable frosted header bar in pixels (Artan chrome).
pub const TITLE_BAR_H: i32 = 44;

/// Client-area horizontal padding inside window frame borders.
const CLIENT_PAD_X: i32 = 8;

/// Client-area top padding below `TITLE_BAR_H`.
const CLIENT_PAD_TOP: i32 = 6;

/// Client-area bottom padding above bottom frame border.
const CLIENT_PAD_BOTTOM: i32 = 6;

/// Thickness in pixels of the interactive edge resize hit zone (`6px` inside + `2px` outside).
const RESIZE_INNER_BAND: i32 = 6;
const RESIZE_OUTER_BAND: i32 = 2;

/// Distance from a corner along either axis within which an edge grab promotes to a 2-axis corner resize.
const CORNER_SPAN: i32 = 14;

/// Maximum interval between two left clicks on a title bar (`35 ticks = 350 ms`) to count as a double-click.
const DOUBLE_CLICK_TICKS: u64 = 35;

/// Presentation state of a managed desktop window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    /// Floating movable and 8-way resizable window.
    Normal,
    /// Hidden from the desktop canvas; kept in the panel taskbar until restored.
    Minimized { was_maximized: bool },
    /// Expanded to fill the entire usable `WorkArea` between active panels.
    Maximized,
    /// Edge-to-edge F11 Fullscreen (panels, titlebar, borders, and rounded corners hidden).
    Fullscreen { was_maximized: bool },
}

impl WindowState {
    #[inline]
    pub const fn is_minimized(&self) -> bool {
        matches!(self, Self::Minimized { .. })
    }

    #[inline]
    pub const fn is_maximized(&self) -> bool {
        matches!(self, Self::Maximized)
    }

    #[inline]
    pub const fn is_fullscreen(&self) -> bool {
        matches!(self, Self::Fullscreen { .. })
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Minimized { .. } => "Minimized",
            Self::Maximized => "Maximized",
            Self::Fullscreen { .. } => "Fullscreen",
        }
    }
}

/// Active edge or corner being dragged during an interactive window resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    North,
    South,
    East,
    West,
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
}

impl ResizeEdge {
    /// Maps a resize direction to its visual pointer cursor shape.
    pub const fn cursor_shape(&self) -> CursorShape {
        match self {
            Self::East | Self::West => CursorShape::ResizeHorizontal,
            Self::North | Self::South => CursorShape::ResizeVertical,
            Self::NorthWest | Self::SouthEast => CursorShape::ResizeDiagNWSE,
            Self::NorthEast | Self::SouthWest => CursorShape::ResizeDiagNESW,
        }
    }
}

/// Three standard title-bar window control buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TitleButton {
    Minimize,
    MaximizeRestore,
    Close,
}

/// Ongoing interactive mouse drag operation on a window.
#[derive(Debug, Clone, Copy)]
enum DragOperation {
    Move {
        id: WindowId,
        grab_dx: i32,
        grab_dy: i32,
        start_mx: i32,
        start_my: i32,
    },
    Resize {
        id: WindowId,
        edge: ResizeEdge,
        start_mx: i32,
        start_my: i32,
        start_rect: Rect,
    },
}

/// Number of Virtual Workspaces supported by Artan UI (`1..=4`, Phase 17C).
pub const WORKSPACE_COUNT: usize = 4;

/// Logical desktop snap target selected via edge/corner drag, `Win+Arrows`, or Snap Layouts Flyout,
/// re-exported directly from the unified [`artan_ui`] framework.
pub use artan_ui::SnapZone;

/// Read-only diagnostic summary of an open window for shell inspection (`wm` / `windows`).
pub struct WindowDiagnostic {
    pub id: WindowId,
    pub title: String,
    pub rect: Rect,
    pub win_state: WindowState,
    pub app_state: AppState,
    pub workspace: u8,
    pub always_on_top: bool,
    pub snap_zone: Option<SnapZone>,
}

/// Ephemeral visual shell rendered while a closed or newly-minimized window animates out.
struct WindowGhost {
    title: String,
    was_focused: bool,
    rect_tween: RectTween,
    opacity_tween: ScalarTween,
}

/// Single live desktop window hosting a boxed [`DesktopApp`].
pub struct Window {
    pub id: WindowId,
    pub title: String,
    pub rect: Rect,
    pub saved_rect: Rect,
    pub min_w: i32,
    pub min_h: i32,
    pub win_state: WindowState,
    pub app_state: AppState,
    pub workspace: u8,
    pub always_on_top: bool,
    pub borderless: bool,
    pub hide_titlebar: bool,
    pub resizable: bool,
    pub skip_taskbar: bool,
    pub snap_zone: Option<SnapZone>,
    pub rect_tween: RectTween,
    pub opacity_tween: ScalarTween,
    pub focus_tween: ScalarTween,
    pub preview_thumb: Option<ImageBuffer>,
    pub preview_tick: u64,
    pub app: Box<dyn DesktopApp>,
}

impl Window {
    #[inline]
    fn client_rect_for(outer: Rect) -> Rect {
        Rect::new(
            outer.x + CLIENT_PAD_X,
            outer.y + TITLE_BAR_H + CLIENT_PAD_TOP,
            (outer.w - CLIENT_PAD_X * 2).max(1),
            (outer.h - TITLE_BAR_H - CLIENT_PAD_TOP - CLIENT_PAD_BOTTOM).max(1),
        )
    }

    /// Computes the logical inner client rectangle where `DesktopApp` layout is anchored.
    #[inline]
    pub fn client_rect(&self) -> Rect {
        if self.borderless || self.win_state.is_fullscreen() {
            self.rect
        } else if self.hide_titlebar {
            if self.win_state.is_maximized() {
                self.rect
            } else {
                Rect::new(
                    self.rect.x + 1,
                    self.rect.y + 1,
                    (self.rect.w - 2).max(1),
                    (self.rect.h - 2).max(1),
                )
            }
        } else {
            Self::client_rect_for(self.rect)
        }
    }

    #[inline]
    fn close_btn_for(outer: Rect) -> Rect {
        Rect::new(outer.right() - 38, outer.y + 8, 28, 28)
    }

    #[inline]
    fn max_btn_for(outer: Rect) -> Rect {
        Rect::new(outer.right() - 72, outer.y + 8, 28, 28)
    }

    #[inline]
    fn min_btn_for(outer: Rect) -> Rect {
        Rect::new(outer.right() - 106, outer.y + 8, 28, 28)
    }

    #[inline]
    fn close_btn_rect(&self) -> Rect {
        Self::close_btn_for(self.rect)
    }

    #[inline]
    fn max_btn_rect(&self) -> Rect {
        Self::max_btn_for(self.rect)
    }

    #[inline]
    fn min_btn_rect(&self) -> Rect {
        Self::min_btn_for(self.rect)
    }

    fn hit_title_button(&self, mx: i32, my: i32) -> Option<TitleButton> {
        if self.borderless || self.hide_titlebar || self.win_state.is_fullscreen() {
            return None;
        }
        if self.close_btn_rect().contains(mx, my) {
            Some(TitleButton::Close)
        } else if self.max_btn_rect().contains(mx, my) {
            Some(TitleButton::MaximizeRestore)
        } else if self.min_btn_rect().contains(mx, my) {
            Some(TitleButton::Minimize)
        } else {
            None
        }
    }

    /// Hit-tests all 4 edges and 4 corners on a `WindowState::Normal` window.
    fn hit_resize_edge(&self, mx: i32, my: i32) -> Option<ResizeEdge> {
        if self.win_state != WindowState::Normal || !self.resizable {
            return None;
        }

        let r = self.rect;
        let expanded = Rect::new(
            r.x - RESIZE_OUTER_BAND,
            r.y - RESIZE_OUTER_BAND,
            r.w + RESIZE_OUTER_BAND * 2,
            r.h + RESIZE_OUTER_BAND * 2,
        );
        if !expanded.contains(mx, my) {
            return None;
        }

        // Never hijack clicks aimed directly at the 3 title-bar buttons.
        if self.hit_title_button(mx, my).is_some() {
            return None;
        }

        // Bottom-right visual resize grip (`12x12`) always initiates `SouthEast` resize.
        if mx >= r.right() - 12 && my >= r.bottom() - 12 {
            return Some(ResizeEdge::SouthEast);
        }

        let on_left = mx < r.x + RESIZE_INNER_BAND;
        let on_right = mx >= r.right() - RESIZE_INNER_BAND;
        // Keep top edge band slightly tighter (`5px`) so dragging the title bar text feels natural.
        let on_top = my < r.y + 5;
        let on_bottom = my >= r.bottom() - RESIZE_INNER_BAND;

        if !on_left && !on_right && !on_top && !on_bottom {
            return None;
        }

        let near_left = mx < r.x + CORNER_SPAN;
        let near_right = mx >= r.right() - CORNER_SPAN;
        let near_top = my < r.y + CORNER_SPAN;
        let near_bottom = my >= r.bottom() - CORNER_SPAN;

        if (on_top && near_left) || (on_left && near_top) {
            Some(ResizeEdge::NorthWest)
        } else if (on_top && near_right) || (on_right && near_top) {
            Some(ResizeEdge::NorthEast)
        } else if (on_bottom && near_left) || (on_left && near_bottom) {
            Some(ResizeEdge::SouthWest)
        } else if (on_bottom && near_right) || (on_right && near_bottom) {
            Some(ResizeEdge::SouthEast)
        } else if on_left {
            Some(ResizeEdge::West)
        } else if on_right {
            Some(ResizeEdge::East)
        } else if on_top {
            Some(ResizeEdge::North)
        } else {
            Some(ResizeEdge::South)
        }
    }

    fn apply_ctx_updates(&mut self, ctx: &mut AppContext, out_actions: &mut Vec<DesktopAction>) {
        if let Some(new_title) = ctx.updated_title.take() {
            self.title = new_title;
        }
        out_actions.append(&mut ctx.actions);
    }
}

/// Coordinates stacking (`z_order`), explicit window focus, animations, lifecycle transitions, and resizing.
pub struct WindowManager {
    /// Open windows in stable creation order (used for consistent taskbar pill ordering).
    windows: Vec<Window>,
    /// Stacking order from back (`0`) to front (`len - 1` = topmost).
    z_order: Vec<WindowId>,
    /// Short-lived exit/minimize animations after a window closes or minimizes.
    ghosts: Vec<WindowGhost>,
    /// Cached taskbar pill locations `(WindowId, Rect)` for minimize/unminimize trajectories.
    pill_rects: Vec<(WindowId, Rect)>,
    /// Explicit active focused window (`None` when `FocusTarget::Desktop` holds focus!).
    active_focus: Option<WindowId>,
    /// Active Virtual Workspace index (`0..WORKSPACE_COUNT`, displayed as `1..=4`).
    active_workspace: u8,
    next_id: WindowId,
    drag_op: Option<DragOperation>,
    snap_preview: Option<SnapZone>,
    snap_preview_tween: RectTween,
    snap_preview_alpha: ScalarTween,
    pending_title_ctx_menu: Option<(WindowId, i32, i32)>,
    client_capture: Option<WindowId>,
    last_title_click: Option<(WindowId, u64)>,
    title_hover: HoverTransition<(WindowId, TitleButton)>,
    hovered_client_win: Option<WindowId>,
    exclude_render_app: Option<&'static str>,
}

impl WindowManager {
    /// Creates an empty `WindowManager` with no focused window (`FocusTarget::Desktop`).
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
            z_order: Vec::new(),
            ghosts: Vec::new(),
            pill_rects: Vec::new(),
            active_focus: None,
            active_workspace: 0,
            next_id: 1,
            drag_op: None,
            snap_preview: None,
            snap_preview_tween: RectTween::settled(Rect::new(0, 0, 0, 0)),
            snap_preview_alpha: ScalarTween::settled(0),
            pending_title_ctx_menu: None,
            client_capture: None,
            last_title_click: None,
            title_hover: HoverTransition::new(7, 10),
            hovered_client_win: None,
            exclude_render_app: None,
        }
    }

    /// Temporarily hides windows matching `app_id` during a clean single-frame screenshot capture.
    pub fn set_render_exclude_app(&mut self, app_id: Option<&'static str>) {
        self.exclude_render_app = app_id;
    }

    /// Focuses and restores the first open window matching `app_id` (switching workspace if needed).
    /// Returns `Some(actions)` if found, or `None` if no such app is running.
    pub fn focus_window_by_app_id(
        &mut self,
        app_id: &str,
        work_area: Rect,
    ) -> Option<Vec<DesktopAction>> {
        let (wid, target_ws) = self
            .windows
            .iter()
            .find(|w| w.app.app_id() == app_id)
            .map(|w| (w.id, w.workspace))?;
        let mut actions = Vec::new();
        if target_ws != self.active_workspace {
            actions.extend(self.switch_workspace(target_ws, work_area));
        }
        actions.extend(self.focus_window(wid, work_area));
        Some(actions)
    }

    /// Returns the active Virtual Workspace index (`0..4`, shown as `1..=4`).
    #[inline]
    pub const fn active_workspace(&self) -> u8 {
        self.active_workspace
    }

    /// Counts open windows on each of the 4 virtual workspaces (used for panel presence dots).
    pub fn workspace_window_counts(&self) -> [u8; WORKSPACE_COUNT] {
        let mut counts = [0u8; WORKSPACE_COUNT];
        for w in &self.windows {
            let ws = (w.workspace as usize).min(WORKSPACE_COUNT - 1);
            counts[ws] = counts[ws].saturating_add(1);
        }
        counts
    }

    /// Consumes any pending window titlebar right-click menu `(window_id, screen_x, screen_y)`.
    pub fn take_title_context_menu(&mut self) -> Option<(WindowId, i32, i32)> {
        self.pending_title_ctx_menu.take()
    }

    /// Returns whether window `id` currently has Always-on-Top enabled.
    pub fn is_always_on_top(&self, id: WindowId) -> bool {
        self.idx_of(id)
            .map(|i| self.windows[i].always_on_top)
            .unwrap_or(false)
    }

    /// Returns `(window_id, maximize_button_rect)` if `(mx, my)` currently hovers the unobstructed
    /// Maximize / Restore (`□`) button of a visible resizable window on the active workspace
    /// (supports both classic titlebar and modern CSD `HIDE_TITLEBAR` windows).
    pub fn max_button_at(&self, mx: i32, my: i32) -> Option<(WindowId, Rect)> {
        if self.drag_op.is_some() || self.client_capture.is_some() {
            return None;
        }
        for &wid in self.z_order.iter().rev() {
            let Some(idx) = self.idx_of(wid) else {
                continue;
            };
            let win = &self.windows[idx];
            if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                continue;
            }
            if win.rect.contains(mx, my) {
                if win.borderless || win.win_state.is_fullscreen() || !win.resizable {
                    return None;
                }
                let base = if win.hide_titlebar {
                    win.client_rect()
                } else {
                    win.rect
                };
                let max_r = Window::max_btn_for(base);
                if max_r.contains(mx, my) {
                    return Some((wid, max_r));
                }
                return None;
            }
        }
        None
    }

    /// Returns `(window_id, btn_kind, button_rect)` if `(mx, my)` hovers the unobstructed
    /// Minimize (`0`) or Close (`2`) button of a visible window on the active workspace.
    /// Explicitly excludes Maximize (`□`), which is reserved for [`SnapLayoutsFlyout`].
    pub fn tooltip_window_btn_at(&self, mx: i32, my: i32) -> Option<(WindowId, u8, Rect)> {
        if self.drag_op.is_some() || self.client_capture.is_some() {
            return None;
        }
        for &wid in self.z_order.iter().rev() {
            let Some(idx) = self.idx_of(wid) else {
                continue;
            };
            let win = &self.windows[idx];
            if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                continue;
            }
            if win.rect.contains(mx, my) {
                if win.borderless || win.win_state.is_fullscreen() {
                    return None;
                }
                let base = if win.hide_titlebar {
                    win.client_rect()
                } else {
                    win.rect
                };
                let close_r = Window::close_btn_for(base);
                if close_r.contains(mx, my) {
                    return Some((wid, 2, close_r));
                }
                let min_r = Window::min_btn_for(base);
                if min_r.contains(mx, my) {
                    return Some((wid, 0, min_r));
                }
                return None;
            }
        }
        None
    }

    /// Returns whether window `id` is currently maximized or snapped.
    pub fn is_window_maximized_or_snapped(&self, id: WindowId) -> bool {
        self.idx_of(id)
            .map(|i| self.windows[i].win_state.is_maximized() || self.windows[i].snap_zone.is_some())
            .unwrap_or(false)
    }

    /// Ensures all `always_on_top` windows stack above regular windows while preserving relative order.
    fn normalize_z_order(&mut self) {
        let mut normal = Vec::with_capacity(self.z_order.len());
        let mut pinned = Vec::new();
        for &wid in &self.z_order {
            if self
                .idx_of(wid)
                .map(|i| self.windows[i].always_on_top)
                .unwrap_or(false)
            {
                pinned.push(wid);
            } else {
                normal.push(wid);
            }
        }
        self.z_order.clear();
        self.z_order.extend_from_slice(&normal);
        self.z_order.extend_from_slice(&pinned);
    }

    /// Switches active Virtual Workspace to `target` (`0..4`) with smooth horizontal glide animation.
    pub fn switch_workspace(&mut self, target: u8, work_area: Rect) -> Vec<DesktopAction> {
        let target = target.min((WORKSPACE_COUNT - 1) as u8);
        if target == self.active_workspace {
            return Vec::new();
        }
        let old = self.active_workspace;
        let dir: i32 = if target > old { 1 } else { -1 };
        let now = timer::ticks();
        let mut actions = Vec::new();

        self.drag_op = None;
        self.snap_preview = None;
        self.snap_preview_alpha.snap(0);
        self.client_capture = None;
        self.pause_currently_resumed(&mut actions);

        self.active_workspace = target;
        let slide_dx = dir * 84;
        for win in &mut self.windows {
            if win.workspace == target && !win.win_state.is_minimized() {
                let from = Rect::new(win.rect.x + slide_dx, win.rect.y, win.rect.w, win.rect.h);
                win.rect_tween = RectTween::animate(from, win.rect, now, 16, Easing::CubicOut);
                win.opacity_tween = ScalarTween::animate(120, 255, now, 12, Easing::CubicOut);
            }
        }

        if let Some(top) = self.topmost_visible_window_id() {
            actions.extend(self.focus_window(top, work_area));
        }
        serial_println!("[WM] Switched Virtual Workspace {} -> {}.", old + 1, target + 1);
        actions
    }

    /// Moves window `id` to Virtual Workspace `target` (`0..4`), optionally switching along with it.
    pub fn move_window_to_workspace(
        &mut self,
        id: WindowId,
        target: u8,
        follow: bool,
        work_area: Rect,
    ) -> Vec<DesktopAction> {
        let target = target.min((WORKSPACE_COUNT - 1) as u8);
        let Some(idx) = self.idx_of(id) else {
            return Vec::new();
        };
        if self.windows[idx].workspace == target {
            return Vec::new();
        }
        let was_focused = self.active_focus == Some(id);
        self.windows[idx].workspace = target;
        serial_println!("[WM] Moved win#{} -> Workspace {}.", id, target + 1);

        let mut actions = Vec::new();
        if follow {
            actions.extend(self.switch_workspace(target, work_area));
            actions.extend(self.focus_window(id, work_area));
        } else if was_focused {
            self.pause_currently_resumed(&mut actions);
            if let Some(next_top) = self.topmost_visible_window_id() {
                actions.extend(self.focus_window(next_top, work_area));
            }
        }
        actions
    }

    /// Toggles Always-on-Top pinning for window `id` and re-normalizes z-order.
    pub fn toggle_always_on_top(&mut self, id: WindowId) -> bool {
        let Some(idx) = self.idx_of(id) else {
            return false;
        };
        let next = !self.windows[idx].always_on_top;
        self.windows[idx].always_on_top = next;
        self.normalize_z_order();
        serial_println!("[WM] win#{} always_on_top -> {}.", id, next);
        true
    }

    /// Smoothly snaps window `id` to `zone` inside `work_area` (preserving `saved_rect` for un-snapping).
    pub fn snap_window(
        &mut self,
        id: WindowId,
        zone: SnapZone,
        work_area: Rect,
    ) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };
        let now = timer::ticks();
        let win = &mut self.windows[idx];
        if win.win_state == WindowState::Normal && win.snap_zone.is_none() {
            win.saved_rect = win.rect;
        }
        let target_rect = crate::ui::bridge::from_ui_rect(zone.rect_for(crate::ui::bridge::to_ui_rect(work_area)));
        if zone == SnapZone::Maximized {
            win.win_state = WindowState::Maximized;
            win.snap_zone = Some(SnapZone::Maximized);
        } else {
            win.win_state = WindowState::Normal;
            win.snap_zone = Some(zone);
        }
        win.rect = target_rect;
        win.rect_tween.retarget(target_rect, now, 15, Easing::CubicOut);
        win.opacity_tween.retarget(255, now, 10, Easing::CubicOut);

        let client = win.client_rect();
        let mut ctx = AppContext::new(id);
        win.app.onResize(&mut ctx, client.w, client.h);
        win.apply_ctx_updates(&mut ctx, &mut actions);
        serial_println!(
            "[WM] Snapped win#{} -> {:?} ({}x{} at {},{}).",
            id,
            zone,
            target_rect.w,
            target_rect.h,
            target_rect.x,
            target_rect.y
        );
        actions
    }

    /// Restores a maximized or snapped window back to its floating `saved_rect`.
    pub fn restore_window_normal(&mut self, id: WindowId, work_area: Rect) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };
        let now = timer::ticks();
        let win = &mut self.windows[idx];
        win.win_state = WindowState::Normal;
        win.snap_zone = None;
        let rw = win.saved_rect.w.clamp(win.min_w, work_area.w.max(win.min_w));
        let rh = win.saved_rect.h.clamp(win.min_h, work_area.h.max(win.min_h));
        let rx = win
            .saved_rect
            .x
            .clamp(work_area.x, (work_area.right() - rw).max(work_area.x));
        let ry = win
            .saved_rect
            .y
            .clamp(work_area.y, (work_area.bottom() - rh).max(work_area.y));
        win.rect = Rect::new(rx, ry, rw, rh);
        win.saved_rect = win.rect;
        win.rect_tween.retarget(win.rect, now, 15, Easing::CubicOut);

        let client = win.client_rect();
        let mut ctx = AppContext::new(id);
        win.app.onResize(&mut ctx, client.w, client.h);
        win.apply_ctx_updates(&mut ctx, &mut actions);
        actions
    }

    /// Smart keyboard arrow snapping (`Super+Arrow` / `Ctrl+Alt+Arrow`) on the focused window.
    pub fn snap_focused_arrow(&mut self, dir: char, work_area: Rect) -> Vec<DesktopAction> {
        let Some(fid) = self.focused_window_id() else {
            return Vec::new();
        };
        let Some(idx) = self.idx_of(fid) else {
            return Vec::new();
        };
        let cur_snap = self.windows[idx].snap_zone;
        let is_max = self.windows[idx].win_state.is_maximized();
        use crate::drivers::keyboard::{KEY_SNAP_DOWN, KEY_SNAP_LEFT, KEY_SNAP_RIGHT, KEY_SNAP_UP};

        match dir {
            KEY_SNAP_LEFT => self.snap_window(fid, SnapZone::LeftHalf, work_area),
            KEY_SNAP_RIGHT => self.snap_window(fid, SnapZone::RightHalf, work_area),
            KEY_SNAP_UP => match cur_snap {
                Some(SnapZone::LeftHalf | SnapZone::BottomLeft) => {
                    self.snap_window(fid, SnapZone::TopLeft, work_area)
                }
                Some(SnapZone::RightHalf | SnapZone::BottomRight) => {
                    self.snap_window(fid, SnapZone::TopRight, work_area)
                }
                _ => self.snap_window(fid, SnapZone::Maximized, work_area),
            },
            KEY_SNAP_DOWN => match cur_snap {
                Some(SnapZone::LeftHalf | SnapZone::TopLeft) => {
                    self.snap_window(fid, SnapZone::BottomLeft, work_area)
                }
                Some(SnapZone::RightHalf | SnapZone::TopRight) => {
                    self.snap_window(fid, SnapZone::BottomRight, work_area)
                }
                Some(_) => self.restore_window_normal(fid, work_area),
                None if is_max => self.restore_window_normal(fid, work_area),
                None => self.minimize_window(fid, work_area),
            },
            _ => Vec::new(),
        }
    }

    /// Clears all titlebar and client-area hover states (e.g. when pointer moves onto a panel or popup).
    pub fn clear_hover(&mut self) -> bool {
        let mut dirty = self.title_hover.clear(timer::ticks());
        if let Some(prev_wid) = self.hovered_client_win.take() {
            if let Some(idx) = self.idx_of(prev_wid) {
                let win = &mut self.windows[idx];
                if !win.win_state.is_minimized() {
                    let client = win.client_rect();
                    let ev = AppMouseEvent {
                        x: -10_000,
                        y: -10_000,
                        client_w: client.w,
                        client_h: client.h,
                        left_pressed: false,
                        left_held: false,
                        left_released: false,
                        right_pressed: false,
                        scroll_y: 0,
                    };
                    let mut ctx = AppContext::new(prev_wid);
                    if win.app.onMouse(&mut ctx, ev) {
                        dirty = true;
                    }
                }
            }
        }
        dirty
    }

    /// Updates cached taskbar pill rectangles so minimize/restore animations target exact pill bounds.
    pub fn sync_pill_rects(&mut self, pills: &[(WindowId, Rect)]) {
        self.pill_rects.clear();
        self.pill_rects.extend_from_slice(pills);
    }

    fn pill_for(&self, id: WindowId) -> Option<Rect> {
        self.pill_rects
            .iter()
            .find(|&&(wid, _)| wid == id)
            .map(|&(_, r)| r)
    }

    /// Reaps finished exit ghosts and returns `true` if any window, ghost, or title-button hover animation is active.
    pub fn has_active_animations(&mut self, now_tick: u64) -> bool {
        self.ghosts
            .retain(|g| g.rect_tween.is_active(now_tick) || g.opacity_tween.is_active(now_tick));
        if !self.ghosts.is_empty()
            || self.title_hover.is_active(now_tick)
            || self.snap_preview_tween.is_active(now_tick)
            || self.snap_preview_alpha.is_active(now_tick)
        {
            return true;
        }
        for w in &self.windows {
            if w.workspace != self.active_workspace || w.win_state.is_minimized() {
                continue;
            }
            if w.rect_tween.is_active(now_tick)
                || w.opacity_tween.is_active(now_tick)
                || w.focus_tween.is_active(now_tick)
            {
                return true;
            }
        }
        false
    }

    /// Returns `true` if a move, resize, or client-widget drag capture is currently active.
    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.drag_op.is_some() || self.client_capture.is_some()
    }

    /// Releases any active client-area pointer capture (used when cross-app DnD takes over).
    #[inline]
    pub fn clear_client_capture(&mut self) {
        self.client_capture = None;
    }

    /// Returns screen rectangles of all visible non-minimized windows on the active workspace.
    pub fn visible_window_rects(&self) -> Vec<Rect> {
        let mut out = Vec::new();
        for &wid in self.z_order.iter().rev() {
            if let Some(idx) = self.idx_of(wid) {
                let w = &self.windows[idx];
                if w.workspace == self.active_workspace && !w.win_state.is_minimized() {
                    out.push(w.rect);
                }
            }
        }
        out
    }

    /// Number of currently open (including minimized) windows.
    #[inline]
    #[allow(dead_code)]
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// Finds an existing open window matching `app_id`.
    #[allow(dead_code)]
    pub fn find_by_app_id(&self, app_id: &str) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|w| w.app.app_id() == app_id)
            .map(|w| w.id)
    }

    fn idx_of(&self, id: WindowId) -> Option<usize> {
        self.windows.iter().position(|w| w.id == id)
    }

    /// Returns the `WindowId` that currently holds active input focus, or `None` when the Desktop is focused.
    #[inline]
    pub fn focused_window_id(&self) -> Option<WindowId> {
        self.active_focus
    }

    /// Returns the topmost non-minimized window on the active workspace in `z_order`.
    pub fn topmost_visible_window_id(&self) -> Option<WindowId> {
        for &id in self.z_order.iter().rev() {
            if let Some(idx) = self.idx_of(id) {
                let w = &self.windows[idx];
                if w.workspace == self.active_workspace && !w.win_state.is_minimized() {
                    return Some(id);
                }
            }
        }
        None
    }

    /// Returns all open windows on the active workspace ordered Most-Recently-Used for `Alt+Tab`.
    pub fn mru_entries(&self) -> Vec<PanelWindowEntry> {
        let mut out = Vec::with_capacity(self.windows.len());
        let focused = self.focused_window_id();

        let make_entry = |w: &Window| PanelWindowEntry {
            id: w.id,
            app_id: String::from(w.app.app_id()),
            title: w.title.clone(),
            icon: w.app.app_icon(),
            is_focused: focused == Some(w.id),
            is_minimized: w.win_state.is_minimized(),
            app_state: w.app_state,
        };

        // 1. Visible windows in front-to-back `z_order` (active focused window is already at top).
        for &id in self.z_order.iter().rev() {
            if let Some(idx) = self.idx_of(id) {
                let w = &self.windows[idx];
                if w.workspace == self.active_workspace
                    && !w.win_state.is_minimized()
                    && !w.skip_taskbar
                {
                    out.push(make_entry(w));
                }
            }
        }
        // 2. Minimized windows follow so `Alt+Tab` can also restore them cleanly.
        for &id in self.z_order.iter().rev() {
            if let Some(idx) = self.idx_of(id) {
                let w = &self.windows[idx];
                if w.workspace == self.active_workspace
                    && w.win_state.is_minimized()
                    && !w.skip_taskbar
                {
                    out.push(make_entry(w));
                }
            }
        }
        out
    }

    /// Removes active focus from all open windows (invoking `onPause` on the previously `Resumed` window)
    /// when the user focuses the Desktop workspace (`FocusTarget::Desktop`).
    pub fn unfocus_all(&mut self) -> (bool, Vec<DesktopAction>) {
        if self.active_focus.is_none() {
            return (false, Vec::new());
        }
        let now = timer::ticks();
        self.active_focus = None;
        let mut actions = Vec::new();
        for win in &mut self.windows {
            if win.app_state == AppState::Resumed {
                win.app_state = AppState::Paused;
                win.focus_tween.retarget(0, now, 14, Easing::SmoothStep);
                serial_println!(
                    "[LIFECYCLE] win#{} ({}) -> onPause (desktop focused)",
                    win.id,
                    win.app.app_id()
                );
                let mut ctx = AppContext::new(win.id);
                win.app.onPause(&mut ctx);
                win.apply_ctx_updates(&mut ctx, &mut actions);
            }
        }
        (true, actions)
    }

    /// Spawns a new window hosting `app` at `initial_rect`, running `onCreate -> onResize -> onStart -> (onResume | onPause)`.
    #[allow(dead_code)]
    pub fn spawn_window(
        &mut self,
        app: Box<dyn DesktopApp>,
        initial_rect: Rect,
        focus: bool,
        work_area: Rect,
    ) -> (WindowId, Vec<DesktopAction>) {
        self.spawn_window_with_flags(app, initial_rect, focus, work_area, 0)
    }

    /// Spawns a window with explicit [`artan_shared::win_flags`] (e.g. `BORDERLESS | ALWAYS_ON_TOP | TOP_CENTER`).
    pub fn spawn_window_with_flags(
        &mut self,
        app: Box<dyn DesktopApp>,
        initial_rect: Rect,
        focus: bool,
        work_area: Rect,
        flags: u32,
    ) -> (WindowId, Vec<DesktopAction>) {
        let mut actions = Vec::new();
        let now = timer::ticks();
        let id = self.next_id;
        self.next_id += 1;

        if focus {
            self.pause_currently_resumed(&mut actions);
        }

        let borderless = (flags & artan_shared::win_flags::BORDERLESS) != 0;
        let hide_titlebar = !borderless && (flags & artan_shared::win_flags::HIDE_TITLEBAR) != 0;
        let always_on_top = (flags & artan_shared::win_flags::ALWAYS_ON_TOP) != 0;
        let resizable = (flags & artan_shared::win_flags::NO_RESIZE) == 0 && !borderless;
        let skip_taskbar = (flags & artan_shared::win_flags::SKIP_TASKBAR) != 0;
        let top_center = (flags & artan_shared::win_flags::TOP_CENTER) != 0;

        let (raw_min_w, raw_min_h) = app.min_size();
        let (min_w, min_h) = if borderless {
            (raw_min_w.min(initial_rect.w).max(120), raw_min_h.min(initial_rect.h).max(40))
        } else {
            (raw_min_w, raw_min_h)
        };
        let clamped_w = initial_rect.w.max(min_w).min(work_area.w.max(min_w));
        let clamped_h = initial_rect.h.max(min_h).min(work_area.h.max(min_h));
        let clamped_x = initial_rect
            .x
            .clamp(work_area.x, (work_area.right() - clamped_w).max(work_area.x));
        let clamped_y = initial_rect
            .y
            .clamp(work_area.y, (work_area.bottom() - clamped_h).max(work_area.y));
        let rect = Rect::new(clamped_x, clamped_y, clamped_w, clamped_h);
        let launch_from = if top_center {
            Rect::new(rect.x, rect.y - 22, rect.w, rect.h)
        } else {
            scaled_centered_rect(rect, 88, 12)
        };

        let title = String::from(app.default_title());
        let mut win = Window {
            id,
            title,
            rect,
            saved_rect: rect,
            min_w,
            min_h,
            win_state: WindowState::Normal,
            app_state: AppState::Created,
            workspace: self.active_workspace,
            always_on_top,
            borderless,
            hide_titlebar,
            resizable,
            skip_taskbar,
            snap_zone: None,
            rect_tween: RectTween::animate(launch_from, rect, now, 18, Easing::SpringOut),
            opacity_tween: ScalarTween::animate(28, 255, now, 14, Easing::CubicOut),
            focus_tween: ScalarTween::settled(if focus { 256 } else { 0 }),
            preview_thumb: None,
            preview_tick: 0,
            app,
        };

        // 1. onCreate
        serial_println!("[LIFECYCLE] win#{} ({}) -> onCreate", id, win.app.app_id());
        let mut ctx = AppContext::new(id);
        win.app.onCreate(&mut ctx);
        win.apply_ctx_updates(&mut ctx, &mut actions);

        // 2. Initial onResize with inner client geometry
        let client = win.client_rect();
        win.app.onResize(&mut ctx, client.w, client.h);
        win.apply_ctx_updates(&mut ctx, &mut actions);

        // 3. onStart (entering visible workspace)
        win.app_state = AppState::Started;
        serial_println!("[LIFECYCLE] win#{} ({}) -> onStart", id, win.app.app_id());
        win.app.onStart(&mut ctx);
        win.apply_ctx_updates(&mut ctx, &mut actions);

        // 4. onResume (if spawned focused) or onPause (if spawned behind focused window)
        if focus {
            win.app_state = AppState::Resumed;
            serial_println!("[LIFECYCLE] win#{} ({}) -> onResume", id, win.app.app_id());
            win.app.onResume(&mut ctx);
            win.apply_ctx_updates(&mut ctx, &mut actions);
            self.z_order.push(id);
            self.active_focus = Some(id);
        } else {
            win.app_state = AppState::Paused;
            serial_println!("[LIFECYCLE] win#{} ({}) -> onPause", id, win.app.app_id());
            win.app.onPause(&mut ctx);
            win.apply_ctx_updates(&mut ctx, &mut actions);
            self.z_order.insert(0, id);
        }

        self.windows.push(win);
        self.normalize_z_order();
        (id, actions)
    }

    fn pause_currently_resumed(&mut self, actions: &mut Vec<DesktopAction>) {
        let now = timer::ticks();
        self.active_focus = None;
        for win in &mut self.windows {
            if win.app_state == AppState::Resumed {
                win.app_state = AppState::Paused;
                win.focus_tween.retarget(0, now, 14, Easing::SmoothStep);
                serial_println!(
                    "[LIFECYCLE] win#{} ({}) -> onPause",
                    win.id,
                    win.app.app_id()
                );
                let mut ctx = AppContext::new(win.id);
                win.app.onPause(&mut ctx);
                win.apply_ctx_updates(&mut ctx, actions);
            }
        }
    }

    /// Returns `(window_id, ipc_handle, local_x, local_y)` of the topmost visible Ring 3 window
    /// containing screen point `(mx, my)` (used for Phase 17A cross-app drag-and-drop delivery).
    pub fn remote_drop_target_at(&self, mx: i32, my: i32) -> Option<(WindowId, u64, i32, i32)> {
        for &wid in self.z_order.iter().rev() {
            let Some(win) = self.windows.iter().find(|w| w.id == wid) else {
                continue;
            };
            if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                continue;
            }
            if !win.rect.contains(mx, my) {
                continue;
            }
            if let Some(handle) = win.app.ipc_handle() {
                let cr = win.client_rect();
                return Some((wid, handle, (mx - cr.x).max(0), (my - cr.y).max(0)));
            }
            return None;
        }
        None
    }

    /// Returns `true` if any visible non-minimized window on the active workspace overlaps `rect`.
    pub fn any_window_intersects(&self, rect: Rect) -> bool {
        let now = timer::ticks();
        for win in &self.windows {
            if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                continue;
            }
            let r = win.rect_tween.value(now);
            if r.x < rect.right() && r.right() > rect.x && r.y < rect.bottom() && r.bottom() > rect.y
            {
                return true;
            }
        }
        false
    }

    fn promote_z_order(&mut self, id: WindowId) {
        if let Some(pos) = self.z_order.iter().position(|&wid| wid == id) {
            self.z_order.remove(pos);
        }
        self.z_order.push(id);
        self.normalize_z_order();
    }

    /// Unminimizes (if minimized), raises `id` to the front, pauses the previous window, and invokes `onResume`.
    pub fn focus_window(&mut self, id: WindowId, work_area: Rect) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };

        if self.active_focus == Some(id)
            && !self.windows[idx].win_state.is_minimized()
            && self.windows[idx].app_state == AppState::Resumed
            && self.z_order.last().copied() == Some(id)
        {
            return actions;
        }

        let now = timer::ticks();
        let pill_origin = self.pill_for(id);
        self.pause_currently_resumed(&mut actions);
        self.promote_z_order(id);

        let Some(idx) = self.idx_of(id) else {
            return actions;
        };
        let win = &mut self.windows[idx];
        let mut ctx = AppContext::new(id);

        // If restoring from Minimized, bloom smoothly out from its taskbar pill!
        if let WindowState::Minimized { was_maximized } = win.win_state {
            if was_maximized {
                win.win_state = WindowState::Maximized;
                win.rect = work_area;
            } else {
                win.win_state = WindowState::Normal;
                win.rect = win.saved_rect;
            }
            let from_rect = pill_origin.unwrap_or_else(|| scaled_centered_rect(win.rect, 75, 24));
            win.rect_tween = RectTween::animate(from_rect, win.rect, now, 18, Easing::CubicOut);
            win.opacity_tween = ScalarTween::animate(48, 255, now, 15, Easing::CubicOut);

            let client = win.client_rect();
            win.app.onResize(&mut ctx, client.w, client.h);
            win.app_state = AppState::Started;
            serial_println!(
                "[LIFECYCLE] win#{} ({}) -> onStart (unminimized)",
                id,
                win.app.app_id()
            );
            win.app.onStart(&mut ctx);
        }

        win.app_state = AppState::Resumed;
        win.focus_tween.retarget(256, now, 14, Easing::SmoothStep);
        self.active_focus = Some(id);
        serial_println!("[LIFECYCLE] win#{} ({}) -> onResume", id, win.app.app_id());
        win.app.onResume(&mut ctx);
        win.apply_ctx_updates(&mut ctx, &mut actions);
        actions
    }

    /// Minimizes `id` (`—` button or clicking focused taskbar pill), flying into its taskbar pill!
    pub fn minimize_window(&mut self, id: WindowId, work_area: Rect) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };

        if self.windows[idx].win_state.is_minimized() {
            return actions;
        }

        let now = timer::ticks();
        let pill_target = self.pill_for(id);
        let was_focused = self.active_focus == Some(id);
        if was_focused {
            self.active_focus = None;
        }
        if self.client_capture == Some(id) {
            self.client_capture = None;
        }

        {
            let win = &mut self.windows[idx];
            let cur_vis = win.rect_tween.value(now);
            let target_box = pill_target.unwrap_or_else(|| scaled_centered_rect(cur_vis, 40, 80));
            self.ghosts.push(WindowGhost {
                title: win.title.clone(),
                was_focused,
                rect_tween: RectTween::animate(cur_vis, target_box, now, 16, Easing::CubicIn),
                opacity_tween: ScalarTween::animate(235, 16, now, 16, Easing::SmoothStep),
            });

            let was_maximized = win.win_state.is_maximized();
            if win.win_state == WindowState::Normal {
                win.saved_rect = win.rect;
            }
            if win.app_state == AppState::Resumed {
                win.app_state = AppState::Paused;
                win.focus_tween.snap(0);
                serial_println!(
                    "[LIFECYCLE] win#{} ({}) -> onPause (minimized)",
                    id,
                    win.app.app_id()
                );
                let mut ctx = AppContext::new(id);
                win.app.onPause(&mut ctx);
                win.apply_ctx_updates(&mut ctx, &mut actions);
            }
            win.win_state = WindowState::Minimized { was_maximized };
        }

        if was_focused {
            if let Some(next_top) = self.topmost_visible_window_id() {
                actions.extend(self.focus_window(next_top, work_area));
            }
        }
        actions
    }

    /// Returns `true` if the currently focused window on the active workspace is in F11 Fullscreen.
    pub fn has_focused_fullscreen(&self) -> bool {
        let Some(fid) = self.focused_window_id() else {
            return false;
        };
        self.idx_of(fid)
            .map(|i| {
                self.windows[i].workspace == self.active_workspace
                    && self.windows[i].win_state.is_fullscreen()
            })
            .unwrap_or(false)
    }

    /// Returns the Ring 3 IPC window handle of the currently focused window, if any.
    pub fn focused_ipc_handle(&self) -> Option<u64> {
        let fid = self.focused_window_id()?;
        self.idx_of(fid).and_then(|i| self.windows[i].app.ipc_handle())
    }

    /// Toggles edge-to-edge F11 Fullscreen for window `id`, suppressing chrome and notifying Ring 3 apps.
    pub fn toggle_fullscreen(
        &mut self,
        id: WindowId,
        screen_w: i32,
        screen_h: i32,
        work_area: Rect,
    ) -> Vec<DesktopAction> {
        let mut actions = self.focus_window(id, work_area);
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };

        let now = timer::ticks();
        let (entered, ipc_handle, client) = {
            let win = &mut self.windows[idx];
            let entered = match win.win_state {
                WindowState::Fullscreen { was_maximized } => {
                    win.win_state = if was_maximized {
                        WindowState::Maximized
                    } else {
                        WindowState::Normal
                    };
                    win.rect = if was_maximized {
                        work_area
                    } else {
                        win.saved_rect
                    };
                    false
                }
                WindowState::Minimized { .. } => return actions,
                other => {
                    let was_max = other.is_maximized();
                    if !was_max && win.snap_zone.is_none() {
                        win.saved_rect = win.rect;
                    }
                    win.win_state = WindowState::Fullscreen {
                        was_maximized: was_max,
                    };
                    win.rect = Rect::new(0, 0, screen_w, screen_h);
                    true
                }
            };
            win.rect_tween.retarget(win.rect, now, 12, Easing::CubicOut);
            let client = win.client_rect();
            let mut ctx = AppContext::new(id);
            win.app.onResize(&mut ctx, client.w, client.h);
            win.apply_ctx_updates(&mut ctx, &mut actions);
            (entered, win.app.ipc_handle(), client)
        };

        if let Some(h) = ipc_handle {
            crate::ui::ipc::push_event(
                h,
                artan_shared::WinEvent {
                    kind: artan_shared::win_event::FULLSCREEN_CHANGED,
                    a: if entered { 1 } else { 0 },
                    b: client.w,
                    c: client.h,
                    ..artan_shared::WinEvent::default()
                },
            );
        }
        serial_println!(
            "[WM] win#{} fullscreen={}",
            id,
            if entered { "ON" } else { "OFF" }
        );
        actions
    }

    /// Toggles `id` between `WindowState::Normal` and `WindowState::Maximized` with `CubicOut` morphing.
    pub fn toggle_maximize_window(&mut self, id: WindowId, work_area: Rect) -> Vec<DesktopAction> {
        let mut actions = self.focus_window(id, work_area);
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };

        let now = timer::ticks();
        let win = &mut self.windows[idx];
        match win.win_state {
            WindowState::Normal => {
                if win.snap_zone.is_none() {
                    win.saved_rect = win.rect;
                }
                win.rect = work_area;
                win.win_state = WindowState::Maximized;
                win.snap_zone = Some(SnapZone::Maximized);
            }
            WindowState::Maximized | WindowState::Fullscreen { .. } => {
                win.rect = win.saved_rect;
                win.win_state = WindowState::Normal;
                win.snap_zone = None;
            }
            WindowState::Minimized { .. } => return actions,
        }
        win.rect_tween.retarget(win.rect, now, 17, Easing::CubicOut);

        let client = win.client_rect();
        let mut ctx = AppContext::new(id);
        serial_println!(
            "[LIFECYCLE] win#{} ({}) -> onResize({}x{}, state={})",
            id,
            win.app.app_id(),
            client.w,
            client.h,
            win.win_state.as_str()
        );
        win.app.onResize(&mut ctx, client.w, client.h);
        win.apply_ctx_updates(&mut ctx, &mut actions);
        actions
    }

    /// Executes `onSaveState -> onPause -> onClose`, spawns a smooth close dissolve ghost, and frees `id`.
    pub fn close_window(&mut self, id: WindowId, work_area: Rect) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        let Some(idx) = self.idx_of(id) else {
            return actions;
        };

        let was_focused = self.active_focus == Some(id);
        let allow_close = {
            let win = &mut self.windows[idx];
            let mut ctx = AppContext::new(id);

            serial_println!(
                "[LIFECYCLE] win#{} ({}) -> onSaveState",
                id,
                win.app.app_id()
            );
            win.app.onSaveState(&mut ctx);

            if win.app_state == AppState::Resumed {
                win.app_state = AppState::Paused;
                serial_println!("[LIFECYCLE] win#{} ({}) -> onPause", id, win.app.app_id());
                win.app.onPause(&mut ctx);
            }

            serial_println!("[LIFECYCLE] win#{} ({}) -> onClose", id, win.app.app_id());
            let ok = win.app.onClose(&mut ctx);
            if ok {
                win.app_state = AppState::Closed;
            }
            win.apply_ctx_updates(&mut ctx, &mut actions);
            ok
        };

        if !allow_close {
            return actions;
        }

        if was_focused {
            self.active_focus = None;
        }
        let now = timer::ticks();
        let removed = self.windows.remove(idx);
        if !removed.win_state.is_minimized() {
            let cur_vis = removed.rect_tween.value(now);
            let shrink_to = scaled_centered_rect(cur_vis, 86, 10);
            self.ghosts.push(WindowGhost {
                title: removed.title.clone(),
                was_focused,
                rect_tween: RectTween::animate(cur_vis, shrink_to, now, 14, Easing::CubicIn),
                opacity_tween: ScalarTween::animate(230, 0, now, 14, Easing::CubicOut),
            });
        }
        if let Some(zpos) = self.z_order.iter().position(|&wid| wid == id) {
            self.z_order.remove(zpos);
        }
        if matches!(
            self.drag_op,
            Some(DragOperation::Move { id: did, .. } | DragOperation::Resize { id: did, .. }) if did == id
        ) {
            self.drag_op = None;
        }
        if self.client_capture == Some(id) {
            self.client_capture = None;
        }
        serial_println!(
            "[LIFECYCLE] win#{} ('{}') destroyed and memory freed.",
            id,
            removed.title
        );

        if was_focused {
            if let Some(next_top) = self.topmost_visible_window_id() {
                actions.extend(self.focus_window(next_top, work_area));
            }
        }
        actions
    }

    /// Saves state and closes every open window cleanly (used on Sign Out and Switch User).
    pub fn close_all_windows(&mut self) {
        let mut drained = core::mem::take(&mut self.windows);
        for win in &mut drained {
            let mut ctx = AppContext::new(win.id);
            win.app.onSaveState(&mut ctx);
            if win.app_state == AppState::Resumed {
                win.app_state = AppState::Paused;
                win.app.onPause(&mut ctx);
            }
            let _ = win.app.onClose(&mut ctx);
            win.app_state = AppState::Closed;
        }
        self.z_order.clear();
        self.ghosts.clear();
        self.active_focus = None;
        self.drag_op = None;
        self.client_capture = None;
        self.last_title_click = None;
        self.title_hover.snap_clear();
        self.hovered_client_win = None;
        serial_println!(
            "[LIFECYCLE] Closed {} desktop window(s) for session transition.",
            drained.len()
        );
    }

    /// Handles clicking a window's taskbar pill (minimizes if actively focused, restores/focuses otherwise).
    pub fn toggle_taskbar_pill(&mut self, id: WindowId, work_area: Rect) -> Vec<DesktopAction> {
        let Some(idx) = self.idx_of(id) else {
            return Vec::new();
        };
        if !self.windows[idx].win_state.is_minimized() && self.active_focus == Some(id) {
            self.minimize_window(id, work_area)
        } else {
            self.focus_window(id, work_area)
        }
    }

    /// Cycles focus across open windows on the active workspace (`Tab` shortcut).
    pub fn cycle_focus(&mut self, work_area: Rect) -> Vec<DesktopAction> {
        let ws_ids: Vec<WindowId> = self
            .z_order
            .iter()
            .copied()
            .filter(|&wid| {
                self.idx_of(wid)
                    .map(|i| self.windows[i].workspace == self.active_workspace)
                    .unwrap_or(false)
            })
            .collect();
        if ws_ids.is_empty() {
            return Vec::new();
        }
        let next_id = if self.active_focus.is_none() {
            self.topmost_visible_window_id()
                .unwrap_or(ws_ids[ws_ids.len() - 1])
        } else {
            ws_ids[0]
        };
        self.focus_window(next_id, work_area)
    }

    /// Reflows maximized and floating windows whenever the user switches [`crate::ui::panel::PanelMode`].
    pub fn on_work_area_changed(&mut self, work_area: Rect) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        let now = timer::ticks();
        let max_float_h = (work_area.h - 16).max(180);
        let pad_bottom = (work_area.bottom() - 8).max(work_area.y + TITLE_BAR_H);

        for win in &mut self.windows {
            match win.win_state {
                WindowState::Maximized => {
                    win.rect = work_area;
                    win.rect_tween.retarget(win.rect, now, 16, Easing::CubicOut);
                    let client = win.client_rect();
                    let mut ctx = AppContext::new(win.id);
                    win.app.onResize(&mut ctx, client.w, client.h);
                    win.apply_ctx_updates(&mut ctx, &mut actions);
                }
                WindowState::Normal => {
                    let old_w = win.rect.w;
                    let old_h = win.rect.h;
                    let nh = win.rect.h.min(max_float_h.max(win.min_h));
                    let mut ny = win.rect.y.max(work_area.y + 6);
                    if ny + nh > pad_bottom {
                        ny = (pad_bottom - nh).max(work_area.y + 4);
                    }
                    win.rect.y = ny;
                    win.rect.h = nh;
                    win.saved_rect = win.rect;
                    win.rect_tween.retarget(win.rect, now, 16, Easing::CubicOut);
                    if win.rect.w != old_w || win.rect.h != old_h {
                        let client = win.client_rect();
                        let mut ctx = AppContext::new(win.id);
                        win.app.onResize(&mut ctx, client.w, client.h);
                        win.apply_ctx_updates(&mut ctx, &mut actions);
                    }
                }
                WindowState::Fullscreen { .. } => {
                    // Keep fullscreen spanning full display dimensions; work_area changes don't shrink it.
                }
                WindowState::Minimized { .. } => {
                    let nh = win.saved_rect.h.min(max_float_h.max(win.min_h));
                    let mut ny = win.saved_rect.y.max(work_area.y + 6);
                    if ny + nh > pad_bottom {
                        ny = (pad_bottom - nh).max(work_area.y + 4);
                    }
                    win.saved_rect.y = ny;
                    win.saved_rect.h = nh;
                }
            }
        }
        actions
    }

    /// Invokes `onSaveState` across all open windows (e.g., when `sync` is run).
    pub fn save_all_states(&mut self) -> Vec<DesktopAction> {
        let mut actions = Vec::new();
        for win in &mut self.windows {
            let mut ctx = AppContext::new(win.id);
            win.app.onSaveState(&mut ctx);
            win.apply_ctx_updates(&mut ctx, &mut actions);
        }
        actions
    }

    /// Builds taskbar descriptors for windows on the active workspace in stable creation order.
    pub fn taskbar_entries(&self) -> Vec<PanelWindowEntry> {
        let focused = self.focused_window_id();
        self.windows
            .iter()
            .filter(|w| w.workspace == self.active_workspace && !w.skip_taskbar)
            .map(|w| PanelWindowEntry {
                id: w.id,
                app_id: String::from(w.app.app_id()),
                title: w.title.clone(),
                icon: w.app.app_icon(),
                is_focused: focused == Some(w.id) && !w.win_state.is_minimized(),
                is_minimized: w.win_state.is_minimized(),
                app_state: w.app_state,
            })
            .collect()
    }

    /// Returns diagnostic snapshots of all open windows (across all workspaces) for shell `wm` / `windows`.
    pub fn diagnostics(&self) -> Vec<WindowDiagnostic> {
        self.windows
            .iter()
            .map(|w| WindowDiagnostic {
                id: w.id,
                title: w.title.clone(),
                rect: w.rect,
                win_state: w.win_state,
                app_state: w.app_state,
                workspace: w.workspace,
                always_on_top: w.always_on_top,
                snap_zone: w.snap_zone,
            })
            .collect()
    }

    /// Determines the appropriate mouse cursor shape at `(mx, my)` (resize arrows or Ring 3 app cursor).
    pub fn cursor_shape_at(&self, mx: i32, my: i32) -> CursorShape {
        if let Some(DragOperation::Resize { edge, .. }) = self.drag_op {
            return edge.cursor_shape();
        }
        if matches!(self.drag_op, Some(DragOperation::Move { .. })) {
            return CursorShape::Arrow;
        }

        for &wid in self.z_order.iter().rev() {
            let Some(idx) = self.idx_of(wid) else {
                continue;
            };
            let win = &self.windows[idx];
            if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                continue;
            }
            if let Some(edge) = win.hit_resize_edge(mx, my) {
                return edge.cursor_shape();
            }
            if win.rect.contains(mx, my) {
                if let Some(handle) = win.app.ipc_handle() {
                    if win.client_rect().contains(mx, my) {
                        return match crate::ui::ipc::window_cursor_kind(handle) {
                            artan_shared::cursor_kind::IBEAM => CursorShape::IBeam,
                            artan_shared::cursor_kind::HAND => CursorShape::Hand,
                            artan_shared::cursor_kind::RESIZE_H => CursorShape::ResizeHorizontal,
                            artan_shared::cursor_kind::RESIZE_V => CursorShape::ResizeVertical,
                            artan_shared::cursor_kind::RESIZE_NWSE => CursorShape::ResizeDiagNWSE,
                            artan_shared::cursor_kind::RESIZE_NESW => CursorShape::ResizeDiagNESW,
                            artan_shared::cursor_kind::APP_STARTING => CursorShape::AppStarting,
                            artan_shared::cursor_kind::WAIT => CursorShape::Wait,
                            _ => CursorShape::Arrow,
                        };
                    }
                }
                return CursorShape::Arrow;
            }
        }
        CursorShape::Arrow
    }

    /// Executes a Ring 3 `SYS_WIN_CTL` window-control command (free-area drag, minimize, maximize, fullscreen, pointer lock, close, pin, menu).
    pub fn handle_win_ctl(
        &mut self,
        handle: u64,
        op: u64,
        arg: u64,
        mouse: MouseState,
        screen_w: i32,
        screen_h: i32,
        work_area: Rect,
    ) -> (bool, Vec<DesktopAction>) {
        let Some(wid) = self
            .windows
            .iter()
            .find(|w| w.app.ipc_handle() == Some(handle))
            .map(|w| w.id)
        else {
            return (false, Vec::new());
        };

        use artan_shared::win_ctl;
        match op {
            win_ctl::BEGIN_DRAG => {
                if !mouse.left {
                    return (false, Vec::new());
                }
                let mut actions = self.focus_window(wid, work_area);
                if let Some(idx) = self.idx_of(wid) {
                    if self.windows[idx].win_state.is_fullscreen() {
                        return (false, actions);
                    }
                    let win_rect = self.windows[idx].rect;
                    self.client_capture = None;
                    self.drag_op = Some(DragOperation::Move {
                        id: wid,
                        grab_dx: mouse.x - win_rect.x,
                        grab_dy: mouse.y - win_rect.y,
                        start_mx: mouse.x,
                        start_my: mouse.y,
                    });
                    return (true, actions);
                }
                actions.clear();
                (false, actions)
            }
            win_ctl::MINIMIZE => {
                let actions = self.minimize_window(wid, work_area);
                (true, actions)
            }
            win_ctl::TOGGLE_MAXIMIZE => {
                let actions = self.toggle_maximize_window(wid, work_area);
                (true, actions)
            }
            win_ctl::CLOSE => {
                let actions = self.close_window(wid, work_area);
                (true, actions)
            }
            win_ctl::TOGGLE_ALWAYS_ON_TOP => {
                let ok = self.toggle_always_on_top(wid);
                (ok, Vec::new())
            }
            win_ctl::OPEN_WINDOW_MENU => {
                self.pending_title_ctx_menu = Some((wid, mouse.x, mouse.y));
                (true, Vec::new())
            }
            win_ctl::TOGGLE_FULLSCREEN => {
                let actions = self.toggle_fullscreen(wid, screen_w, screen_h, work_area);
                (true, actions)
            }
            win_ctl::SET_POINTER_LOCK => {
                if arg == 0 || self.focused_window_id() == Some(wid) {
                    crate::drivers::mouse::set_pointer_locked(arg != 0);
                    (true, Vec::new())
                } else {
                    (false, Vec::new())
                }
            }
            _ => (false, Vec::new()),
        }
    }

    /// Delivers a keyboard character to the focused (`Resumed`) window.
    pub fn handle_key(&mut self, ch: char, work_area: Rect) -> (bool, Vec<DesktopAction>) {
        if ch == '\t' {
            let actions = self.cycle_focus(work_area);
            return (true, actions);
        }

        let Some(fid) = self.focused_window_id() else {
            return (false, Vec::new());
        };
        let Some(idx) = self.idx_of(fid) else {
            return (false, Vec::new());
        };

        let win = &mut self.windows[idx];
        let mut ctx = AppContext::new(fid);
        let dirty = win.app.onKey(&mut ctx, ch);
        let mut actions = Vec::new();
        win.apply_ctx_updates(&mut ctx, &mut actions);
        (dirty || !actions.is_empty(), actions)
    }

    /// Delivers `100 ms` periodic ticks to all open windows (`onTick`).
    pub fn handle_tick(&mut self, tick: u64) -> (bool, Vec<DesktopAction>) {
        let mut any_dirty = false;
        let mut actions = Vec::new();
        for win in &mut self.windows {
            let mut ctx = AppContext::new(win.id);
            if win.app.onTick(&mut ctx, tick) {
                any_dirty = true;
            }
            win.apply_ctx_updates(&mut ctx, &mut actions);
        }
        (any_dirty || !actions.is_empty(), actions)
    }

    /// Processes mouse movement, button edges, moving, 8-way resizing, and client-area clicks.
    /// Returns `(scene_dirty, hit_any_window, emitted_actions)`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_mouse(
        &mut self,
        mouse: MouseState,
        just_pressed: bool,
        just_right_pressed: bool,
        work_area: Rect,
        tick: u64,
    ) -> (bool, bool, Vec<DesktopAction>) {
        let mut actions = Vec::new();

        if !mouse.left {
            if let Some(DragOperation::Move { id, .. }) = self.drag_op.take() {
                if let Some(zone) = self.snap_preview.take() {
                    self.snap_preview_alpha.retarget(0, tick, 8, Easing::SmoothStep);
                    actions.extend(self.snap_window(id, zone, work_area));
                    return (true, true, actions);
                }
                if self.snap_preview_alpha.value(tick) > 0 {
                    self.snap_preview_alpha.retarget(0, tick, 8, Easing::SmoothStep);
                    return (true, true, actions);
                }
            } else {
                self.drag_op = None;
            }
        }

        // 1. Continue ongoing Move or 8-Way Resize drag operation while left button is held.
        if let Some(op) = self.drag_op {
            match op {
                DragOperation::Move {
                    id,
                    grab_dx,
                    grab_dy,
                    start_mx,
                    start_my,
                } => {
                    let Some(idx) = self.idx_of(id) else {
                        self.drag_op = None;
                        self.snap_preview = None;
                        return (false, true, actions);
                    };
                    let win = &mut self.windows[idx];

                    // Pull-down unmaximize / unsnap: dragging a Maximized or Snapped title bar past 6px restores floating size!
                    if win.win_state.is_maximized() || win.snap_zone.is_some() {
                        if (mouse.x - start_mx).abs() > 6 || (mouse.y - start_my).abs() > 6 {
                            let restored_w = win.saved_rect.w;
                            let restored_h = win.saved_rect.h;
                            let new_grab_dx = (restored_w / 2).min(grab_dx.max(48));
                            let nx = (mouse.x - new_grab_dx)
                                .clamp(work_area.x - restored_w + 96, work_area.right() - 96);
                            let ny = (mouse.y - grab_dy).max(work_area.y);
                            win.win_state = WindowState::Normal;
                            win.snap_zone = None;
                            win.rect = Rect::new(nx, ny, restored_w, restored_h);
                            win.saved_rect = win.rect;
                            win.rect_tween.snap(win.rect);
                            self.drag_op = Some(DragOperation::Move {
                                id,
                                grab_dx: new_grab_dx,
                                grab_dy,
                                start_mx: mouse.x,
                                start_my: mouse.y,
                            });
                            let client = win.client_rect();
                            let mut ctx = AppContext::new(id);
                            win.app.onResize(&mut ctx, client.w, client.h);
                            win.apply_ctx_updates(&mut ctx, &mut actions);
                            return (true, true, actions);
                        }
                        return (false, true, actions);
                    }

                    let nx = (mouse.x - grab_dx)
                        .clamp(work_area.x - win.rect.w + 96, work_area.right() - 96);
                    let ny = (mouse.y - grab_dy)
                        .clamp(work_area.y, (work_area.bottom() - TITLE_BAR_H).max(work_area.y));
                    let moved = nx != win.rect.x || ny != win.rect.y;
                    if moved {
                        win.rect.x = nx;
                        win.rect.y = ny;
                        win.saved_rect = win.rect;
                        win.rect_tween.snap(win.rect);
                    }

                    // Phase 17C: Live edge/corner snap-zone preview detection while dragging!
                    let detected_zone = SnapZone::detect_at(
                        mouse.x,
                        mouse.y,
                        crate::ui::bridge::to_ui_rect(work_area),
                    );
                    let mut snap_changed = false;
                    if detected_zone != self.snap_preview {
                        let win_now = win.rect;
                        self.snap_preview = detected_zone;
                        snap_changed = true;
                        if let Some(z) = detected_zone {
                            let target = crate::ui::bridge::from_ui_rect(
                                z.rect_for(crate::ui::bridge::to_ui_rect(work_area)),
                            );
                            if self.snap_preview_alpha.value(tick) <= 12 {
                                self.snap_preview_tween =
                                    RectTween::animate(win_now, target, tick, 12, Easing::CubicOut);
                            } else {
                                self.snap_preview_tween.retarget(target, tick, 12, Easing::CubicOut);
                            }
                            self.snap_preview_alpha.retarget(255, tick, 10, Easing::CubicOut);
                        } else {
                            self.snap_preview_alpha.retarget(0, tick, 8, Easing::SmoothStep);
                        }
                    }
                    return (moved || snap_changed, true, actions);
                }
                DragOperation::Resize {
                    id,
                    edge,
                    start_mx,
                    start_my,
                    start_rect,
                } => {
                    let Some(idx) = self.idx_of(id) else {
                        self.drag_op = None;
                        return (false, true, actions);
                    };
                    let win = &mut self.windows[idx];
                    let dx = mouse.x - start_mx;
                    let dy = mouse.y - start_my;

                    let mut nx = start_rect.x;
                    let mut ny = start_rect.y;
                    let mut nw = start_rect.w;
                    let mut nh = start_rect.h;
                    let anchor_right = start_rect.right();
                    let anchor_bottom = start_rect.bottom();

                    match edge {
                        ResizeEdge::East | ResizeEdge::NorthEast | ResizeEdge::SouthEast => {
                            let max_w = (work_area.right() + 64 - start_rect.x).max(win.min_w);
                            nw = (start_rect.w + dx).clamp(win.min_w, max_w);
                        }
                        ResizeEdge::West | ResizeEdge::NorthWest | ResizeEdge::SouthWest => {
                            let max_left = anchor_right - win.min_w;
                            nx = (start_rect.x + dx).clamp(work_area.x - 64, max_left);
                            nw = anchor_right - nx;
                        }
                        _ => {}
                    }

                    match edge {
                        ResizeEdge::South | ResizeEdge::SouthEast | ResizeEdge::SouthWest => {
                            let max_h = (work_area.bottom() - start_rect.y).max(win.min_h);
                            nh = (start_rect.h + dy).clamp(win.min_h, max_h);
                        }
                        ResizeEdge::North | ResizeEdge::NorthEast | ResizeEdge::NorthWest => {
                            let max_top = anchor_bottom - win.min_h;
                            ny = (start_rect.y + dy).clamp(work_area.y, max_top);
                            nh = anchor_bottom - ny;
                        }
                        _ => {}
                    }

                    let new_rect = Rect::new(nx, ny, nw, nh);
                    if new_rect != win.rect {
                        win.rect = new_rect;
                        win.saved_rect = new_rect;
                        win.rect_tween.snap(new_rect);
                        let client = win.client_rect();
                        let mut ctx = AppContext::new(id);
                        win.app.onResize(&mut ctx, client.w, client.h);
                        win.apply_ctx_updates(&mut ctx, &mut actions);
                        return (true, true, actions);
                    }
                    return (false, true, actions);
                }
            }
        }

        // 1b. Continue ongoing client-widget pointer capture (e.g., Slider drag, Button press/release).
        if let Some(cid) = self.client_capture {
            let released = !mouse.left;
            if released {
                self.client_capture = None;
            }
            if let Some(idx) = self.idx_of(cid) {
                let win = &mut self.windows[idx];
                if !win.win_state.is_minimized() {
                    let client = win.client_rect();
                    let ev = AppMouseEvent {
                        x: mouse.x - client.x,
                        y: mouse.y - client.y,
                        client_w: client.w,
                        client_h: client.h,
                        left_pressed: false,
                        left_held: mouse.left,
                        left_released: released,
                        right_pressed: just_right_pressed,
                        scroll_y: mouse.scroll_y,
                    };
                    let mut ctx = AppContext::new(cid);
                    let dirty = win.app.onMouse(&mut ctx, ev);
                    win.apply_ctx_updates(&mut ctx, &mut actions);
                    return (dirty || !actions.is_empty(), true, actions);
                }
            }
            return (false, true, actions);
        }

        // 1c. Hover dispatch for titlebar buttons (`—`, `□`, `×`) and topmost visible window client area.
        // Zero redraw cost when neither titlebar hover nor client widget hover changes.
        if !just_pressed && !just_right_pressed {
            let mut dirty = false;
            let mut topmost_hit: Option<WindowId> = None;
            for &wid in self.z_order.iter().rev() {
                let Some(idx) = self.idx_of(wid) else {
                    continue;
                };
                let win = &self.windows[idx];
                if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                    continue;
                }
                if win.rect.contains(mouse.x, mouse.y) {
                    topmost_hit = Some(wid);
                    break;
                }
            }

            let new_title_hover = topmost_hit.and_then(|wid| {
                let idx = self.idx_of(wid)?;
                self.windows[idx]
                    .hit_title_button(mouse.x, mouse.y)
                    .map(|btn| (wid, btn))
            });
            if self.title_hover.set(new_title_hover, tick) {
                dirty = true;
            }

            let new_client_win = topmost_hit.and_then(|wid| {
                let idx = self.idx_of(wid)?;
                let client = self.windows[idx].client_rect();
                if client.contains(mouse.x, mouse.y) {
                    Some(wid)
                } else {
                    None
                }
            });

            // Send hover-leave to previously hovered window when pointer leaves its client area.
            if let Some(prev_wid) = self.hovered_client_win {
                if Some(prev_wid) != new_client_win {
                    if let Some(pidx) = self.idx_of(prev_wid) {
                        let pwin = &mut self.windows[pidx];
                        if !pwin.win_state.is_minimized() {
                            let client = pwin.client_rect();
                            let ev = AppMouseEvent {
                                x: -10_000,
                                y: -10_000,
                                client_w: client.w,
                                client_h: client.h,
                                left_pressed: false,
                                left_held: false,
                                left_released: false,
                                right_pressed: false,
                                scroll_y: 0,
                            };
                            let mut ctx = AppContext::new(prev_wid);
                            if pwin.app.onMouse(&mut ctx, ev) {
                                dirty = true;
                            }
                            pwin.apply_ctx_updates(&mut ctx, &mut actions);
                        }
                    }
                }
            }
            self.hovered_client_win = new_client_win;

            if let Some(wid) = new_client_win {
                if let Some(idx) = self.idx_of(wid) {
                    let win = &mut self.windows[idx];
                    let client = win.client_rect();
                    let ev = AppMouseEvent {
                        x: mouse.x - client.x,
                        y: mouse.y - client.y,
                        client_w: client.w,
                        client_h: client.h,
                        left_pressed: false,
                        left_held: false,
                        left_released: false,
                        right_pressed: false,
                        scroll_y: mouse.scroll_y,
                    };
                    let mut ctx = AppContext::new(wid);
                    if win.app.onMouse(&mut ctx, ev) {
                        dirty = true;
                    }
                    win.apply_ctx_updates(&mut ctx, &mut actions);
                }
            }

            return (dirty || !actions.is_empty(), topmost_hit.is_some(), actions);
        }

        // 2. Hit-test visible windows on the active workspace from front to back (including 2px resize halo).
        let mut hit_id: Option<(WindowId, Option<ResizeEdge>)> = None;
        for &wid in self.z_order.iter().rev() {
            let Some(idx) = self.idx_of(wid) else {
                continue;
            };
            let win = &self.windows[idx];
            if win.workspace != self.active_workspace || win.win_state.is_minimized() {
                continue;
            }
            if let Some(edge) = win.hit_resize_edge(mouse.x, mouse.y) {
                hit_id = Some((wid, Some(edge)));
                break;
            }
            if win.rect.contains(mouse.x, mouse.y) {
                hit_id = Some((wid, None));
                break;
            }
        }

        let Some((wid, maybe_edge)) = hit_id else {
            return (false, false, actions);
        };

        let Some(initial_idx) = self.idx_of(wid) else {
            return (false, true, actions);
        };

        // Handle Minimize (`—`) and Close (`×`) before `focus_window` so minimizing/closing
        // a background window does not steal focus from the currently active surface/window!
        if just_pressed && maybe_edge.is_none() {
            match self.windows[initial_idx].hit_title_button(mouse.x, mouse.y) {
                Some(TitleButton::Minimize) => {
                    actions.extend(self.minimize_window(wid, work_area));
                    return (true, true, actions);
                }
                Some(TitleButton::Close) => {
                    actions.extend(self.close_window(wid, work_area));
                    return (true, true, actions);
                }
                _ => {}
            }
        }

        // Focus clicked window (`onResume`) before handling Maximize, Move, Resize, or Client click.
        actions.extend(self.focus_window(wid, work_area));

        let Some(idx) = self.idx_of(wid) else {
            return (true, true, actions);
        };

        if just_pressed {
            // 3a. 8-way edge/corner resize start.
            if let Some(edge) = maybe_edge {
                let start_rect = self.windows[idx].rect;
                self.drag_op = Some(DragOperation::Resize {
                    id: wid,
                    edge,
                    start_mx: mouse.x,
                    start_my: mouse.y,
                    start_rect,
                });
                return (true, true, actions);
            }

            // 3b. Maximize / Restore (`□`) button.
            if self.windows[idx].hit_title_button(mouse.x, mouse.y)
                == Some(TitleButton::MaximizeRestore)
            {
                actions.extend(self.toggle_maximize_window(wid, work_area));
                return (true, true, actions);
            }

            // 3c. Title-bar double-click maximize OR drag move start (disabled for borderless & CSD windows).
            if !self.windows[idx].borderless && !self.windows[idx].hide_titlebar {
                let win_rect = self.windows[idx].rect;
                if mouse.y < win_rect.y + TITLE_BAR_H {
                    if let Some((prev_id, prev_tick)) = self.last_title_click {
                        if prev_id == wid && tick.saturating_sub(prev_tick) <= DOUBLE_CLICK_TICKS {
                            self.last_title_click = None;
                            actions.extend(self.toggle_maximize_window(wid, work_area));
                            return (true, true, actions);
                        }
                    }
                    self.last_title_click = Some((wid, tick));
                    self.drag_op = Some(DragOperation::Move {
                        id: wid,
                        grab_dx: mouse.x - win_rect.x,
                        grab_dy: mouse.y - win_rect.y,
                        start_mx: mouse.x,
                        start_my: mouse.y,
                    });
                    return (true, true, actions);
                }
            }
        }

        // 3d. Phase 17C: Right-clicking any window titlebar opens Window Actions Context Menu
        //     (Snap Left/Right, Maximize/Restore, Always on Top, Move to Workspace 1-4, Close).
        if just_right_pressed
            && maybe_edge.is_none()
            && !self.windows[idx].borderless
            && !self.windows[idx].hide_titlebar
        {
            let win_rect = self.windows[idx].rect;
            if mouse.y < win_rect.y + TITLE_BAR_H {
                self.pending_title_ctx_menu = Some((wid, mouse.x, mouse.y));
                return (true, true, actions);
            }
        }

        // 4. Client-area click delivered via `DesktopApp::onMouse`.
        let win = &mut self.windows[idx];
        let client = win.client_rect();
        if client.contains(mouse.x, mouse.y) {
            if just_pressed {
                self.client_capture = Some(wid);
            }
            let ev = AppMouseEvent {
                x: mouse.x - client.x,
                y: mouse.y - client.y,
                client_w: client.w,
                client_h: client.h,
                left_pressed: just_pressed,
                left_held: mouse.left,
                left_released: false,
                right_pressed: just_right_pressed,
                scroll_y: mouse.scroll_y,
            };
            let mut ctx = AppContext::new(wid);
            let _ = win.app.onMouse(&mut ctx, ev);
            win.apply_ctx_updates(&mut ctx, &mut actions);
        }

        (true, true, actions)
    }

    /// Returns the latest cached live thumbnail snapshot for `id` (preserved even when minimized).
    pub fn preview_thumbnail(&self, id: WindowId) -> Option<&ImageBuffer> {
        let idx = self.idx_of(id)?;
        self.windows[idx].preview_thumb.as_ref()
    }

    /// Renders all visible windows in back-to-front `z_order`, refreshing unobstructed live
    /// thumbnails for dockbar hover previews before front windows occlude them, then draws ghosts.
    pub fn render_windows(
        &mut self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        tick: u64,
        preview_targets: &[WindowId],
    ) {
        let focused = self.focused_window_id();
        let dragged_wid = match self.drag_op {
            Some(DragOperation::Move { id, .. }) => Some(id),
            _ => None,
        };
        let z_len = self.z_order.len();
        for zi in 0..z_len {
            let wid = self.z_order[zi];
            let Some(idx) = self.idx_of(wid) else {
                continue;
            };
            if self.windows[idx].workspace != self.active_workspace
                || self.windows[idx].win_state.is_minimized()
            {
                continue;
            }
            if let Some(ex) = self.exclude_render_app {
                if self.windows[idx].app.app_id() == ex {
                    continue;
                }
            }
            // Draw glowing translucent Snap Preview right behind the actively dragged window!
            if dragged_wid == Some(wid) {
                self.render_snap_preview(comp, theme, tick);
            }
            let is_focused = focused == Some(wid);
            self.render_single_window(comp, theme, &self.windows[idx], is_focused, tick);

            // Capture unobstructed live thumbnail right after drawing `win` (before front windows cover it).
            let win = &mut self.windows[idx];
            let settled =
                !win.rect_tween.is_active(tick) && !win.opacity_tween.is_active(tick);
            let is_previewed = preview_targets.contains(&wid);
            let needs_capture = win.preview_thumb.is_none()
                || (is_previewed && tick.saturating_sub(win.preview_tick) >= 15)
                || (is_focused && tick.saturating_sub(win.preview_tick) >= 60);
            if settled && needs_capture {
                if let Some(thumb) = comp.capture_thumbnail(win.rect, 212, 124) {
                    win.preview_thumb = Some(thumb);
                    win.preview_tick = tick;
                }
            }
        }

        for ghost in &self.ghosts {
            self.render_ghost(comp, theme, ghost, tick);
        }
    }

    fn render_snap_preview(&self, comp: &mut Compositor, theme: &ArtanTheme, tick: u64) {
        let a = self.snap_preview_alpha.value(tick).clamp(0, 255) as u8;
        if a <= 6 {
            return;
        }
        let r = self.snap_preview_tween.value(tick);
        if r.w < 32 || r.h < 32 {
            return;
        }
        let fill_a = modulate_alpha(if theme.is_light() { 58 } else { 44 }, a);
        let rim_a = modulate_alpha(220, a);
        comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 12, theme.accent, fill_a);
        comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, 12, theme.accent, rim_a);
        if r.w > 8 && r.h > 8 {
            comp.stroke_rounded_rect_alpha(
                r.x + 1,
                r.y + 1,
                r.w - 2,
                r.h - 2,
                11,
                theme.border_active,
                modulate_alpha(120, a),
            );
        }
    }

    fn render_ghost(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        ghost: &WindowGhost,
        tick: u64,
    ) {
        let op_i32 = ghost.opacity_tween.value(tick).clamp(0, 255);
        if op_i32 <= 6 {
            return;
        }
        let op = op_i32 as u8;
        let r = ghost.rect_tween.value(tick);
        if r.w < 24 || r.h < 18 {
            return;
        }

        let border = if ghost.was_focused {
            theme.border_active
        } else {
            theme.border_inactive
        };
        let mut glass =
            GlassStyle::window_frame(theme.surface, border, ghost.was_focused, theme.is_light());
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

        let title_h = TITLE_BAR_H.min(r.h - 2).max(4);
        let (title_top, title_bot, caption_fg) = if ghost.was_focused {
            (
                theme.accent,
                scale_color(theme.accent, 3, 4),
                RgbColor::new(255, 255, 255),
            )
        } else {
            (
                theme.title_inactive,
                scale_color(theme.title_inactive, 19, 20),
                theme.title_inactive_text,
            )
        };

        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);
        comp.fill_top_rounded_gradient(
            r.x + 1,
            r.y + 1,
            (r.w - 2).max(2),
            title_h,
            (glass.corner_radius - 1).max(0),
            title_top,
            title_bot,
            modulate_alpha(220, op),
        );
        if op >= 96 && r.w > 72 && title_h >= 20 {
            comp.draw_text_clipped(
                r.x + 12,
                r.y + ((title_h - 16) / 2).max(4),
                &ghost.title,
                caption_fg,
                (r.w - 32).max(16),
            );
        }
    }

    fn render_single_window(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        win: &Window,
        is_focused: bool,
        tick: u64,
    ) {
        let op = win.opacity_tween.value(tick).clamp(0, 255) as u8;
        if op <= 4 {
            return;
        }

        let r = win.rect_tween.value(tick);
        let f_blend = win.focus_tween.value(tick).clamp(0, 256);

        // Edge-to-edge F11 Fullscreen: zero shadow, zero titlebar, zero rounded corners.
        if win.win_state.is_fullscreen() && !win.rect_tween.is_active(tick) {
            comp.fill_rect(r.x, r.y, r.w, r.h, theme.canvas);
            win.app.onRender(comp, theme, r, is_focused, tick);
            return;
        }

        // Borderless floating panel/toolbar window (e.g. Top Floating Artan Capture Bar).
        if win.borderless {
            let mut pill_glass =
                GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
            pill_glass.corner_radius = 16;
            pill_glass.tint_alpha = modulate_alpha(if theme.is_light() { 236 } else { 224 }, op);
            pill_glass.border_alpha = modulate_alpha(150, op);
            pill_glass.highlight_alpha = modulate_alpha(pill_glass.highlight_alpha, op);

            comp.draw_soft_shadow(
                r.x,
                r.y,
                r.w,
                r.h,
                pill_glass.corner_radius,
                14,
                modulate_alpha(theme.shadow_focused, op),
            );
            comp.draw_glass_surface(r.x, r.y, r.w, r.h, pill_glass);
            if op >= 80 && r.w >= 48 && r.h >= 24 {
                win.app.onRender(comp, theme, r, is_focused, tick);
            }
            return;
        }

        let fx = effects::config();
        let border = blend_rgb(theme.border_inactive, theme.border_active, f_blend);
        let mut glass =
            GlassStyle::window_frame(theme.surface, border, is_focused, theme.is_light());
        if win.win_state.is_maximized() && !win.rect_tween.is_active(tick) {
            glass.corner_radius = 0;
        }
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

        // 1. Multi-ring soft drop shadow with smooth focus-interpolated depth.
        if !win.win_state.is_maximized() || win.rect_tween.is_active(tick) {
            let base_sh = theme.shadow_unfocused as i32
                + (((theme.shadow_focused as i32 - theme.shadow_unfocused as i32) * f_blend) >> 8);
            comp.draw_soft_shadow(
                r.x,
                r.y,
                r.w,
                r.h,
                glass.corner_radius,
                fx.shadow_spread as i32,
                modulate_alpha(base_sh.clamp(0, 255) as u8, op),
            );
        }

        // 2. Frosted backdrop blur + translucent glass surface + specular border.
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        // Phase 19A Client-Side Decorations (CSD): app draws its own custom header/tabs across full interior.
        if win.hide_titlebar {
            if op >= 96 && r.h >= 40 && r.w >= 140 {
                let client = if win.win_state.is_maximized() && !win.rect_tween.is_active(tick) {
                    r
                } else {
                    Rect::new(r.x + 1, r.y + 1, (r.w - 2).max(1), (r.h - 2).max(1))
                };
                win.app.onRender(comp, theme, client, is_focused, tick);
            }
            if f_blend > 24 && op >= 96 && (!win.win_state.is_maximized() || win.rect_tween.is_active(tick)) {
                let a = modulate_alpha(((f_blend * 145) >> 8).min(255) as u8, op);
                comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, glass.corner_radius, theme.border_active, a);
            }
            return;
        }

        // 3. Seamless Artan unified frosted header (`44px`) blending cleanly into window surface (zero inset seam).
        let header_top = blend_rgb(
            theme.title_inactive,
            if theme.is_light() {
                RgbColor::new(248, 250, 254)
            } else {
                RgbColor::new(25, 31, 48)
            },
            f_blend,
        );
        let header_bot = theme.surface;
        let title_alpha = modulate_alpha((76 + ((36 * f_blend) >> 8)) as u8, op);
        let caption_fg = blend_rgb(theme.title_inactive_text, theme.text_primary, f_blend);

        let bar_h = TITLE_BAR_H.min((r.h - 2).max(4));
        comp.fill_top_rounded_gradient(
            r.x + 1,
            r.y + 1,
            (r.w - 2).max(2),
            bar_h,
            (glass.corner_radius - 1).max(0),
            header_top,
            header_bot,
            title_alpha,
        );

        if op >= 80 && r.h >= TITLE_BAR_H + 16 && r.w >= 120 {
            // 4. Far-left Application Icon (Phase 8) + Crisp Window Title Caption.
            icons::draw_app_icon(
                comp,
                theme,
                win.app.app_icon(),
                r.x + 12,
                r.y + 12,
                20,
                op,
            );
            let max_title_w = if win.always_on_top {
                (r.w - 196).max(24)
            } else {
                (r.w - 152).max(24)
            };
            comp.draw_text_clipped(r.x + 40, r.y + 14, &win.title, caption_fg, max_title_w);

            // Phase 17C: Compact cyan Always-on-Top indicator pill beside window controls.
            if win.always_on_top && r.w >= 220 {
                let pin_r = Rect::new(r.right() - 148, r.y + 12, 34, 20);
                comp.fill_rounded_rect_alpha(
                    pin_r.x,
                    pin_r.y,
                    pin_r.w,
                    pin_r.h,
                    10,
                    theme.accent,
                    modulate_alpha(48, op),
                );
                comp.stroke_rounded_rect_alpha(
                    pin_r.x,
                    pin_r.y,
                    pin_r.w,
                    pin_r.h,
                    10,
                    theme.accent,
                    modulate_alpha(175, op),
                );
                let pw = Compositor::measure_text_px("PIN");
                comp.draw_text_clipped(
                    pin_r.x + (pin_r.w - pw) / 2,
                    pin_r.y + 2,
                    "PIN",
                    theme.accent,
                    pin_r.w - 4,
                );
            }

            // 5. Minimalist Artan borderless vector window controls (`—`, `□`, `×`) with smooth hover fade.
            let ctl_fg = blend_rgb(theme.text_muted, theme.text_primary, f_blend);
            let hov_fg_std = if theme.is_light() {
                theme.accent
            } else {
                RgbColor::new(255, 255, 255)
            };
            let btn_hov_max_a = if theme.is_light() { 210u8 } else { 195u8 };

            let min_r = Window::min_btn_for(r);
            let min_t = self.title_hover.strength((win.id, TitleButton::Minimize), tick);
            if min_t > 4 {
                comp.fill_rounded_rect_alpha(
                    min_r.x,
                    min_r.y,
                    min_r.w,
                    min_r.h,
                    8,
                    theme.surface_alt,
                    modulate_alpha(lerp_u8(0, btn_hov_max_a, min_t), op),
                );
            }
            let min_fg = blend_rgb_u8(ctl_fg, hov_fg_std, min_t);
            comp.fill_rect(min_r.x + 9, min_r.y + 14, 10, if min_t >= 128 { 2 } else { 1 }, min_fg);

            let max_r = Window::max_btn_for(r);
            let max_t = self
                .title_hover
                .strength((win.id, TitleButton::MaximizeRestore), tick);
            if max_t > 4 {
                comp.fill_rounded_rect_alpha(
                    max_r.x,
                    max_r.y,
                    max_r.w,
                    max_r.h,
                    8,
                    theme.surface_alt,
                    modulate_alpha(lerp_u8(0, btn_hov_max_a, max_t), op),
                );
            }
            let max_fg = blend_rgb_u8(ctl_fg, hov_fg_std, max_t);
            if win.win_state.is_maximized() {
                comp.stroke_rect(max_r.x + 10, max_r.y + 8, 8, 8, theme.accent);
                comp.stroke_rect(max_r.x + 8, max_r.y + 10, 8, 8, max_fg);
            } else {
                comp.stroke_rect(max_r.x + 9, max_r.y + 9, 10, 10, max_fg);
            }

            let cls_r = Window::close_btn_for(r);
            let cls_t = self.title_hover.strength((win.id, TitleButton::Close), tick);
            if cls_t > 4 {
                comp.fill_rounded_rect_alpha(
                    cls_r.x,
                    cls_r.y,
                    cls_r.w,
                    cls_r.h,
                    8,
                    theme.danger_red,
                    modulate_alpha(lerp_u8(0, 232, cls_t), op),
                );
            }
            let base_close_fg = blend_rgb(ctl_fg, RgbColor::new(248, 113, 113), f_blend / 3);
            let close_fg = blend_rgb_u8(base_close_fg, RgbColor::new(255, 255, 255), cls_t);
            for i in 0..8 {
                comp.fill_rect(cls_r.x + 10 + i, cls_r.y + 10 + i, 1, 2, close_fg);
                comp.fill_rect(cls_r.x + 17 - i, cls_r.y + 10 + i, 1, 2, close_fg);
            }
        }

        // 6. Render hosted application's client area inside animated `r` once sufficiently unfurled.
        if op >= 110 && r.h >= TITLE_BAR_H + 56 && r.w >= 180 {
            let client = Window::client_rect_for(r);
            win.app.onRender(comp, theme, client, is_focused, tick);
        }

        // 7. Subtle refined Artan accent rim on focused window (clean, calm, zero heavy neon box).
        if f_blend > 24 && op >= 96 && (!win.win_state.is_maximized() || win.rect_tween.is_active(tick)) {
            let a = modulate_alpha(((f_blend * 145) >> 8).min(255) as u8, op);
            comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, glass.corner_radius, theme.border_active, a);
        }
    }
}
