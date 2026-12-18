//! # Artan UI Desktop Workspace Surface (`kernel/src/ui/surface.rs`)
//!
//! Represents the interactive desktop workspace layer (`Layer 1`) rendered directly
//! above the wallpaper (`Layer 0`) and strictly underneath floating windows (`Layer 2`)
//! and system panels (`Layer 3`).
//!
//! ## Phase 8B Capabilities
//! - **Desktop Shortcuts (`DesktopShortcut`):** Grid-snapped (`86x90`) draggable icons
//!   rendered with the Artan UI Icon Pack, persisted in `/Data/Artan/desktop_icons.cfg`.
//! - **Rubber-Band Marquee Selection:** Left-dragging on empty desktop space draws a
//!   translucent cobalt selection rectangle and multi-selects intersecting shortcuts.
//! - **Double-Click & Keyboard Launch:** Double-clicking any shortcut or pressing `Enter`
//!   while focused opens all selected applications.

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::{keyboard::KEY_DELETE, mouse::MouseState, timer};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::serial_println;
use crate::ui::animation::{lerp_u8, HoverTransition};
use crate::ui::compositor::Compositor;
use crate::ui::icons::{self, AppIcon, IconId};
use crate::ui::lifecycle::{BuiltinAppKind, DesktopAction, WindowId};
use crate::ui::theme::{ArtanTheme, Rect};

/// Width of a single desktop shortcut grid cell in pixels.
pub const DESKTOP_CELL_W: i32 = 86;

/// Height of a single desktop shortcut grid cell in pixels.
pub const DESKTOP_CELL_H: i32 = 90;

/// Horizontal & vertical outer margin around the desktop icon grid inside `WorkArea`.
pub const DESKTOP_GRID_PAD: i32 = 16;

/// Persistent storage file for fallback desktop shortcut positions.
const DESKTOP_ICONS_PATH: &str = crate::constants::PATH.CFG.DESKTOP_ICONS;

const DOUBLE_CLICK_TICKS: u64 = 40;

/// Identifies which surface currently owns active user input focus across the desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    /// The desktop background workspace holds focus; all open application windows are unfocused (`Paused`).
    Desktop,
    /// A specific non-minimized application window holds focus (`Resumed`).
    Window(WindowId),
}

/// Target launched when a desktop shortcut is activated.
#[derive(Debug, Clone)]
pub enum ShortcutTarget {
    Builtin(BuiltinAppKind),
    ArtApp { path: String, args: String },
}

/// Single draggable shortcut anchored to a `(col, row)` grid cell on the desktop.
#[derive(Clone)]
pub struct DesktopShortcut {
    pub id: String,
    pub label: String,
    /// Optional `.artloc` translation key (e.g. `"shortcut.files"`) resolved live on render.
    pub label_key: Option<String>,
    pub icon: AppIcon,
    pub target: ShortcutTarget,
    pub col: usize,
    pub row: usize,
    pub selected: bool,
}

impl DesktopShortcut {
    /// Resolves the live display label for this shortcut in the active system language.
    ///
    /// Priority:
    /// 1. Explicit `label_key` resolved from `/System/Languages/<active>.artloc`
    /// 2. `.artapp` package's localized manifest (`name_key`) or embedded `LOCALES` (`app.name`)
    /// 3. Static fallback `self.label`
    pub fn display_label(&self) -> String {
        if let Some(ref key) = self.label_key {
            return crate::i18n::tr(key, &self.label);
        }
        if let ShortcutTarget::ArtApp { ref path, .. } = self.target {
            if let Some(loc_name) = crate::task::artapp::localized_name_for_path(path) {
                return loc_name;
            }
        }
        self.label.clone()
    }

    fn to_action(&self) -> DesktopAction {
        match &self.target {
            ShortcutTarget::Builtin(kind) => DesktopAction::SpawnApp(*kind),
            ShortcutTarget::ArtApp { path, args } => DesktopAction::LaunchArtApp {
                path: path.clone(),
                args: args.clone(),
            },
        }
    }
}

