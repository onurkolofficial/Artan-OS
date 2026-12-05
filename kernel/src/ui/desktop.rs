//! # Artan Vitre Window Manager & Built-In Desktop Apps (`kernel/src/ui/desktop.rs`)
//!
//! Implements the graphical desktop environment of Artan OS:
//! - Loads theme colors dynamically from `/System/ui/Themes/vitre.cfg`.
//! - Renders the top Vitre panel bar with window launcher/switcher pills and live telemetry.
//! - Manages Z-ordered, mouse-draggable, closable/restorable windows with alpha drop shadows.
//! - Hosts three built-in desktop applications:
//!   1. **Artan Terminal:** Scrollable colored shell terminal executing built-ins & Ring 3 ELF64 apps.
//!   2. **Dosya Gezgini (File Explorer):** Click-to-browse Artan OS `/` hierarchy and click-to-run `.elf` apps.
//!   3. **Sistem Izleyici (System Monitor):** Graphical RAM/Heap bars and live scheduler process list.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::arch::syscall;
use crate::drivers::{
    ahci,
    mouse::{self, MouseState},
    timer,
};
use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsDirEntry, VfsNodeKind};
use crate::memory::{heap, pmm};
use crate::shell::{self, ShellSink};
use crate::task;
use crate::ui::compositor::{Compositor, UI_CHAR_W, UI_LINE_H};

/// Height of the top Vitre desktop bar in pixels.
const TOP_BAR_H: i32 = 34;

/// Height of each window's draggable title bar in pixels.
const TITLE_BAR_H: i32 = 28;

/// Maximum scrollback/visible lines retained in the Terminal window buffer.
const MAX_TERM_LINES: usize = 64;

/// Color palette loaded from `/System/ui/Themes/vitre.cfg`.
#[derive(Clone, Copy)]
pub struct VitreTheme {
    pub accent: RgbColor,
    pub surface: RgbColor,
    pub canvas: RgbColor,
    pub border_active: RgbColor,
    pub border_inactive: RgbColor,
    pub title_inactive: RgbColor,
    pub text_primary: RgbColor,
    pub text_muted: RgbColor,
    pub ok_green: RgbColor,
    pub dir_cyan: RgbColor,
    pub warn_amber: RgbColor,
}

impl VitreTheme {
    /// Reads `/System/ui/Themes/vitre.cfg` from VFS and parses `#RRGGBB` keys, falling back to defaults.
    pub fn load_from_vfs() -> Self {
        let mut theme = Self {
            accent: RgbColor::new(31, 111, 235),
            surface: RgbColor::new(22, 27, 36),
            canvas: RgbColor::new(11, 15, 22),
            border_active: RgbColor::new(72, 138, 245),
            border_inactive: RgbColor::new(48, 56, 70),
            title_inactive: RgbColor::new(30, 37, 48),
            text_primary: RgbColor::new(232, 238, 245),
            text_muted: RgbColor::new(142, 154, 170),
            ok_green: RgbColor::new(72, 201, 96),
            dir_cyan: RgbColor::new(88, 172, 255),
            warn_amber: RgbColor::new(235, 168, 52),
        };

        if let Ok(bytes) = fs::read_file("/System/ui/Themes/vitre.cfg") {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                for line in text.lines() {
                    if let Some(hex) = line.strip_prefix("accent=#") {
                        if let Some(c) = parse_hex_rgb(hex.trim()) {
                            theme.accent = c;
                        }
                    } else if let Some(hex) = line.strip_prefix("surface=#") {
                        if let Some(c) = parse_hex_rgb(hex.trim()) {
                            theme.surface = c;
                        }
                    } else if let Some(hex) = line.strip_prefix("canvas=#") {
                        if let Some(c) = parse_hex_rgb(hex.trim()) {
                            theme.canvas = c;
                        }
                    }
                }
            }
        }
        theme
    }
}

fn parse_hex_rgb(hex: &str) -> Option<RgbColor> {
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(RgbColor::new(r, g, b))
}

/// Identifies the built-in application hosted inside a desktop window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    Terminal = 0,
    FileExplorer = 1,
    SystemMonitor = 2,
}

/// Single desktop window descriptor managed by [`VitreDesktop`].
pub struct DesktopWindow {
    pub kind: WindowKind,
    pub title: &'static str,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub visible: bool,
}

