//! # Artan 2-Mode Start Menu & Spotlight Launcher (`apps/artan_shell/src/launcher.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    clipboard_mime, shell_list_installed_apps, shell_mutate, shell_region_flags,
    shell_region_style, shell_search_files, InstalledAppInfo, ShellRegion,
};
use libartan_ui::{
    draw_icon, keys, ArtanWindow, Canvas, Color, IconId, Rect, ScrollState, Theme, UiPainter,
};

use crate::panel_bar::{BOTTOM_BAR_H, DUAL_TOP_BAR_H, FLOAT_MX, FLOAT_MY, TOP_ONLY_BAR_H};
use crate::state::{
    eval_spotlight_math, icon_for_app_id, tr, LauncherDisplay, LauncherIconSize, LauncherSort,
    LauncherView, PanelMode, ShellState,
};

#[derive(Clone)]
pub enum LaunchTarget {
    App(String),
    VfsPath(String),
    CopyValue(String),
    Mutate(String),
}

#[derive(Clone)]
struct LauncherEntry {
    icon: IconId,
    icon_name: String,
    title: String,
    subtitle: String,
    category: String,
    target: LaunchTarget,
}

enum LauncherNode {
    LetterHeader { letter: char, rect: Rect },
    Item { entry_idx: usize, rect: Rect },
}

#[derive(Clone, Copy)]
struct PendingAppDrag {
    idx: usize,
    start_x: i32,
    start_y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LauncherHover {
    None,
    BtnMode,
    BtnSort,
    BtnSize,
    BtnView,
    Item(usize),
    SwitchUser,
    SignOut,
    Lock,
    Reboot,
    Power,
}

pub struct LauncherOverlay {
    pub open: bool,
    pub query: String,
    apps: Vec<InstalledAppInfo>,
    entries: Vec<LauncherEntry>,
    scroll: ScrollState,
    hover: LauncherHover,
    selected: usize,
    pending_drag: Option<PendingAppDrag>,
}

impl LauncherOverlay {
    pub fn new() -> Self {
        Self {
            open: false,
            query: String::new(),
            apps: Vec::new(),
            entries: Vec::new(),
            scroll: ScrollState::new(),
            hover: LauncherHover::None,
            selected: 0,
            pending_drag: None,
        }
    }

    pub fn open(&mut self, st: &ShellState) {
        self.open = true;
        self.query.clear();
        self.scroll.offset = 0;
        self.selected = 0;
        self.hover = LauncherHover::None;
        self.pending_drag = None;
        self.apps = shell_list_installed_apps();
        self.rebuild(st);
    }

    pub fn is_fullscreen(&self, st: &ShellState) -> bool {
        self.open && st.launcher_display == LauncherDisplay::FullScreen
    }

    pub fn is_hovering(&self) -> bool {
        self.hover != LauncherHover::None
    }

    /// Returns `(widget_id, anchor_rect, localized_label)` when hovering one of the 5 footer
    /// session/power icon buttons (`Switch User`, `Sign Out`, `Lock`, `Restart`, `Shut Down`).
    pub fn hovered_footer_tooltip(
        &self,
        sw: i32,
        sh: i32,
        st: &ShellState,
    ) -> Option<(u32, Rect, String)> {
        if !self.open {
            return None;
        }
        let (_, _, _, _, _, pwr) = self.layout_rects(sw, sh, st);
        match self.hover {
            LauncherHover::SwitchUser => Some((
                0x5348_0100,
                pwr[0],
                tr("startmenu.switch_user_tooltip", "Switch User"),
            )),
            LauncherHover::SignOut => Some((
                0x5348_0101,
                pwr[1],
                tr("startmenu.sign_out_tooltip", "Sign Out"),
            )),
            LauncherHover::Lock => Some((
                0x5348_0102,
                pwr[2],
                tr("startmenu.lock_tooltip", "Lock Session"),
            )),
            LauncherHover::Reboot => Some((
                0x5348_0103,
                pwr[3],
                tr("startmenu.reboot_tooltip", "Restart System"),
            )),
            LauncherHover::Power => Some((
                0x5348_0104,
                pwr[4],
                tr("startmenu.power_tooltip", "Shut Down"),
            )),
            _ => None,
        }
    }

    pub fn has_pending_drag(&self) -> bool {
        self.pending_drag.is_some()
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.hover = LauncherHover::None;
        self.pending_drag = None;
    }

    pub fn reload_apps(&mut self, st: &ShellState) {
        self.apps = shell_list_installed_apps();
        if self.open {
            self.rebuild(st);
        }
    }