/// Ongoing pointer drag gesture on `Layer 1`.
enum DesktopDrag {
    /// Rubber-band marquee selection rectangle starting at `(x0, y0)`.
    Marquee { x0: i32, y0: i32, x1: i32, y1: i32 },
    /// Dragging one or more selected shortcuts together as a group.
    MoveIcons {
        anchor_idx: usize,
        indices: Vec<usize>,
        start_mx: i32,
        start_my: i32,
        mx: i32,
        my: i32,
        moved: bool,
        collapse_on_release: bool,
    },
}

/// Interactive desktop surface managing workspace focus, shortcuts, marquee selection, and persistence.
pub struct DesktopSurface {
    work_area: Rect,
    focused: bool,
    shortcuts: Vec<DesktopShortcut>,
    drag: Option<DesktopDrag>,
    last_click: Option<(usize, u64)>,
    hover: HoverTransition<usize>,
}

impl DesktopSurface {
    /// Creates a new `DesktopSurface` spanning `work_area` and restores saved shortcuts.
    pub fn new(work_area: Rect) -> Self {
        let mut s = Self {
            work_area,
            focused: false,
            shortcuts: Self::default_shortcuts(),
            drag: None,
            last_click: None,
            hover: HoverTransition::new(8, 11),
        };
        s.load_positions();
        s
    }

    /// Clears shortcut hover highlight smoothly (e.g. when pointer moves onto a window, panel, or popup).
    pub fn clear_hover(&mut self) -> bool {
        self.hover.clear(timer::ticks())
    }