/// Colored line inside the `Artan Terminal` window buffer.
struct TermLine {
    text: String,
    color: RgbColor,
}

/// Ring-buffered terminal text model implementing [`ShellSink`].
pub struct TerminalBuffer {
    lines: Vec<TermLine>,
    active_color: RgbColor,
    line_open: bool,
}

impl TerminalBuffer {
    fn new() -> Self {
        let mut tb = Self {
            lines: Vec::with_capacity(MAX_TERM_LINES),
            active_color: RgbColor::new(232, 238, 245),
            line_open: false,
        };
        tb.set_color(RgbColor::new(88, 172, 255));
        tb.write_text("Artan OS Vitre Desktop // Faz 6 Kalici Disk Hazir\n");
        tb.set_color(RgbColor::new(142, 154, 170));
        tb.write_text("Komutlar: help, disk, note Selam, ls /Artan/Users, sysinfo\n");
        tb.set_color(RgbColor::new(232, 238, 245));
        tb
    }

    fn trim_history(&mut self) {
        while self.lines.len() > MAX_TERM_LINES {
            self.lines.remove(0);
        }
    }
}

impl ShellSink for TerminalBuffer {
    fn set_color(&mut self, fg: RgbColor) {
        self.active_color = fg;
    }

    fn write_text(&mut self, s: &str) {
        for ch in s.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                if !self.line_open {
                    self.lines.push(TermLine {
                        text: String::new(),
                        color: self.active_color,
                    });
                }
                self.line_open = false;
                self.trim_history();
            } else {
                if !self.line_open || self.lines.is_empty() {
                    self.lines.push(TermLine {
                        text: String::new(),
                        color: self.active_color,
                    });
                    self.line_open = true;
                }
                if let Some(last) = self.lines.last_mut() {
                    last.color = self.active_color;
                    if last.text.len() < 96 {
                        last.text.push(ch);
                    }
                }
            }
        }
    }

    fn clear(&mut self) {
        self.lines.clear();
        self.line_open = false;
    }
}

/// Interactive state of the `Dosya Gezgini` (File Explorer) window.
struct ExplorerState {
    current_path: String,
    entries: Vec<VfsDirEntry>,
    preview_title: String,
    preview_line: String,
}

impl ExplorerState {
    fn new() -> Self {
        let mut st = Self {
            current_path: String::from("/"),
            entries: Vec::new(),
            preview_title: String::from("Ipucu"),
            preview_line: String::from("Klasor veya .elf acmak icin tiklayin"),
        };
        st.refresh();
        st
    }

    fn refresh(&mut self) {
        self.entries = fs::list_dir(&self.current_path).unwrap_or_default();
    }

    fn navigate_up(&mut self) {
        if self.current_path == "/" {
            return;
        }
        let trimmed = self.current_path.trim_end_matches('/');
        let parent = match trimmed.rfind('/') {
            Some(0) | None => String::from("/"),
            Some(idx) => String::from(&trimmed[..idx]),
        };
        self.current_path = parent;
        self.refresh();
    }
}

/// Complete state of the Artan Vitre Window Manager & Desktop session.
pub struct VitreDesktop {
    theme: VitreTheme,
    windows: [DesktopWindow; 3],
    /// Window indices ordered from back (`0`) to front (`2` = focused top window).
    z_order: [usize; 3],
    dragging: Option<(usize, i32, i32)>,
    prev_left_btn: bool,
    terminal: TerminalBuffer,
    input_line: String,
    explorer: ExplorerState,
}

impl VitreDesktop {
    /// Constructs the initial 3-window Artan Vitre desktop layout for `(screen_w, screen_h)`.
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        let theme = VitreTheme::load_from_vfs();

        let right_col_w = 452.min(screen_w / 2 - 24);
        let right_col_x = (screen_w - right_col_w - 18).max(400);
        let term_w = (right_col_x - 34).max(480);
        let term_h = (screen_h - TOP_BAR_H - 36).max(320);

        let mon_h = 266;
        let exp_y = TOP_BAR_H + 18 + mon_h + 14;
        let exp_h = (screen_h - exp_y - 18).max(220);