    pub fn rebuild(&mut self, _st: &ShellState) {
        self.entries.clear();
        let q = self.query.trim();
        let qlow = q.to_ascii_lowercase();

        // 1. Spotlight Inline Integer Math (`256*4` -> `= 1024`)
        if let Some(val) = eval_spotlight_math(q) {
            let vstr = format!("{}", val);
            let sub_tpl = tr("spotlight.math.copy", "{expr}  (Enter/Click to copy)");
            let sub = sub_tpl.replace("{expr}", q);
            self.entries.push(LauncherEntry {
                icon: IconId::Calculator,
                icon_name: String::from("calculator"),
                title: format!("= {}", vstr),
                subtitle: sub,
                category: tr("spotlight.cat.calc", "Calculate"),
                target: LaunchTarget::CopyValue(vstr),
            });
        }

        // 2. Installed `.artapp` applications
        let mut app_items: Vec<LauncherEntry> = Vec::new();
        for app in &self.apps {
            let cat_key = format!("startmenu.cat.{}", app.category.to_ascii_lowercase());
            let cat_disp = tr(&cat_key, &app.category);
            let matches = qlow.is_empty()
                || app.name.to_ascii_lowercase().contains(&qlow)
                || app.description.to_ascii_lowercase().contains(&qlow)
                || app.category.to_ascii_lowercase().contains(&qlow)
                || cat_disp.to_ascii_lowercase().contains(&qlow)
                || app.icon.to_ascii_lowercase().contains(&qlow);
            if matches {
                app_items.push(LauncherEntry {
                    icon: icon_for_app_id(&app.icon),
                    icon_name: app.icon.clone(),
                    title: app.name.clone(),
                    subtitle: app.description.clone(),
                    category: cat_disp,
                    target: LaunchTarget::App(app.path.clone()),
                });
            }
        }
        app_items.sort_by(|a, b| Self::cmp_titles(&a.title, &b.title));
        self.entries.extend(app_items);

        // 3. Spotlight Quick Actions & Live User File Search when typing
        if !qlow.is_empty() {
            let act_ss = tr("spotlight.act.screenshot", "Take Full Screenshot (PNG)");
            let act_lock = tr("desktop.ctx.lock", "Lock Session");
            let act_theme = tr("desktop.ctx.toggle_theme", "Toggle Light / Dark Theme");
            let actions: &[(&str, &str, IconId, &str)] = &[
                ("screenshot", &act_ss, IconId::Capture, "screenshot"),
                ("ekran", &act_ss, IconId::Capture, "screenshot"),
                ("lock", &act_lock, IconId::Lock, "lock"),
                ("kilit", &act_lock, IconId::Lock, "lock"),
                ("theme", &act_theme, IconId::Display, "qs theme"),
                ("tema", &act_theme, IconId::Display, "qs theme"),
            ];
            let mut added_cmds: Vec<&str> = Vec::new();
            for &(kw, title, icon, cmd) in actions {
                if (kw.contains(&qlow) || title.to_ascii_lowercase().contains(&qlow))
                    && !added_cmds.contains(&cmd)
                {
                    added_cmds.push(cmd);
                    self.entries.push(LauncherEntry {
                        icon,
                        icon_name: String::new(),
                        title: String::from(title),
                        subtitle: tr("spotlight.act.hint", "Artan OS System Action"),
                        category: tr("spotlight.cat.action", "Action"),
                        target: LaunchTarget::Mutate(String::from(cmd)),
                    });
                }
            }

            if qlow.len() >= 2 {
                for (is_dir, full_path, name) in shell_search_files(q) {
                    self.entries.push(LauncherEntry {
                        icon: if is_dir { IconId::Folder } else { IconId::FileText },
                        icon_name: String::from(if is_dir { "folder" } else { "file" }),
                        title: name,
                        subtitle: full_path.clone(),
                        category: tr("spotlight.cat.files", "Files"),
                        target: LaunchTarget::VfsPath(full_path),
                    });
                }
            }
        }

        if self.selected >= self.entries.len() {
            self.selected = 0;
        }
    }