    /// Returns `true` while any desktop shortcut hover fade/lift tween is active.
    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.hover.is_active(now_tick)
    }

    fn default_shortcuts() -> Vec<DesktopShortcut> {
        vec![
            DesktopShortcut {
                id: String::from("terminal"),
                label: String::from("Terminal"),
                label_key: Some(String::from("shortcut.terminal")),
                icon: BuiltinAppKind::Terminal.icon(),
                target: ShortcutTarget::Builtin(BuiltinAppKind::Terminal),
                col: 0,
                row: 0,
                selected: false,
            },
            DesktopShortcut {
                id: String::from("filemanager"),
                label: String::from("Files"),
                label_key: Some(String::from("shortcut.files")),
                icon: BuiltinAppKind::FileManager.icon(),
                target: ShortcutTarget::Builtin(BuiltinAppKind::FileManager),
                col: 0,
                row: 1,
                selected: false,
            },
            DesktopShortcut {
                id: String::from("monitor"),
                label: String::from("Monitor"),
                label_key: Some(String::from("shortcut.monitor")),
                icon: BuiltinAppKind::SystemMonitor.icon(),
                target: ShortcutTarget::Builtin(BuiltinAppKind::SystemMonitor),
                col: 0,
                row: 2,
                selected: false,
            },
            DesktopShortcut {
                id: String::from("settings"),
                label: String::from("Settings"),
                label_key: Some(String::from("shortcut.settings")),
                icon: BuiltinAppKind::Appearance.icon(),
                target: ShortcutTarget::Builtin(BuiltinAppKind::Appearance),
                col: 0,
                row: 3,
                selected: false,
            },
            DesktopShortcut {
                id: String::from("uikit"),
                label: String::from("Artan UI"),
                label_key: Some(String::from("shortcut.uikit")),
                icon: BuiltinAppKind::UiKitDemo.icon(),
                target: ShortcutTarget::Builtin(BuiltinAppKind::UiKitDemo),
                col: 0,
                row: 4,
                selected: false,
            },
            DesktopShortcut {
                id: String::from("notes"),
                label: String::from("Notes"),
                label_key: Some(String::from("shortcut.notes")),
                icon: AppIcon::Pack(IconId::Notes),
                target: ShortcutTarget::ArtApp {
                    path: String::from("/Artan/Apps/note.artapp"),
                    args: String::new(),
                },
                col: 1,
                row: 0,
                selected: false,
            },
            DesktopShortcut {
                id: String::from("devices"),
                label: String::from("Devices"),
                label_key: Some(String::from("shortcut.devices")),
                icon: BuiltinAppKind::DeviceManager.icon(),
                target: ShortcutTarget::Builtin(BuiltinAppKind::DeviceManager),
                col: 1,
                row: 1,
                selected: false,
            },
        ]
    }

    /// Adds (or updates) a desktop shortcut for a newly installed `.artapp` application.
    pub fn add_artapp_shortcut(&mut self, id: String, label: String, icon: AppIcon, path: String) {
        if let Some(existing) = self.shortcuts.iter_mut().find(|s| s.id == id) {
            existing.label = label;
            existing.label_key = None;
            existing.icon = icon;
            existing.target = ShortcutTarget::ArtApp {
                path,
                args: String::new(),
            };
            return;
        }
        let (cols, rows) = self.grid_dimensions();
        let mut target_cell = (0usize, 0usize);
        'outer: for c in 0..cols.max(1) {
            for r in 0..rows.max(1) {
                if !self.shortcuts.iter().any(|s| s.col == c && s.row == r) {
                    target_cell = (c, r);
                    break 'outer;
                }
            }
        }
        self.shortcuts.push(DesktopShortcut {
            id,
            label,
            label_key: None,
            icon,
            target: ShortcutTarget::ArtApp {
                path,
                args: String::new(),
            },
            col: target_cell.0,
            row: target_cell.1,
            selected: false,
        });
        self.save_positions();
    }

    fn active_user_icons_path() -> String {
        let user = crate::security::active_user();
        format!("/Artan/Users/{}/desktop_icons.cfg", user.username)
    }

    fn load_positions(&mut self) {
        let user_path = Self::active_user_icons_path();
        let bytes = fs::read_file(&user_path).or_else(|_| fs::read_file(DESKTOP_ICONS_PATH));
        if let Ok(bytes) = bytes {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                let (cols, rows) = self.grid_dimensions();
                for line in txt.lines() {
                    let parts: Vec<&str> = line.trim().split(',').collect();
                    if parts.len() == 3 {
                        if let (Ok(c), Ok(r)) = (parts[1].parse::<usize>(), parts[2].parse::<usize>()) {
                            if let Some(sc) = self.shortcuts.iter_mut().find(|s| s.id == parts[0]) {
                                sc.col = c.min(cols.saturating_sub(1));
                                sc.row = r.min(rows.saturating_sub(1));
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn save_positions(&self) {
        let mut out = String::new();
        for sc in &self.shortcuts {
            out.push_str(&format!("{},{},{}\n", sc.id, sc.col, sc.row));
        }
        let user_path = Self::active_user_icons_path();
        let _ = fs::write_file(&user_path, out.as_bytes());
        if crate::security::can_write_system() {
            let _ = fs::write_file(DESKTOP_ICONS_PATH, out.as_bytes());
        }
    }

    /// Reloads desktop shortcut layout cleanly for the newly signed-in user session.
    pub fn reload_for_active_user(&mut self) {
        self.drag = None;
        self.last_click = None;
        self.hover.snap_clear();
        self.shortcuts = Self::default_shortcuts();
        self.load_positions();
    }

    /// Resets and tidies all desktop shortcuts into column-major grid order.
    pub fn reset_shortcuts(&mut self) {
        self.shortcuts = Self::default_shortcuts();
        self.save_positions();
    }

    /// Returns `true` if any shortcut is currently selected.
    pub fn has_selection(&self) -> bool {
        self.shortcuts.iter().any(|s| s.selected)
    }

    /// Launches all currently selected desktop shortcuts.
    pub fn launch_selected(&self) -> Vec<DesktopAction> {
        let mut out = Vec::new();
        for sc in &self.shortcuts {
            if sc.selected {
                out.push(sc.to_action());
            }
        }
        out
    }

    /// Returns `true` while a marquee drag or icon drag is active.
    #[inline]
    pub const fn is_pointer_captured(&self) -> bool {
        self.drag.is_some()
    }

    /// Updates usable workspace bounds whenever [`crate::ui::panel::PanelMode`] changes.
    pub fn onWorkAreaChanged(&mut self, work_area: Rect) {
        self.work_area = work_area;
        let (cols, rows) = self.grid_dimensions();
        for sc in &mut self.shortcuts {
            sc.col = sc.col.min(cols.saturating_sub(1));
            sc.row = sc.row.min(rows.saturating_sub(1));
        }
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
            self.drag = None;
            for sc in &mut self.shortcuts {
                sc.selected = false;
            }
            serial_println!("[DESKTOP] Workspace surface lost focus.");
        }
    }

    /// Computes how many `(columns, rows)` of shortcut cells fit inside the active `WorkArea`.
    pub fn grid_dimensions(&self) -> (usize, usize) {
        let usable_w = (self.work_area.w - DESKTOP_GRID_PAD * 2).max(DESKTOP_CELL_W);
        let usable_h = (self.work_area.h - DESKTOP_GRID_PAD * 2).max(DESKTOP_CELL_H);
        (
            (usable_w / DESKTOP_CELL_W).max(1) as usize,
            (usable_h / DESKTOP_CELL_H).max(1) as usize,
        )
    }

    /// Maps a `(col, row)` grid slot to its screen `Rect` inside `WorkArea`.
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

    /// Maps screen coordinates `(mx, my)` to a clamped desktop shortcut `(col, row)` cell.
    pub fn cell_at_clamped(&self, mx: i32, my: i32) -> (usize, usize) {
        let (cols, rows) = self.grid_dimensions();
        let rel_x = (mx - (self.work_area.x + DESKTOP_GRID_PAD)).max(0);
        let rel_y = (my - (self.work_area.y + DESKTOP_GRID_PAD)).max(0);
        let col = ((rel_x / DESKTOP_CELL_W) as usize).min(cols.saturating_sub(1));
        let row = ((rel_y / DESKTOP_CELL_H) as usize).min(rows.saturating_sub(1));
        (col, row)
    }

    /// Finds the nearest unoccupied grid slot to `(pref_c, pref_r)` avoiding `occupied`.
    fn find_nearest_free_cell(
        cols: usize,
        rows: usize,
        pref_c: usize,
        pref_r: usize,
        occupied: &[(usize, usize)],
    ) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize, usize)> = None;
        for c in 0..cols {
            for r in 0..rows {
                if occupied.contains(&(c, r)) {
                    continue;
                }
                let dist = c.abs_diff(pref_c) + r.abs_diff(pref_r);
                if best.is_none_or(|(_, _, bd)| dist < bd) {
                    best = Some((c, r, dist));
                }
            }
        }
        best.map(|(c, r, _)| (c, r))
    }

    /// Finds the shortcut index whose visual tile contains `(mx, my)`.
    pub fn shortcut_at(&self, mx: i32, my: i32) -> Option<usize> {
        for (i, sc) in self.shortcuts.iter().enumerate() {
            if self.cell_rect(sc.col, sc.row).inset(4, 4).contains(mx, my) {
                return Some(i);
            }
        }
        None
    }

    /// Selects a shortcut on right-click so the context menu operates on it.
    pub fn select_on_right_click(&mut self, mx: i32, my: i32) -> bool {
        if let Some(idx) = self.shortcut_at(mx, my) {
            if !self.shortcuts[idx].selected {
                for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                    sc.selected = i == idx;
                }
            }
            true
        } else {
            false
        }
    }

    fn rects_intersect(a: Rect, b: Rect) -> bool {
        a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
    }

    fn marquee_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        let lx = x0.min(x1);
        let ty = y0.min(y1);
        Rect::new(lx, ty, (x0.max(x1) - lx).max(1), (y0.max(y1) - ty).max(1))
    }

    /// Processes mouse presses, shortcut drags, marquee selection, and double-clicks.
    pub fn onMouse(
        &mut self,
        mouse: MouseState,
        just_pressed: bool,
        _just_right_pressed: bool,
    ) -> (bool, Vec<DesktopAction>) {
        let cx = mouse.x.clamp(self.work_area.x, self.work_area.right() - 1);
        let cy = mouse.y.clamp(self.work_area.y, self.work_area.bottom() - 1);

        // Button release concludes Marquee or MoveIcons group drag cleanly; idle hover updates highlight.
        if !mouse.left {
            let Some(active_drag) = self.drag.take() else {
                let next_hov = if self.work_area.contains(mouse.x, mouse.y) {
                    self.shortcut_at(mouse.x, mouse.y)
                } else {
                    None
                };
                if self.hover.set(next_hov, timer::ticks()) {
                    return (true, Vec::new());
                }
                return (false, Vec::new());
            };
            match active_drag {
                DesktopDrag::Marquee { .. } => return (true, Vec::new()),
                DesktopDrag::MoveIcons {
                    anchor_idx,
                    indices,
                    mx,
                    my,
                    moved,
                    collapse_on_release,
                    ..
                } => {
                    if !moved {
                        if collapse_on_release {
                            for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                                sc.selected = i == anchor_idx;
                            }
                        }
                        return (true, Vec::new());
                    }

                    if anchor_idx < self.shortcuts.len() && !indices.is_empty() {
                        let (cols, rows) = self.grid_dimensions();
                        let max_c = cols.saturating_sub(1) as i32;
                        let max_r = rows.saturating_sub(1) as i32;

                        let (drop_c, drop_r) = self.cell_at_clamped(mx, my);
                        let mut dcol = (drop_c as i32) - (self.shortcuts[anchor_idx].col as i32);
                        let mut drow = (drop_r as i32) - (self.shortcuts[anchor_idx].row as i32);

                        // Clamp rigid group shift so every selected shortcut remains inside grid bounds.
                        let mut min_c = i32::MAX;
                        let mut max_sc_c = 0i32;
                        let mut min_r = i32::MAX;
                        let mut max_sc_r = 0i32;
                        for &i in &indices {
                            if let Some(sc) = self.shortcuts.get(i) {
                                min_c = min_c.min(sc.col as i32);
                                max_sc_c = max_sc_c.max(sc.col as i32);
                                min_r = min_r.min(sc.row as i32);
                                max_sc_r = max_sc_r.max(sc.row as i32);
                            }
                        }
                        if min_c <= max_sc_c {
                            dcol = dcol.clamp(-min_c, max_c - max_sc_c);
                            drow = drow.clamp(-min_r, max_r - max_sc_r);
                        }

                        if dcol != 0 || drow != 0 {
                            // Collect cells occupied by stationary (non-dragged) shortcuts.
                            let mut occupied: Vec<(usize, usize)> = self
                                .shortcuts
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| !indices.contains(i))
                                .map(|(_, s)| (s.col, s.row))
                                .collect();

                            let mut targets: Vec<(usize, usize, usize)> =
                                Vec::with_capacity(indices.len());
                            for &i in &indices {
                                if let Some(sc) = self.shortcuts.get(i) {
                                    let pref_c = ((sc.col as i32) + dcol).clamp(0, max_c) as usize;
                                    let pref_r = ((sc.row as i32) + drow).clamp(0, max_r) as usize;
                                    let slot = if !occupied.contains(&(pref_c, pref_r)) {
                                        (pref_c, pref_r)
                                    } else {
                                        Self::find_nearest_free_cell(
                                            cols, rows, pref_c, pref_r, &occupied,
                                        )
                                        .unwrap_or((sc.col, sc.row))
                                    };
                                    occupied.push(slot);
                                    targets.push((i, slot.0, slot.1));
                                }
                            }

                            for (i, nc, nr) in targets {
                                if let Some(sc) = self.shortcuts.get_mut(i) {
                                    sc.col = nc;
                                    sc.row = nr;
                                }
                            }
                            self.save_positions();
                        }
                    }
                    return (true, Vec::new());
                }
            }
        }

        if just_pressed {
            let now = timer::ticks();
            if let Some(idx) = self.shortcut_at(cx, cy) {
                let already_selected = self.shortcuts[idx].selected;
                let selected_count = self.shortcuts.iter().filter(|s| s.selected).count();

                // Preserve multi-selection when pressing an already-selected item to drag the whole group!
                let collapse_on_release = already_selected && selected_count > 1;
                if !already_selected {
                    for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                        sc.selected = i == idx;
                    }
                }

                if let Some((prev_idx, prev_tick)) = self.last_click {
                    if prev_idx == idx && now.saturating_sub(prev_tick) <= DOUBLE_CLICK_TICKS {
                        self.last_click = None;
                        self.drag = None;
                        return (true, vec![self.shortcuts[idx].to_action()]);
                    }
                }
                self.last_click = Some((idx, now));

                let indices: Vec<usize> = self
                    .shortcuts
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.selected)
                    .map(|(i, _)| i)
                    .collect();

                self.drag = Some(DesktopDrag::MoveIcons {
                    anchor_idx: idx,
                    indices,
                    start_mx: cx,
                    start_my: cy,
                    mx: cx,
                    my: cy,
                    moved: false,
                    collapse_on_release,
                });
                return (true, Vec::new());
            } else {
                self.last_click = None;
                for sc in &mut self.shortcuts {
                    sc.selected = false;
                }
                self.drag = Some(DesktopDrag::Marquee {
                    x0: cx,
                    y0: cy,
                    x1: cx,
                    y1: cy,
                });
                return (true, Vec::new());
            }
        }

        // Ongoing left-held drag update.
        let mut marquee_box = None;
        let mut dirty = false;
        if let Some(ref mut d) = self.drag {
            match d {
                DesktopDrag::Marquee { x0, y0, x1, y1 } => {
                    if *x1 != cx || *y1 != cy {
                        *x1 = cx;
                        *y1 = cy;
                        marquee_box = Some(Self::marquee_rect(*x0, *y0, *x1, *y1));
                        dirty = true;
                    }
                }
                DesktopDrag::MoveIcons {
                    start_mx,
                    start_my,
                    mx,
                    my,
                    moved,
                    ..
                } => {
                    if (*start_mx - cx).abs() > 4 || (*start_my - cy).abs() > 4 {
                        *moved = true;
                    }
                    if *mx != cx || *my != cy {
                        *mx = cx;
                        *my = cy;
                        dirty = true;
                    }
                }
            }
        }
        if let Some(mbox) = marquee_box {
            for idx in 0..self.shortcuts.len() {
                let cr = self.cell_rect(self.shortcuts[idx].col, self.shortcuts[idx].row).inset(6, 6);
                self.shortcuts[idx].selected = Self::rects_intersect(mbox, cr);
            }
        }

        (dirty, Vec::new())
    }

    /// Handles keyboard input while `FocusTarget::Desktop` is active (`Enter` opens selected, `Esc` clears).
    pub fn onKey(&mut self, ch: char) -> (bool, Vec<DesktopAction>) {
        match ch {
            '\n' => {
                let actions = self.launch_selected();
                (!actions.is_empty(), actions)
            }
            '\x1b' => {
                let mut changed = self.drag.take().is_some();
                for sc in &mut self.shortcuts {
                    if sc.selected {
                        sc.selected = false;
                        changed = true;
                    }
                }
                (changed, Vec::new())
            }
            KEY_DELETE => {
                let before = self.shortcuts.len();
                self.shortcuts.retain(|s| !s.selected);
                if self.shortcuts.len() != before {
                    self.save_positions();
                    return (true, Vec::new());
                }
                (false, Vec::new())
            }
            _ => (false, Vec::new()),
        }
    }

    /// Renders `Layer 1` desktop shortcut icons, drag ghosts, and the live Marquee selection box.
    pub fn onRender(&self, comp: &mut Compositor, theme: &ArtanTheme, tick: u64) {
        for (i, sc) in self.shortcuts.iter().enumerate() {
            let cell = self.cell_rect(sc.col, sc.row).inset(4, 4);
            let being_dragged = matches!(
                &self.drag,
                Some(DesktopDrag::MoveIcons { indices, moved: true, .. }) if indices.contains(&i)
            );
            let alpha = if being_dragged { 110 } else { 255 };
            let hov_t = if being_dragged {
                0
            } else {
                self.hover.strength(i, tick)
            };

            if sc.selected {
                comp.fill_rounded_rect_alpha(cell.x, cell.y, cell.w, cell.h, 12, theme.accent, 68);
            } else if hov_t > 4 {
                let max_a = if theme.is_light() { 112 } else { 118 };
                comp.fill_rounded_rect_alpha(
                    cell.x,
                    cell.y,
                    cell.w,
                    cell.h,
                    12,
                    if theme.is_light() { RgbColor::new(255, 255, 255) } else { theme.surface_alt },
                    lerp_u8(0, max_a, hov_t),
                );
            }

            let icon_sz = 36;
            let icon_lift = ((hov_t as i32 * 2) + 127) / 255;
            let ix = cell.x + (cell.w - icon_sz) / 2;
            let iy = cell.y + 8 - icon_lift;
            icons::draw_app_icon(comp, theme, sc.icon, ix, iy, icon_sz, alpha);

            let label = sc.display_label();
            let tw = Compositor::measure_text_px(&label);
            let tx = cell.x + ((cell.w - tw) / 2).max(4);
            let ty = cell.y + 52;
            // Crisp drop shadow behind floating desktop icon caption (`02-desktop.png` / `04-desktop-double-light.png`)
            comp.draw_text_clipped(tx, ty + 1, &label, RgbColor::new(4, 6, 12), cell.w - 8);
            comp.draw_text_clipped(tx + 1, ty + 1, &label, RgbColor::new(4, 6, 12), cell.w - 8);
            comp.draw_text_clipped(tx, ty, &label, RgbColor::new(250, 252, 255), cell.w - 8);
        }

        // Render active drag ghosts (single or full multi-selection group) OR Marquee rectangle.
        match &self.drag {
            Some(DesktopDrag::MoveIcons {
                indices,
                start_mx,
                start_my,
                mx,
                my,
                moved: true,
                ..
            }) => {
                let dx = *mx - *start_mx;
                let dy = *my - *start_my;
                for &idx in indices {
                    if let Some(sc) = self.shortcuts.get(idx) {
                        let base = self.cell_rect(sc.col, sc.row).inset(4, 4);
                        let gx = base.x + dx;
                        let gy = base.y + dy;
                        comp.fill_rounded_rect_alpha(gx, gy, base.w, base.h, 10, theme.accent, 118);
                        comp.stroke_rounded_rect_alpha(gx, gy, base.w, base.h, 10, theme.border_active, 230);
                        let icon_sz = 32;
                        icons::draw_app_icon(
                            comp,
                            theme,
                            sc.icon,
                            gx + (base.w - icon_sz) / 2,
                            gy + 10,
                            icon_sz,
                            236,
                        );
                        let label = sc.display_label();
                        let tw = Compositor::measure_text_px(&label);
                        let tx = gx + ((base.w - tw) / 2).max(4);
                        comp.draw_text_clipped(
                            tx,
                            gy + 52,
                            &label,
                            RgbColor::new(255, 255, 255),
                            base.w - 8,
                        );
                    }
                }
            }
            Some(DesktopDrag::Marquee { x0, y0, x1, y1 }) => {
                let m = Self::marquee_rect(*x0, *y0, *x1, *y1);
                if m.w > 3 || m.h > 3 {
                    comp.fill_rounded_rect_alpha(m.x, m.y, m.w, m.h, 6, theme.accent, 64);
                    comp.stroke_rounded_rect_alpha(m.x, m.y, m.w, m.h, 6, theme.border_active, 230);
                }
            }
            _ => {}
        }
    }
}