        let windows = [
            DesktopWindow {
                kind: WindowKind::Terminal,
                title: "Artan Terminal",
                x: 18,
                y: TOP_BAR_H + 18,
                w: term_w,
                h: term_h,
                visible: true,
            },
            DesktopWindow {
                kind: WindowKind::FileExplorer,
                title: "Dosya Gezgini",
                x: right_col_x,
                y: exp_y,
                w: right_col_w,
                h: exp_h,
                visible: true,
            },
            DesktopWindow {
                kind: WindowKind::SystemMonitor,
                title: "Sistem Izleyici",
                x: right_col_x,
                y: TOP_BAR_H + 18,
                w: right_col_w,
                h: mon_h,
                visible: true,
            },
        ];

        Self {
            theme,
            windows,
            // Index 0 (`Terminal`) starts at the front (`z_order[2]`) so keyboard input works immediately.
            z_order: [2, 1, 0],
            dragging: None,
            prev_left_btn: false,
            terminal: TerminalBuffer::new(),
            input_line: String::new(),
            explorer: ExplorerState::new(),
        }
    }

    /// Brings `win_idx` to the front of `z_order` and ensures it is visible.
    fn focus_window(&mut self, win_idx: usize) {
        self.windows[win_idx].visible = true;
        if let Some(pos) = self.z_order.iter().position(|&i| i == win_idx) {
            for i in pos..2 {
                self.z_order[i] = self.z_order[i + 1];
            }
            self.z_order[2] = win_idx;
        }
    }

    /// Returns the window index currently on top (if visible).
    fn focused_window(&self) -> Option<usize> {
        self.z_order
            .iter()
            .rev()
            .copied()
            .find(|&idx| self.windows[idx].visible)
    }

    /// Appends asynchronous console text emitted by Ring 3 processes or Ring 0 worker threads.
    pub fn push_async_output(&mut self, msg: &str) {
        let fg = if msg.contains("[SECURITY]") {
            self.theme.warn_amber
        } else {
            self.theme.ok_green
        };
        self.terminal.set_color(fg);
        self.terminal.write_text(msg);
        if !msg.ends_with('\n') {
            self.terminal.write_text("\n");
        }
        self.terminal.set_color(self.theme.text_primary);
        self.explorer.refresh();
    }

    /// Processes one character from the PS/2 keyboard driver.
    pub fn handle_key(&mut self, ch: char) {
        // Tab cycles window focus; typing automatically focuses & shows Terminal.
        if ch == '\t' {
            let next = self.z_order[0];
            self.focus_window(next);
            return;
        }

        if self.focused_window() != Some(0) {
            self.focus_window(0);
        }

        match ch {
            '\x08' => {
                let _ = self.input_line.pop();
            }
            '\n' => {
                let cmd = self.input_line.clone();
                self.input_line.clear();

                let cwd = shell::current_dir();
                self.terminal.set_color(self.theme.dir_cyan);
                self.terminal
                    .write_text(&format!("[{}] artan> ", cwd));
                self.terminal.set_color(self.theme.text_primary);
                self.terminal.write_text(&cmd);
                self.terminal.write_text("\n");

                shell::execute_command(&cmd, &mut self.terminal);
                self.explorer.refresh();
            }
            '\x1b' => {
                self.input_line.clear();
            }
            printable if (' '..='~').contains(&printable) => {
                if self.input_line.len() < 68 {
                    self.input_line.push(printable);
                }
            }
            _ => {}
        }
    }

    /// Processes PS/2 mouse movement, window dragging, title-bar buttons, and File Explorer clicks.
    pub fn handle_mouse(&mut self, mouse: MouseState, screen_w: i32, screen_h: i32) {
        let just_pressed = mouse.left && !self.prev_left_btn;
        self.prev_left_btn = mouse.left;

        if !mouse.left {
            self.dragging = None;
        }

        if let Some((win_idx, off_x, off_y)) = self.dragging {
            let win = &mut self.windows[win_idx];
            win.x = (mouse.x - off_x).clamp(-win.w + 96, screen_w - 96);
            win.y = (mouse.y - off_y).clamp(TOP_BAR_H + 2, screen_h - 36);
            return;
        }

        if !just_pressed {
            return;
        }

        // 1. Check Top Bar window switcher pills (`y < TOP_BAR_H`).
        if mouse.y < TOP_BAR_H {
            let pills: [(i32, i32, usize); 3] = [
                (164, 108, 0), // Terminal
                (280, 108, 1), // Dosyalar
                (396, 108, 2), // Sistem
            ];
            for &(px, pw, widx) in &pills {
                if mouse.x >= px && mouse.x < px + pw {
                    if self.windows[widx].visible && self.focused_window() == Some(widx) {
                        self.windows[widx].visible = false;
                    } else {
                        self.focus_window(widx);
                    }
                    return;
                }
            }
            return;
        }

        // 2. Hit-test visible windows from front (`z_order[2]`) to back (`z_order[0]`).
        let mut hit_idx: Option<usize> = None;
        for &widx in self.z_order.iter().rev() {
            let w = &self.windows[widx];
            if w.visible
                && mouse.x >= w.x
                && mouse.x < w.x + w.w
                && mouse.y >= w.y
                && mouse.y < w.y + w.h
            {
                hit_idx = Some(widx);
                break;
            }
        }

        let Some(win_idx) = hit_idx else {
            return;
        };

        self.focus_window(win_idx);
        let win_x = self.windows[win_idx].x;
        let win_y = self.windows[win_idx].y;
        let win_w = self.windows[win_idx].w;
        let kind = self.windows[win_idx].kind;

        // Close/minimize `[x]` button in top-right of title bar.
        if mouse.y < win_y + TITLE_BAR_H && mouse.x >= win_x + win_w - 28 {
            self.windows[win_idx].visible = false;
            return;
        }

        // Drag initiation anywhere else inside title bar.
        if mouse.y < win_y + TITLE_BAR_H {
            self.dragging = Some((win_idx, mouse.x - win_x, mouse.y - win_y));
            return;
        }

        // Client-area click handling for `Dosya Gezgini` (File Explorer).
        if kind == WindowKind::FileExplorer {
            self.handle_explorer_click(mouse.x - win_x, mouse.y - (win_y + TITLE_BAR_H), win_w);
        }
    }

    /// Handles clicks on `[ < Ust ]`, folders, `.elf` apps, and text files inside `Dosya Gezgini`.
    fn handle_explorer_click(&mut self, rel_x: i32, rel_y: i32, win_w: i32) {
        // Path toolbar occupies `rel_y` in `6..30`; `[ < Ust ]` button is on the right.
        if (6..30).contains(&rel_y) && rel_x >= win_w - 86 {
            self.explorer.navigate_up();
            return;
        }

        // Entry list starts at `rel_y = 36`, 20px per row, up to 10 visible items.
        if rel_y >= 36 {
            let row = ((rel_y - 36) / 20) as usize;
            if row < self.explorer.entries.len().min(10) {
                let entry = self.explorer.entries[row].clone();
                let full_path = if self.explorer.current_path == "/" {
                    format!("/{}", entry.name)
                } else {
                    format!("{}/{}", self.explorer.current_path, entry.name)
                };

                match entry.kind {
                    VfsNodeKind::Directory => {
                        self.explorer.current_path = full_path;
                        self.explorer.refresh();
                    }
                    VfsNodeKind::File => {
                        if entry.name.ends_with(".elf") || entry.name.ends_with(".ELF") {
                            self.explorer.preview_title = entry.name.clone();
                            self.explorer.preview_line =
                                format!("Calistirildi: {} (Terminal'e bakin)", full_path);
                            self.terminal.set_color(self.theme.dir_cyan);
                            self.terminal
                                .write_text(&format!("[Gezgin] Calistiriliyor: {}\n", full_path));
                            let _ = shell::launch_elf_command(&full_path, "", &mut self.terminal);
                            self.explorer.refresh();
                        } else if let Ok(bytes) = fs::read_file(&full_path) {
                            self.explorer.preview_title = entry.name.clone();
                            if let Ok(txt) = core::str::from_utf8(&bytes) {
                                let first = txt.lines().next().unwrap_or("(bos metin dosyasi)");
                                self.explorer.preview_line = String::from(first);
                            } else {
                                self.explorer.preview_line =
                                    format!("Ikili dosya ({} bayt)", bytes.len());
                            }
                        }
                    }
                }
            }
        }
    }

    /// Composes the complete Artan Vitre desktop frame (wallpaper, top bar, windows, and mouse cursor).
    pub fn render(&self, comp: &mut Compositor, mouse: MouseState, tick: u64) {
        comp.restore_wallpaper();
        self.render_top_bar(comp, mouse);

        let focused = self.focused_window();
        for &widx in &self.z_order {
            if self.windows[widx].visible {
                self.render_window(comp, &self.windows[widx], focused == Some(widx), tick);
            }
        }

        comp.draw_cursor(mouse.x, mouse.y);
    }

    /// Renders the translucent Vitre top panel bar, window switcher pills, and live metrics.
    fn render_top_bar(&self, comp: &mut Compositor, mouse: MouseState) {
        let w = comp.width();
        comp.fill_rect_alpha(0, 0, w, TOP_BAR_H, RgbColor::new(14, 19, 28), 232);
        comp.fill_rect(0, TOP_BAR_H - 1, w, 1, self.theme.border_inactive);

        // Brand badge on the left
        comp.fill_rect(10, 5, 140, TOP_BAR_H - 10, self.theme.accent);
        comp.draw_text_clipped(20, 9, "ARTAN VITRE", RgbColor::new(255, 255, 255), 124);

        // Taskbar window switcher pills
        let focused = self.focused_window();
        let pills: [(i32, i32, usize, &str); 3] = [
            (164, 108, 0, "Terminal"),
            (280, 108, 1, "Dosyalar"),
            (396, 108, 2, "Sistem"),
        ];
        for &(px, pw, idx, label) in &pills {
            let is_focus = focused == Some(idx);
            let is_vis = self.windows[idx].visible;
            let pill_bg = if is_focus {
                self.theme.accent
            } else if is_vis {
                RgbColor::new(32, 40, 54)
            } else {
                RgbColor::new(20, 25, 34)
            };
            let pill_fg = if is_vis {
                self.theme.text_primary
            } else {
                self.theme.text_muted
            };
            comp.fill_rect(px, 5, pw, TOP_BAR_H - 10, pill_bg);
            comp.stroke_rect(px, 5, pw, TOP_BAR_H - 10, self.theme.border_inactive);
            comp.draw_text_clipped(px + 16, 9, label, pill_fg, pw - 20);
        }

        // Right-aligned live status telemetry
        let p = pmm::stats();
        let free_mib = (p.free_frames * 4096) / (1024 * 1024);
        let st = task::stats();
        let (secs, tenths) = timer::uptime_parts();

        let status = format!(
            "Gorev:{} | RAM:{}MiB | Fare:{},{} | {}.{}s",
            st.active_tasks, free_mib, mouse.x, mouse.y, secs, tenths
        );
        let text_w = (status.len() as i32) * UI_CHAR_W;
        comp.draw_text_clipped(
            (w - text_w - 14).max(520),
            9,
            &status,
            self.theme.text_primary,
            text_w + 9,
        );
    }

    /// Renders a single window chrome (drop shadow, Vitre glass border, title bar) and its client body.
    fn render_window(
        &self,
        comp: &mut Compositor,
        win: &DesktopWindow,
        is_focused: bool,
        tick: u64,
    ) {
        // Soft translucent drop shadow
        comp.fill_rect_alpha(win.x + 6, win.y + 6, win.w, win.h, RgbColor::new(0, 0, 0), 130);

        // Window surface & Vitre border
        comp.fill_rect_alpha(win.x, win.y, win.w, win.h, self.theme.surface, 244);
        let title_bg = if is_focused {
            self.theme.accent
        } else {
            self.theme.title_inactive
        };
        comp.fill_rect(win.x, win.y, win.w, TITLE_BAR_H, title_bg);

        let border = if is_focused {
            self.theme.border_active
        } else {
            self.theme.border_inactive
        };
        comp.stroke_rect(win.x, win.y, win.w, win.h, border);
        // Subtle 1px inner top highlight for glass look
        comp.fill_rect_alpha(win.x + 1, win.y + 1, win.w - 2, 1, RgbColor::new(255, 255, 255), 55);

        // Title text & `[x]` button
        comp.draw_text_clipped(
            win.x + 12,
            win.y + 6,
            win.title,
            RgbColor::new(255, 255, 255),
            win.w - 48,
        );
        let close_x = win.x + win.w - 24;
        comp.fill_rect(close_x, win.y + 5, 18, 18, RgbColor::new(190, 52, 65));
        comp.draw_text_clipped(close_x + 5, win.y + 6, "x", RgbColor::new(255, 255, 255), 12);

        let body_x = win.x + 8;
        let body_y = win.y + TITLE_BAR_H + 6;
        let body_w = win.w - 16;
        let body_h = win.h - TITLE_BAR_H - 12;

        match win.kind {
            WindowKind::Terminal => {
                self.render_terminal_body(comp, body_x, body_y, body_w, body_h, is_focused, tick)
            }
            WindowKind::FileExplorer => {
                self.render_explorer_body(comp, body_x, body_y, body_w, body_h)
            }
            WindowKind::SystemMonitor => {
                self.render_monitor_body(comp, body_x, body_y, body_w, body_h)
            }
        }
    }

    /// Renders the scrollable `Artan Terminal` canvas and active prompt row.
    fn render_terminal_body(
        &self,
        comp: &mut Compositor,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        is_focused: bool,
        tick: u64,
    ) {
        comp.fill_rect(x, y, w, h, self.theme.canvas);
        comp.stroke_rect(x, y, w, h, self.theme.border_inactive);

        let pad_x = x + 10;
        let pad_y = y + 8;
        let inner_w = w - 20;
        let max_rows = ((h - 16) / UI_LINE_H).max(1) as usize;
        let history_rows = max_rows.saturating_sub(1);

        let total = self.terminal.lines.len();
        let start = total.saturating_sub(history_rows);

        let mut row_y = pad_y;
        for line in &self.terminal.lines[start..] {
            comp.draw_text_clipped(pad_x, row_y, &line.text, line.color, inner_w);
            row_y += UI_LINE_H;
        }

        // Active command prompt row
        let cwd = shell::current_dir();
        let prompt = format!("[{}] artan> ", cwd);
        let prompt_px = (prompt.len() as i32) * UI_CHAR_W;
        comp.draw_text_clipped(pad_x, row_y, &prompt, self.theme.dir_cyan, inner_w);

        let input_x = pad_x + prompt_px;
        let avail_w = (inner_w - prompt_px).max(0);
        comp.draw_text_clipped(
            input_x,
            row_y,
            &self.input_line,
            self.theme.text_primary,
            avail_w,
        );

        if is_focused && ((tick / 45) & 1) == 0 {
            let cur_x = input_x + (self.input_line.len() as i32) * UI_CHAR_W;
            if cur_x + UI_CHAR_W <= pad_x + inner_w {
                comp.fill_rect(cur_x, row_y + 13, UI_CHAR_W - 1, 2, self.theme.dir_cyan);
            }
        }
    }

    /// Renders the interactive `Dosya Gezgini` (File Explorer) directory browser.
    fn render_explorer_body(&self, comp: &mut Compositor, x: i32, y: i32, w: i32, h: i32) {
        // Top path bar + `[ < Ust ]` button
        comp.fill_rect(x, y, w - 76, 24, self.theme.canvas);
        comp.stroke_rect(x, y, w - 76, 24, self.theme.border_inactive);
        let loc = format!("Konum: {}", self.explorer.current_path);
        comp.draw_text_clipped(x + 8, y + 4, &loc, self.theme.dir_cyan, w - 90);

        let up_x = x + w - 70;
        comp.fill_rect(up_x, y, 70, 24, RgbColor::new(35, 44, 60));
        comp.stroke_rect(up_x, y, 70, 24, self.theme.border_inactive);
        comp.draw_text_clipped(up_x + 8, y + 4, "< Ust", self.theme.text_primary, 58);

        // File & directory list box
        let list_y = y + 30;
        let list_h = (h - 76).max(60);
        comp.fill_rect(x, list_y, w, list_h, self.theme.canvas);
        comp.stroke_rect(x, list_y, w, list_h, self.theme.border_inactive);

        let max_items = ((list_h - 8) / 20).max(1) as usize;
        for (i, ent) in self.explorer.entries.iter().take(max_items.min(10)).enumerate() {
            let ry = list_y + 4 + (i as i32) * 20;
            if i % 2 == 1 {
                comp.fill_rect(x + 2, ry - 1, w - 4, 19, RgbColor::new(15, 20, 30));
            }
            match ent.kind {
                VfsNodeKind::Directory => {
                    let label = format!("[DIR]  {}/", ent.name);
                    comp.draw_text_clipped(x + 8, ry + 1, &label, self.theme.dir_cyan, w - 16);
                }
                VfsNodeKind::File => {
                    let is_app = ent.name.ends_with(".elf") || ent.name.ends_with(".ELF");
                    let (tag, col) = if is_app {
                        ("[APP]", self.theme.ok_green)
                    } else {
                        ("[DOS]", self.theme.text_primary)
                    };
                    let label = format!("{}  {:<18} {:>6} B", tag, ent.name, ent.size);
                    comp.draw_text_clipped(x + 8, ry + 1, &label, col, w - 16);
                }
            }
        }

        // Inspector preview footer
        let foot_y = list_y + list_h + 6;
        comp.fill_rect(x, foot_y, w, 38, RgbColor::new(16, 21, 30));
        comp.stroke_rect(x, foot_y, w, 38, self.theme.border_inactive);
        let preview = format!("{}: {}", self.explorer.preview_title, self.explorer.preview_line);
        comp.draw_text_clipped(x + 8, foot_y + 11, &preview, self.theme.text_muted, w - 16);
    }

    /// Renders the live `Sistem Izleyici` (System Monitor) gauges and active task table.
    fn render_monitor_body(&self, comp: &mut Compositor, x: i32, y: i32, w: i32, _h: i32) {
        let p = pmm::stats();
        let hstat = heap::stats();
        let st = task::stats();

        let used_mib = (p.used_frames * 4096) / (1024 * 1024);
        let total_mib = ((p.usable_frames * 4096) / (1024 * 1024)).max(1);
        let ram_label = format!("Fiziksel RAM: {} / {} MiB kullaniliyor", used_mib, total_mib);
        comp.draw_text_clipped(x + 4, y + 2, &ram_label, self.theme.text_primary, w - 8);
        self.draw_meter_bar(
            comp,
            x + 4,
            y + 22,
            w - 8,
            14,
            p.used_frames,
            p.usable_frames.max(1),
            self.theme.accent,
        );

        let heap_used_kib = hstat.used_bytes / 1024;
        let heap_tot_kib = (hstat.total_bytes / 1024).max(1);
        let heap_label = format!(
            "Cekirdek Heap: {} / {} KiB ({} aktif)",
            heap_used_kib, heap_tot_kib, hstat.active_allocations
        );
        comp.draw_text_clipped(x + 4, y + 44, &heap_label, self.theme.text_primary, w - 8);
        self.draw_meter_bar(
            comp,
            x + 4,
            y + 64,
            w - 8,
            14,
            hstat.used_bytes,
            hstat.total_bytes.max(1),
            self.theme.ok_green,
        );

        let io = ahci::io_stats();
        let stats_line = format!(
            "CtxSw:{} | Sys:{} | FarePkt:{} | DiskYaz:{}s",
            st.context_switches,
            syscall::total_syscalls(),
            mouse::packet_count(),
            io.sectors_written
        );
        comp.draw_text_clipped(x + 4, y + 88, &stats_line, self.theme.text_muted, w - 8);

        // Live task list box
        let box_y = y + 112;
        comp.fill_rect(x + 4, box_y, w - 8, 106, self.theme.canvas);
        comp.stroke_rect(x + 4, box_y, w - 8, 106, self.theme.border_inactive);
        comp.draw_text_clipped(
            x + 12,
            box_y + 4,
            "PID  RING  GOREV            TIK   DURUM",
            self.theme.dir_cyan,
            w - 24,
        );

        let tasks = task::snapshot_tasks();
        for (idx, t) in tasks.iter().take(4).enumerate() {
            let st_str = match t.state {
                task::TaskState::Running => "Running",
                task::TaskState::Ready => "Ready",
                task::TaskState::Sleeping { .. } => "Sleeping",
                task::TaskState::Exited(_) => "Exited",
            };
            let mut row = String::new();
            let _ = write!(
                row,
                "{:02}   R{}    {:<15}  {:<4}  {}",
                t.pid, t.ring, t.name, t.cpu_ticks, st_str
            );
            comp.draw_text_clipped(
                x + 12,
                box_y + 24 + (idx as i32) * 19,
                &row,
                self.theme.text_primary,
                w - 24,
            );
        }
    }

    fn draw_meter_bar(
        &self,
        comp: &mut Compositor,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        used: usize,
        total: usize,
        fill_color: RgbColor,
    ) {
        comp.fill_rect(x, y, w, h, self.theme.canvas);
        comp.stroke_rect(x, y, w, h, self.theme.border_inactive);
        let inner_w = (w - 4).max(0);
        let filled = (((used as u64) * (inner_w as u64)) / (total.max(1) as u64)) as i32;
        comp.fill_rect(x + 2, y + 2, filled.clamp(2, inner_w), h - 4, fill_color);
    }
}