    pub fn bounds(&self, sw: i32, sh: i32, st: &ShellState) -> Rect {
        if st.launcher_display == LauncherDisplay::FullScreen {
            return Rect::new(0, 0, sw, sh);
        }
        let x = if st.floating { FLOAT_MX } else { 8 };
        let fy = if st.floating { FLOAT_MY } else { 0 };
        let w = ((sw * 56) / 100).clamp(480, 660).min(sw - x * 2);
        let (y, h) = match st.panel_mode {
            PanelMode::TopOnly => {
                let top = TOP_ONLY_BAR_H + fy + 8;
                let avail = (sh - top - 16).max(320);
                (top, 552.min(avail))
            }
            PanelMode::TopAndBottom => {
                let top = DUAL_TOP_BAR_H + fy + 8;
                let bottom_lim = sh - BOTTOM_BAR_H - fy - 10;
                let avail = (bottom_lim - top).max(320);
                (top, 560.min(avail))
            }
            PanelMode::BottomOnly => {
                let bottom_lim = sh - BOTTOM_BAR_H - fy - 8;
                let avail = (bottom_lim - 16).max(320);
                let h = 552.min(avail);
                ((bottom_lim - h).max(8), h)
            }
        };
        Rect::new(x, y, w, h)
    }

    pub fn push_region(&self, out: &mut Vec<ShellRegion>, sw: i32, sh: i32, st: &ShellState) {
        if !self.open {
            return;
        }
        let r = self.bounds(sw, sh, st);
        let fs = st.launcher_display == LauncherDisplay::FullScreen;
        out.push(ShellRegion {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: if fs { 0 } else { 16 },
            style: shell_region_style::LAUNCHER,
            flags: shell_region_flags::GLASS
                | shell_region_flags::INPUT
                | if fs { 0 } else { shell_region_flags::SHADOW },
            _pad: 0,
        });
    }

    fn toolbar_labels(st: &ShellState) -> [(&'static str, String); 4] {
        let mode = if st.launcher_display == LauncherDisplay::FullScreen {
            ("minimize_screen", tr("startmenu.mode.panel", "Panel Mode"))
        } else {
            ("fullscreen", tr("startmenu.mode.fullscreen", "Full Screen"))
        };
        let sort = if st.launcher_sort == LauncherSort::Alphabet {
            ("sort_alpha", tr("startmenu.sort.alphabet", "A-Z Alphabet"))
        } else {
            ("sort_flat", tr("startmenu.sort.flat", "Flat List"))
        };
        let size = match st.launcher_size {
            LauncherIconSize::Small => ("icon_size", tr("startmenu.size.small", "Small")),
            LauncherIconSize::Medium => ("icon_size", tr("startmenu.size.medium", "Medium")),
            LauncherIconSize::Large => ("icon_size", tr("startmenu.size.large", "Large")),
        };
        let view = if st.launcher_view == LauncherView::Grid {
            ("grid", tr("startmenu.view.grid", "Grid"))
        } else {
            ("list", tr("startmenu.view.list", "List"))
        };
        [mode, sort, size, view]
    }

    fn pill_btn_w(label: &str) -> i32 {
        // 8px left pad + 14px icon + 6px gap + label width + 10px right pad (matches kernel start_menu)
        38 + Canvas::measure_text(label, 1)
    }

    fn content_column(&self, r: Rect, st: &ShellState) -> Rect {
        if st.launcher_display == LauncherDisplay::FullScreen {
            let cw = 900.min(r.w - 80).max(480);
            Rect::new(r.x + (r.w - cw) / 2, r.y + 38, cw, r.h - 68)
        } else {
            r.inset(16, 14)
        }
    }

    fn layout_rects(&self, sw: i32, sh: i32, st: &ShellState) -> (Rect, Rect, [Rect; 4], Rect, Rect, [Rect; 5]) {
        let r = self.bounds(sw, sh, st);
        let col = self.content_column(r, st);
        let search_r = Rect::new(col.x, col.y, col.w, 40);
        let tb_y = search_r.bottom() + 10;
        let labels = Self::toolbar_labels(st);
        let mode_w = Self::pill_btn_w(&labels[0].1);
        let sort_w = Self::pill_btn_w(&labels[1].1);
        let size_w = Self::pill_btn_w(&labels[2].1);
        let view_w = Self::pill_btn_w(&labels[3].1);
        let btn_mode = Rect::new(col.x, tb_y, mode_w, 28);
        let btn_view = Rect::new(col.right() - view_w, tb_y, view_w, 28);
        let btn_size = Rect::new(btn_view.x - 6 - size_w, tb_y, size_w, 28);
        let btn_sort = if st.launcher_view == LauncherView::List {
            Rect::new(btn_size.x - 6 - sort_w, tb_y, sort_w, 28)
        } else {
            Rect::default()
        };
        let footer_r = Rect::new(col.x, col.bottom() - 56, col.w, 56);
        let list_r = Rect::new(col.x, tb_y + 38, col.w, (footer_r.y - (tb_y + 38) - 10).max(80));

        let fy = footer_r.y + 12;
        let pwr_btns = [
            Rect::new(footer_r.right() - 186, fy, 32, 32), // SwitchUser
            Rect::new(footer_r.right() - 150, fy, 32, 32), // SignOut
            Rect::new(footer_r.right() - 114, fy, 32, 32), // Lock
            Rect::new(footer_r.right() - 78, fy, 32, 32),  // Reboot
            Rect::new(footer_r.right() - 40, fy, 32, 32),  // Power
        ];
        (r, search_r, [btn_mode, btn_sort, btn_size, btn_view], list_r, footer_r, pwr_btns)
    }

    fn item_metrics(&self, st: &ShellState, list_w: i32) -> (i32, i32, i32, usize) {
        if st.launcher_view == LauncherView::List {
            let (icon_sz, row_h) = match st.launcher_size {
                LauncherIconSize::Small => (24, 44),
                LauncherIconSize::Medium => (30, 52),
                LauncherIconSize::Large => (36, 62),
            };
            (icon_sz, list_w - 14, row_h, 1)
        } else {
            let (icon_sz, tw, th) = match st.launcher_size {
                LauncherIconSize::Small => (30, 114, 86),
                LauncherIconSize::Medium => (40, 138, 104),
                LauncherIconSize::Large => (50, 158, 120),
            };
            let cols = ((list_w - 14) / (tw + 8)).max(2) as usize;
            (icon_sz, tw, th, cols)
        }
    }

    fn sort_weight(ch: char) -> u32 {
        match ch {
            '0'..='9' => 10 + (ch as u32 - '0' as u32),
            'a' | 'A' => 100,
            'b' | 'B' => 110,
            'c' | 'C' => 120,
            'ç' | 'Ç' => 125,
            'd' | 'D' => 130,
            'e' | 'E' => 140,
            'f' | 'F' => 150,
            'g' | 'G' => 160,
            'ğ' | 'Ğ' => 165,
            'h' | 'H' => 170,
            'ı' | 'I' | 'i' => 180,
            'İ' => 185,
            'j' | 'J' => 190,
            'k' | 'K' => 200,
            'l' | 'L' => 210,
            'm' | 'M' => 220,
            'n' | 'N' => 230,
            'o' | 'O' => 240,
            'ö' | 'Ö' => 245,
            'p' | 'P' => 250,
            'q' | 'Q' => 260,
            'r' | 'R' => 270,
            's' | 'S' => 280,
            'ş' | 'Ş' => 285,
            't' | 'T' => 290,
            'u' | 'U' => 300,
            'ü' | 'Ü' => 305,
            'v' | 'V' => 310,
            'w' | 'W' => 320,
            'x' | 'X' => 330,
            'y' | 'Y' => 340,
            'z' | 'Z' => 350,
            other => 1000 + (other as u32),
        }
    }

    fn cmp_titles(a: &str, b: &str) -> core::cmp::Ordering {
        let mut ia = a.trim().chars();
        let mut ib = b.trim().chars();
        loop {
            match (ia.next(), ib.next()) {
                (Some(ca), Some(cb)) => {
                    let ord = Self::sort_weight(ca).cmp(&Self::sort_weight(cb));
                    if ord != core::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                (None, Some(_)) => return core::cmp::Ordering::Less,
                (Some(_), None) => return core::cmp::Ordering::Greater,
                (None, None) => return core::cmp::Ordering::Equal,
            }
        }
    }

    fn group_letter(title: &str) -> char {
        let first = match title.trim().chars().next() {
            Some(c) => c,
            None => return '#',
        };
        match first {
            'a'..='z' => (first as u8 - 32) as char,
            'A'..='Z' | 'Ç' | 'Ğ' | 'İ' | 'Ö' | 'Ş' | 'Ü' => first,
            'ç' => 'Ç',
            'ğ' => 'Ğ',
            'ı' => 'I',
            'ö' => 'Ö',
            'ş' => 'Ş',
            'ü' => 'Ü',
            _ => '#',
        }
    }

    fn build_layout(&self, st: &ShellState, list_r: Rect) -> (Vec<LauncherNode>, i32) {
        let mut nodes = Vec::new();
        if self.entries.is_empty() {
            return (nodes, 0);
        }
        let (_, iw, ih, cols) = self.item_metrics(st, list_r.w);
        if cols <= 1 {
            let mut cur_y = 4i32;
            let show_headers =
                st.launcher_sort == LauncherSort::Alphabet && self.query.trim().is_empty();
            if show_headers {
                let mut last_letter: Option<char> = None;
                for (idx, ent) in self.entries.iter().enumerate() {
                    let letter = Self::group_letter(&ent.title);
                    if last_letter != Some(letter) {
                        if last_letter.is_some() {
                            cur_y += 6;
                        }
                        nodes.push(LauncherNode::LetterHeader {
                            letter,
                            rect: Rect::new(0, cur_y, iw, 24),
                        });
                        cur_y += 28;
                        last_letter = Some(letter);
                    }
                    nodes.push(LauncherNode::Item {
                        entry_idx: idx,
                        rect: Rect::new(0, cur_y, iw, ih),
                    });
                    cur_y += ih + 6;
                }
            } else {
                for idx in 0..self.entries.len() {
                    nodes.push(LauncherNode::Item {
                        entry_idx: idx,
                        rect: Rect::new(0, cur_y, iw, ih),
                    });
                    cur_y += ih + 6;
                }
            }
            (nodes, cur_y + 4)
        } else {
            let cell_w = ((list_r.w - 14) / (cols as i32)).max(iw);
            for idx in 0..self.entries.len() {
                let c = (idx % cols) as i32;
                let r = (idx / cols) as i32;
                nodes.push(LauncherNode::Item {
                    entry_idx: idx,
                    rect: Rect::new(c * cell_w + (cell_w - iw) / 2, r * (ih + 8), iw, ih),
                });
            }
            let rows = (self.entries.len() + cols - 1) / cols.max(1);
            (nodes, (rows as i32) * (ih + 8) + 8)
        }
    }

    fn hit_test_item(&self, st: &ShellState, list_r: Rect, mx: i32, my: i32) -> Option<usize> {
        if !list_r.contains(mx, my) {
            return None;
        }
        let (nodes, _) = self.build_layout(st, list_r);
        for node in nodes {
            if let LauncherNode::Item { entry_idx, rect } = node {
                let ir = Rect::new(
                    list_r.x + rect.x,
                    list_r.y + rect.y - self.scroll.offset,
                    rect.w,
                    rect.h,
                );
                if ir.bottom() >= list_r.y && ir.y <= list_r.bottom() && ir.contains(mx, my) {
                    return Some(entry_idx);
                }
            }
        }
        None
    }

    fn activate_entry(&mut self, idx: usize) {
        let Some(ent) = self.entries.get(idx).cloned() else {
            return;
        };
        self.close();
        match ent.target {
            LaunchTarget::App(path) => {
                let _ = shell_mutate(&format!("launch {}", path));
            }
            LaunchTarget::VfsPath(path) => {
                let _ = shell_mutate(&format!("open_path {}", path));
            }
            LaunchTarget::CopyValue(val) => {
                let _ = shell_mutate(&format!("copy {}", val));
            }
            LaunchTarget::Mutate(cmd) => {
                let _ = shell_mutate(&cmd);
            }
        }
    }

    fn save_cfg(disp: LauncherDisplay, view: LauncherView, sort: LauncherSort, size: LauncherIconSize) {
        let d = if disp == LauncherDisplay::FullScreen { "fullscreen" } else { "panel" };
        let v = if view == LauncherView::Grid { "grid" } else { "list" };
        let s = if sort == LauncherSort::Flat { "flat" } else { "alphabet" };
        let _ = shell_mutate(&format!("launcher_cfg {},{},{},{}", d, v, s, size.as_str()));
    }

    pub fn on_mouse_move(
        &mut self,
        win: &mut ArtanWindow,
        mx: i32,
        my: i32,
        left_held: bool,
        sw: i32,
        sh: i32,
        st: &ShellState,
    ) -> bool {
        if !self.open {
            self.pending_drag = None;
            return false;
        }
        // Drag an application out of the Launcher onto the Desktop to create a `.artcut` shortcut!
        if let Some(cand) = self.pending_drag {
            if left_held {
                if (mx - cand.start_x).abs() > 8 || (my - cand.start_y).abs() > 8 {
                    self.pending_drag = None;
                    if let Some(ent) = self.entries.get(cand.idx).cloned() {
                        if let LaunchTarget::App(path) = ent.target {
                            let clean_name = ent.title.replace('|', " ");
                            let clean_icon = ent.icon_name.replace('|', "");
                            let payload = format!("{}|{}|{}", path, clean_name, clean_icon);
                            if win.beginDrag(&payload, clipboard_mime::APP_SHORTCUT) {
                                self.close();
                                return true;
                            }
                        }
                    }
                }
                return false;
            } else {
                self.pending_drag = None;
            }
        }
        let (_, _, btns, list_r, _, pwr) = self.layout_rects(sw, sh, st);
        let mut next = LauncherHover::None;
        if btns[0].contains(mx, my) {
            next = LauncherHover::BtnMode;
        } else if btns[1].contains(mx, my) {
            next = LauncherHover::BtnSort;
        } else if btns[2].contains(mx, my) {
            next = LauncherHover::BtnSize;
        } else if btns[3].contains(mx, my) {
            next = LauncherHover::BtnView;
        } else if pwr[0].contains(mx, my) {
            next = LauncherHover::SwitchUser;
        } else if pwr[1].contains(mx, my) {
            next = LauncherHover::SignOut;
        } else if pwr[2].contains(mx, my) {
            next = LauncherHover::Lock;
        } else if pwr[3].contains(mx, my) {
            next = LauncherHover::Reboot;
        } else if pwr[4].contains(mx, my) {
            next = LauncherHover::Power;
        } else if let Some(i) = self.hit_test_item(st, list_r, mx, my) {
            next = LauncherHover::Item(i);
        }
        if next != self.hover {
            self.hover = next;
            return true;
        }
        false
    }

    pub fn on_scroll(&mut self, delta_y: i32, sw: i32, sh: i32, st: &ShellState) -> bool {
        if !self.open {
            return false;
        }
        let (_, _, _, list_r, _, _) = self.layout_rects(sw, sh, st);
        let (_, total_h) = self.build_layout(st, list_r);
        self.scroll.set_bounds(total_h, list_r.h);
        self.scroll.scroll_wheel(delta_y, 44)
    }

    /// Returns `true` if clicked inside & handled (or closed).
    pub fn on_click(&mut self, mx: i32, my: i32, sw: i32, sh: i32, st: &mut ShellState) -> bool {
        if !self.open {
            return false;
        }
        let (r, search_r, btns, list_r, footer_r, pwr) = self.layout_rects(sw, sh, st);
        if !r.contains(mx, my) {
            self.close();
            return true;
        }
        if btns[0].contains(mx, my) {
            st.launcher_display = if st.launcher_display == LauncherDisplay::FullScreen {
                LauncherDisplay::Panel
            } else {
                LauncherDisplay::FullScreen
            };
            self.scroll.offset = 0;
            Self::save_cfg(st.launcher_display, st.launcher_view, st.launcher_sort, st.launcher_size);
            return true;
        }
        if btns[1].contains(mx, my) {
            st.launcher_sort = if st.launcher_sort == LauncherSort::Alphabet {
                LauncherSort::Flat
            } else {
                LauncherSort::Alphabet
            };
            self.scroll.offset = 0;
            Self::save_cfg(st.launcher_display, st.launcher_view, st.launcher_sort, st.launcher_size);
            self.rebuild(st);
            return true;
        }
        if btns[2].contains(mx, my) {
            st.launcher_size = st.launcher_size.cycle();
            self.scroll.offset = 0;
            Self::save_cfg(st.launcher_display, st.launcher_view, st.launcher_sort, st.launcher_size);
            return true;
        }
        if btns[3].contains(mx, my) {
            st.launcher_view = if st.launcher_view == LauncherView::Grid {
                LauncherView::List
            } else {
                LauncherView::Grid
            };
            self.scroll.offset = 0;
            Self::save_cfg(st.launcher_display, st.launcher_view, st.launcher_sort, st.launcher_size);
            return true;
        }
        if pwr[0].contains(mx, my) {
            self.close();
            let _ = shell_mutate("switch_user");
            return true;
        }
        if pwr[1].contains(mx, my) {
            self.close();
            let _ = shell_mutate("sign_out");
            return true;
        }
        if pwr[2].contains(mx, my) {
            self.close();
            let _ = shell_mutate("lock");
            return true;
        }
        if pwr[3].contains(mx, my) {
            self.close();
            let _ = shell_mutate("reboot");
            return true;
        }
        if pwr[4].contains(mx, my) {
            self.close();
            let _ = shell_mutate("shutdown");
            return true;
        }
        if let Some(i) = self.hit_test_item(st, list_r, mx, my) {
            if matches!(self.entries[i].target, LaunchTarget::App(_)) {
                // Defer app launch until mouse-up so dragging > 8px creates a Desktop shortcut!
                self.pending_drag = Some(PendingAppDrag {
                    idx: i,
                    start_x: mx,
                    start_y: my,
                });
                return true;
            }
            self.activate_entry(i);
            return true;
        }
        if search_r.contains(mx, my) || footer_r.contains(mx, my) {
            return true;
        }
        if st.launcher_display == LauncherDisplay::FullScreen {
            self.close();
            return true;
        }
        false
    }

    pub fn on_mouse_up(&mut self, _mx: i32, _my: i32) -> bool {
        if let Some(cand) = self.pending_drag.take() {
            if self.open {
                self.activate_entry(cand.idx);
                return true;
            }
        }
        false
    }

    pub fn on_key(&mut self, ch: char, st: &ShellState) -> bool {
        if !self.open {
            return false;
        }
        match ch {
            keys::ESC => {
                self.close();
                true
            }
            keys::ENTER | '\r' => {
                if !self.entries.is_empty() {
                    self.activate_entry(self.selected.min(self.entries.len() - 1));
                }
                true
            }
            keys::UP => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
                true
            }
            keys::DOWN => {
                if self.selected + 1 < self.entries.len() {
                    self.selected += 1;
                }
                true
            }
            keys::BACKSPACE => {
                if self.query.pop().is_some() {
                    self.scroll.offset = 0;
                    self.selected = 0;
                    self.rebuild(st);
                    return true;
                }
                false
            }
            c if !c.is_control() => {
                if self.query.chars().count() < 48 {
                    self.query.push(c);
                    self.scroll.offset = 0;
                    self.selected = 0;
                    self.rebuild(st);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn render(&mut self, canvas: &mut Canvas<'_>, theme: &Theme, sw: i32, sh: i32, st: &ShellState) {
        if !self.open {
            return;
        }
        let (_, search_r, btns, list_r, footer_r, pwr) = self.layout_rects(sw, sh, st);
        let pill_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 18)
        } else {
            Color::rgba(255, 255, 255, 22)
        };
        let hov_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 32)
        } else {
            Color::rgba(255, 255, 255, 36)
        };

        // 1. Spotlight Search Input
        canvas.fill_rounded_rect(search_r, 12, pill_bg);
        canvas.stroke_rounded_rect(search_r, 12, theme.accent.with_alpha(180));
        draw_icon(canvas, theme, IconId::Search, search_r.x + 12, search_r.y + 12, 16, 220);
        if self.query.is_empty() {
            let ph = tr("startmenu.search_placeholder", "Search applications, settings, or commands...");
            canvas.draw_text(search_r.x + 36, search_r.y + 12, &ph, theme.text_muted, search_r.w - 48);
        } else {
            let shown = format!("{}|", self.query);
            canvas.draw_text(search_r.x + 36, search_r.y + 12, &shown, theme.text_primary, search_r.w - 48);
        }

        // 2. Launcher Mode Toolbar (Panel/Full, A-Z/Flat, Size, List/Grid) with Artan Vector Pack icons
        let labels = Self::toolbar_labels(st);
        let tb_specs = [
            (btns[0], labels[0].0, labels[0].1.as_str(), LauncherHover::BtnMode),
            (btns[1], labels[1].0, labels[1].1.as_str(), LauncherHover::BtnSort),
            (btns[2], labels[2].0, labels[2].1.as_str(), LauncherHover::BtnSize),
            (btns[3], labels[3].0, labels[3].1.as_str(), LauncherHover::BtnView),
        ];
        for (br, ic_name, lbl, hv) in tb_specs {
            if br.w <= 0 || br.h <= 0 {
                continue;
            }
            let is_hov = self.hover == hv;
            canvas.fill_rounded_rect(br, 9, if is_hov { hov_bg } else { pill_bg });
            let fg = if is_hov { theme.text_primary } else { theme.text_primary.with_alpha(220) };
            let _ = UiPainter::draw_named_icon(
                canvas,
                ic_name,
                br.x + 8,
                br.y + (br.h - 15) / 2,
                15,
                Some(fg),
                255,
            );
            canvas.draw_text(br.x + 28, br.y + (br.h - 16) / 2, lbl, fg, (br.w - 34).max(16));
        }

        // 3. Scrollable App / Spotlight Results (with A-Z letter headers in Alphabet List mode)
        let (nodes, total_h) = self.build_layout(st, list_r);
        self.scroll.set_bounds(total_h, list_r.h);
        canvas.set_clip(Some(list_r));
        if self.entries.is_empty() {
            let empty_msg = tr("startmenu.no_results", "No matching applications");
            canvas.draw_text_centered(list_r, &empty_msg, theme.text_muted, 1);
        }
        let (icon_sz, _, _, cols) = self.item_metrics(st, list_r.w);
        let sep_col = if theme.is_light {
            Color::rgba(0, 0, 0, 44)
        } else {
            Color::rgba(255, 255, 255, 44)
        };
        for node in nodes {
            match node {
                LauncherNode::LetterHeader { letter, rect } => {
                    let sy = list_r.y + rect.y - self.scroll.offset;
                    if sy + rect.h < list_r.y || sy > list_r.bottom() {
                        continue;
                    }
                    let sx = list_r.x + rect.x;
                    let mut lbuf = [0u8; 4];
                    let lstr = letter.encode_utf8(&mut lbuf);
                    canvas.draw_text(sx + 8, sy + 2, lstr, theme.accent, 24);
                    canvas.fill_rect(
                        Rect::new(sx + 4, sy + rect.h - 2, (rect.w - 8).max(8), 1),
                        sep_col,
                    );
                }
                LauncherNode::Item { entry_idx: i, rect } => {
                    let ir = Rect::new(
                        list_r.x + rect.x,
                        list_r.y + rect.y - self.scroll.offset,
                        rect.w,
                        rect.h,
                    );
                    if ir.bottom() < list_r.y || ir.y > list_r.bottom() {
                        continue;
                    }
                    let ent = &self.entries[i];
                    let is_hov = self.hover == LauncherHover::Item(i);
                    let is_sel = i == self.selected && !self.query.is_empty();
                    if is_sel {
                        canvas.fill_rounded_rect(ir, 11, theme.accent.with_alpha(58));
                        canvas.stroke_rounded_rect(ir, 11, theme.accent.with_alpha(170));
                    } else if is_hov {
                        canvas.fill_rounded_rect(ir, 11, hov_bg);
                    }

                    if cols <= 1 {
                        draw_icon(canvas, theme, ent.icon, ir.x + 10, ir.y + (ir.h - icon_sz) / 2, icon_sz, 255);
                        let tx = ir.x + icon_sz + 22;
                        let cat_w = Canvas::measure_text(&ent.category, 1) + 18;
                        let max_tw = (ir.w - (tx - ir.x) - cat_w - 16).max(60);
                        canvas.draw_text(tx, ir.y + 8, &ent.title, theme.text_primary, max_tw);
                        canvas.draw_text(tx, ir.y + 27, &ent.subtitle, theme.text_muted, max_tw);
                        let cat_r = Rect::new(ir.right() - cat_w - 10, ir.y + (ir.h - 22) / 2, cat_w, 22);
                        canvas.fill_rounded_rect(cat_r, 9, pill_bg);
                        canvas.draw_text_centered(cat_r, &ent.category, theme.text_muted, 1);
                    } else {
                        draw_icon(
                            canvas,
                            theme,
                            ent.icon,
                            ir.x + (ir.w - icon_sz) / 2,
                            ir.y + 14,
                            icon_sz,
                            255,
                        );
                        let cap_r = Rect::new(ir.x + 6, ir.bottom() - 28, ir.w - 12, 22);
                        canvas.draw_text_centered(cap_r, &ent.title, theme.text_primary, 1);
                    }
                }
            }
        }
        canvas.set_clip(None);
        self.scroll.draw_scrollbar(
            canvas,
            theme,
            Rect::new(list_r.right() - 8, list_r.y + 4, 6, list_r.h - 8),
        );

        // 4. User Profile & Power Footer
        canvas.fill_rounded_rect(footer_r, 14, pill_bg);
        canvas.fill_circle(footer_r.x + 26, footer_r.y + 28, 16, theme.accent.with_alpha(64));
        draw_icon(canvas, theme, IconId::User, footer_r.x + 17, footer_r.y + 19, 18, 255);
        canvas.draw_text(footer_r.x + 52, footer_r.y + 10, &st.display_name, theme.text_primary, footer_r.w - 248);
        let role = if st.is_admin {
            tr("user.role.admin", "Administrator")
        } else {
            tr("user.role.standard", "Standard User")
        };
        canvas.draw_text(footer_r.x + 52, footer_r.y + 30, &role, theme.text_muted, footer_r.w - 248);

        let pwr_specs = [
            (pwr[0], IconId::UserSwitch, LauncherHover::SwitchUser, false),
            (pwr[1], IconId::LogOut, LauncherHover::SignOut, false),
            (pwr[2], IconId::Lock, LauncherHover::Lock, false),
            (pwr[3], IconId::Reboot, LauncherHover::Reboot, false),
            (pwr[4], IconId::PowerOff, LauncherHover::Power, true),
        ];
        for (pr, ic, hv, is_red) in pwr_specs {
            let bg = if is_red {
                if self.hover == hv { theme.danger_red } else { theme.danger_red.with_alpha(205) }
            } else if self.hover == hv {
                hov_bg
            } else {
                pill_bg
            };
            canvas.fill_rounded_rect(pr, 16, bg);
            draw_icon(canvas, theme, ic, pr.x + 8, pr.y + 8, 16, 255);
        }
    }
}
