//! # Artan OS Hybrid Desktop Workspace Shell (`desktop.artapp` — Phase 22)
//!
//! Runs in isolated Ring 3 (`CPL = 3`) as a protected `[SVC]` System Service
//! hosting **Layer 1 (Desktop Workspace)** on a transparent ARGB32 SHM surface
//! (`win_flags::LAYER_BACKGROUND`) composited directly above the Ring 0
//! wallpaper and strictly underneath floating windows & panels.
//!
//! ## Features
//! - Live O(1) bidirectional sync with `/Artan/Users/<user>/Desktop/` (`.artcut`
//!   shortcuts, user folders, and files) via `SYS_SHELL_OP (GET_DESKTOP_GEN)`.
//! - Grid-snapped (`86×90`) icons rendered using the unified `artan-ui` +
//!   `/System/ui/Icons/*.png` vector pack with smooth hover lift & drop shadows.
//! - Rubber-band Marquee selection and synchronized multi-icon group dragging
//!   persisted back to `.artcut` (`col=`, `row=`) and `desktop_icons.cfg`.
//! - Double-click / `Enter` launch, `Delete` removal, `Esc` clear, native
//!   frosted Desktop Context Menu (`SYS_SHELL_OP (OPEN_DESKTOP_MENU)`), live
//!   Light/Dark theme, TrueType font, `.artloc` language, and resolution updates.
//! - Crash isolation: if `desktop.artapp` ever faults, the kernel Shell Watchdog
//!   automatically recovers it in ~150 ms while preserving every open window.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::artcut::{ArtCutKind, ArtCutRef, ARTCUT_EXT};
use libartan::{
    clipboard_clear_if_cut, clipboard_get_files, clipboard_get_with_mime, clipboard_mime,
    clipboard_set_files, copy_tree, create_dir, cursor_kind, is_video_extension, list_dir_entries,
    move_tree, notify, notify_tone, path_exists, read_file_vec, remove_tree, rename_path,
    shell_cmd, shell_get_active_user, shell_get_desktop_gen, shell_get_work_area,
    shell_has_window_at, shell_list_installed_apps, shell_open_desktop_menu, shell_open_path,
    shell_register_desktop, stat_path, sync, translate_system, unique_dest_path, uptime_ms,
    write_file, InstalledAppInfo, WorkAreaInfo,
};
use libartan_ui::{
    draw_icon, keys, AppHandler, ArtanApp, ArtanWindow, Canvas, Color, IconId, PointerEvent, Rect,
    TextInput, Theme, WindowConfig,
};

libartan::entry_point!(run);

const CELL_W: i32 = 86;
const CELL_H: i32 = 90;
const GRID_PAD: i32 = 16;
const DOUBLE_CLICK_MS: u64 = 420;

#[derive(Clone)]
struct ShortcutItem {
    id: String,
    label: String,
    label_key: Option<String>,
    source_file: String,
    target_path: String,
    icon: IconId,
    col: usize,
    row: usize,
    selected: bool,
}

enum DragState {
    Marquee {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    },
    MoveIcons {
        anchor_idx: usize,
        indices: Vec<usize>,
        start_mx: i32,
        start_my: i32,
        mx: i32,
        my: i32,
        moved: bool,
        collapse_on_release: bool,
        drop_folder_idx: Option<usize>,
    },
}

fn is_same_or_descendant(src: &str, target_dir: &str) -> bool {
    let s = src.trim_end_matches('/');
    let t = target_dir.trim_end_matches('/');
    if s.is_empty() || t.is_empty() {
        return false;
    }
    if t.eq_ignore_ascii_case(s) {
        return true;
    }
    if t.len() > s.len() && t.as_bytes().get(s.len()) == Some(&b'/') {
        return t[..s.len()].eq_ignore_ascii_case(s);
    }
    false
}

struct DesktopInlineRename {
    idx: usize,
    input: TextInput,
}

struct DesktopShell {
    wa_x: i32,
    wa_y: i32,
    width: i32,
    height: i32,
    username: String,
    desktop_dir: String,
    icon_size_mode: u8, // 0 = Small, 1 = Medium, 2 = Large
    installed_apps: Vec<InstalledAppInfo>,
    shortcuts: Vec<ShortcutItem>,
    hovered: Option<usize>,
    drag: Option<DragState>,
    inline_rename: Option<DesktopInlineRename>,
    last_menu_pos: Option<(i32, i32)>,
    last_click: Option<(usize, u64)>,
    last_gens: (u64, u64, u64),
    last_poll_ms: u64,
    dnd_refresh_at_ms: Option<u64>,
}

impl DesktopShell {
    fn new(wa: WorkAreaInfo) -> Self {
        Self {
            wa_x: wa.x,
            wa_y: wa.y,
            width: wa.width.max(160),
            height: wa.height.max(64),
            username: String::from("artan"),
            desktop_dir: String::from("/Artan/Users/artan/Desktop"),
            icon_size_mode: 1,
            installed_apps: Vec::new(),
            shortcuts: Vec::new(),
            hovered: None,
            drag: None,
            inline_rename: None,
            last_menu_pos: None,
            last_click: None,
            last_gens: (u64::MAX, u64::MAX, u64::MAX),
            last_poll_ms: 0,
            dnd_refresh_at_ms: None,
        }
    }

    fn cell_w(&self) -> i32 {
        match self.icon_size_mode {
            0 => 74,
            2 => 104,
            _ => CELL_W,
        }
    }

    fn cell_h(&self) -> i32 {
        match self.icon_size_mode {
            0 => 78,
            2 => 108,
            _ => CELL_H,
        }
    }

    fn icon_px(&self) -> i32 {
        match self.icon_size_mode {
            0 => 28,
            2 => 48,
            _ => 36,
        }
    }

    fn load_icon_size(&mut self) {
        let path = format!("/Artan/Users/{}/Data/desktop_icon_size.cfg", self.username);
        self.icon_size_mode = 1;
        if let Some(bytes) = read_file_vec(&path) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                let low = txt.trim().to_ascii_lowercase();
                if low.contains("small") || low == "0" {
                    self.icon_size_mode = 0;
                } else if low.contains("large") || low == "2" {
                    self.icon_size_mode = 2;
                }
            }
        }
    }

    fn grid_dims(&self) -> (usize, usize) {
        let cw = self.cell_w();
        let ch = self.cell_h();
        let usable_w = (self.width - GRID_PAD * 2).max(cw);
        let usable_h = (self.height - GRID_PAD * 2).max(ch);
        ((usable_w / cw).max(1) as usize, (usable_h / ch).max(1) as usize)
    }

    fn cell_rect(&self, col: usize, row: usize) -> Rect {
        let cw = self.cell_w();
        let ch = self.cell_h();
        Rect::new(
            GRID_PAD + (col as i32) * cw,
            GRID_PAD + (row as i32) * ch,
            cw,
            ch,
        )
    }

    fn point_to_cell(&self, x: i32, y: i32) -> (usize, usize) {
        let (cols, rows) = self.grid_dims();
        let col = ((x - GRID_PAD) / self.cell_w()).clamp(0, (cols - 1) as i32) as usize;
        let row = ((y - GRID_PAD) / self.cell_h()).clamp(0, (rows - 1) as i32) as usize;
        (col, row)
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<usize> {
        for (i, sc) in self.shortcuts.iter().enumerate() {
            if self.cell_rect(sc.col, sc.row).inset(4, 4).contains(x, y) {
                return Some(i);
            }
        }
        None
    }

    /// Resolves a desktop shortcut at `idx` to `(target_dir, is_trash)` if items can be dropped into it.
    fn folder_target_dir(&self, idx: usize) -> Option<(String, bool)> {
        let sc = self.shortcuts.get(idx)?;
        if sc.id == "sys:trash" {
            return Some((sc.target_path.clone(), true));
        }
        if sc.source_file.to_ascii_lowercase().ends_with(ARTCUT_EXT) {
            if let Some(bytes) = read_file_vec(&sc.source_file) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    if let Some(cut) = ArtCutRef::parse(txt) {
                        if cut.kind == ArtCutKind::Folder
                            && stat_path(cut.target).map(|s| s.is_dir).unwrap_or(false)
                        {
                            return Some((String::from(cut.target), false));
                        }
                    }
                }
            }
            return None;
        }
        if stat_path(&sc.source_file).map(|s| s.is_dir).unwrap_or(false) {
            return Some((sc.source_file.clone(), false));
        }
        None
    }

    fn move_item_to_trash(&self, src: &str) -> bool {
        let trash_dir = format!("/Artan/Users/{}/.Trash", self.username);
        let _ = create_dir(&trash_dir);
        let name = src.rsplit('/').next().unwrap_or("item");
        let is_dir = stat_path(src).map(|s| s.is_dir).unwrap_or(false);
        let dst = unique_dest_path(&trash_dir, name, is_dir);
        let dst_name = dst.rsplit('/').next().unwrap_or(name);
        let info = format!("{}/{}.trashinfo", trash_dir, dst_name);
        let meta = format!("orig={}\n", src);
        if move_tree(src, &dst) {
            let _ = write_file(&info, meta.as_bytes());
            return true;
        }
        false
    }

    fn move_icons_into_folder(&mut self, indices: &[usize], target_idx: usize) -> bool {
        let Some((target_dir, is_trash)) = self.folder_target_dir(target_idx) else {
            return false;
        };
        let target_label = self
            .shortcuts
            .get(target_idx)
            .map(|sc| self.display_label(sc))
            .unwrap_or_else(|| String::from("Folder"));
        let mut moved_count = 0usize;
        for &idx in indices {
            let Some(sc) = self.shortcuts.get(idx) else {
                continue;
            };
            if sc.id == "sys:trash" || sc.source_file.is_empty() {
                continue;
            }
            if is_same_or_descendant(&sc.source_file, &target_dir) {
                continue;
            }
            if is_trash {
                if self.move_item_to_trash(&sc.source_file) {
                    moved_count += 1;
                }
                continue;
            }
            let Some(st) = stat_path(&sc.source_file) else {
                continue;
            };
            let leaf = sc.source_file.rsplit('/').next().unwrap_or("item");
            let direct = format!("{}/{}", target_dir.trim_end_matches('/'), leaf);
            let dst = if path_exists(&direct) {
                unique_dest_path(&target_dir, leaf, st.is_dir)
            } else {
                direct
            };
            if move_tree(&sc.source_file, &dst) {
                moved_count += 1;
            }
        }
        if moved_count > 0 {
            let _ = sync();
            self.sync_from_desktop_dir(false);
            self.save_positions();
            if let Some(g) = shell_get_desktop_gen() {
                self.last_gens = g;
            }
            notify(
                &target_label,
                &format!("Moved {} item(s)", moved_count),
                notify_tone::SUCCESS,
            );
            return true;
        }
        false
    }

    fn marquee_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        let lx = x0.min(x1);
        let ly = y0.min(y1);
        Rect::new(lx, ly, (x0 - x1).abs(), (y0 - y1).abs())
    }

    fn rects_intersect(a: Rect, b: Rect) -> bool {
        a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
    }

    fn icons_cfg_path(&self) -> String {
        format!("/Artan/Users/{}/Data/desktop_icons.cfg", self.username)
    }

    fn icon_from_name(name: &str, target: &str, kind: ArtCutKind) -> IconId {
        let low = name.trim().to_ascii_lowercase();
        let norm = low.strip_prefix("artan.").unwrap_or(&low);
        match norm {
            "terminal" => return IconId::Terminal,
            "filemanager" | "files" => return IconId::FileManager,
            "monitor" | "systemmonitor" => return IconId::SystemMonitor,
            "settings" | "appearance" => return IconId::Settings,
            "uikit" => return IconId::UiKit,
            "devices" | "devicemanager" => return IconId::DeviceManager,
            "notes" | "notepad" => return IconId::Notes,
            "calculator" => return IconId::Calculator,
            "installer" => return IconId::Installer,
            "folder" => return IconId::Folder,
            "photos" => return IconId::PhotosApp,
            "image" => return IconId::FileImage,
            "file" | "text" => return IconId::FileText,
            "video" => return IconId::VideoApp,
            "media" => return IconId::MediaApp,
            "audio" => return IconId::Audio,
            "clock" => return IconId::ClockApp,
            "archive" => return IconId::ArchiveApp,
            "capture" => return IconId::CaptureApp,
            "camera" => return IconId::CameraApp,
            _ => {}
        }
        if kind == ArtCutKind::Folder {
            return IconId::Folder;
        }
        Self::icon_for_filename(target, false)
    }

    fn icon_for_filename(name: &str, is_dir: bool) -> IconId {
        if is_dir {
            return IconId::Folder;
        }
        let low = name.to_ascii_lowercase();
        if low.ends_with(".png")
            || low.ends_with(".jpg")
            || low.ends_with(".jpeg")
            || low.ends_with(".gif")
            || low.ends_with(".webp")
            || low.ends_with(".bmp")
            || low.ends_with(".ico")
            || low.ends_with(".tga")
        {
            IconId::FileImage
        } else if is_video_extension(&low) {
            IconId::FileVideo
        } else if low.ends_with(".wav")
            || low.ends_with(".mp3")
            || low.ends_with(".ogg")
            || low.ends_with(".flac")
            || low.ends_with(".opus")
            || low.ends_with(".m4a")
            || low.ends_with(".aac")
        {
            IconId::Audio
        } else if low.ends_with(".artapp") || low.ends_with(".zip") || low.ends_with(".tar") {
            IconId::Package
        } else if low.ends_with(".txt")
            || low.ends_with(".cfg")
            || low.ends_with(".md")
            || low.ends_with(".log")
            || low.ends_with(".rs")
            || low.ends_with(".toml")
            || low.ends_with(".json")
        {
            IconId::FileText
        } else {
            IconId::FileBinary
        }
    }

    fn display_label(&self, sc: &ShortcutItem) -> String {
        if let Some(ref key) = sc.label_key {
            if let Some(tr) = translate_system(key) {
                return tr;
            }
        }
        if sc.target_path.to_ascii_lowercase().ends_with(".artapp") {
            if let Some(app) = self
                .installed_apps
                .iter()
                .find(|a| a.path.eq_ignore_ascii_case(&sc.target_path))
            {
                if !app.name.is_empty() {
                    return app.name.clone();
                }
            }
        }
        sc.label.clone()
    }

    fn seed_default_artcuts(&self) {
        let _ = create_dir(&self.desktop_dir);
        let defaults: &[(&str, &str, &str, &str, &str, usize, usize)] = &[
            ("Terminal.artcut", "Terminal", "shortcut.terminal", "/System/Apps/terminal.artapp", "terminal", 0, 0),
            ("Files.artcut", "Files", "shortcut.files", "/System/Apps/filemanager.artapp", "filemanager", 0, 1),
            ("Monitor.artcut", "Monitor", "shortcut.monitor", "/System/Apps/monitor.artapp", "monitor", 0, 2),
            ("Settings.artcut", "Settings", "shortcut.settings", "/System/Apps/settings.artapp", "settings", 0, 3),
            ("ArtanUI.artcut", "Artan UI", "shortcut.uikit", "/System/Apps/uikit.artapp", "uikit", 0, 4),
            ("Notepad.artcut", "Notepad", "shortcut.notepad", "/System/Apps/notepad.artapp", "notes", 1, 0),
            ("Devices.artcut", "Devices", "shortcut.devices", "/System/Apps/devices.artapp", "devices", 1, 1),
        ];
        for &(fname, name, nkey, target, icon, col, row) in defaults {
            let cut = ArtCutRef {
                version: 1,
                name,
                name_key: Some(nkey),
                kind: ArtCutKind::App,
                target,
                icon,
                args: "",
                col: Some(col),
                row: Some(row),
            };
            let mut body = String::new();
            let _ = cut.write_to(&mut body);
            let path = format!("{}/{}", self.desktop_dir, fname);
            let _ = write_file(&path, body.as_bytes());
        }
    }

    fn refresh_user_and_apps(&mut self) {
        if let Some(u) = shell_get_active_user() {
            self.username = u.username;
            self.desktop_dir = u.desktop_dir;
        }
        self.load_icon_size();
        self.installed_apps = shell_list_installed_apps();
    }

    fn sync_from_desktop_dir(&mut self, seed_if_empty: bool) {
        let _ = create_dir(&self.desktop_dir);
        let mut entries = list_dir_entries(&self.desktop_dir);
        if seed_if_empty && entries.is_empty() {
            self.seed_default_artcuts();
            entries = list_dir_entries(&self.desktop_dir);
        }

        let (cols, rows) = self.grid_dims();
        let max_c = cols.max(1);
        let max_r = rows.max(1);

        let mut saved_pos: Vec<(String, usize, usize)> = Vec::new();
        let cfg_path = self.icons_cfg_path();
        if let Some(bytes) = read_file_vec(&cfg_path).or_else(|| read_file_vec("/Data/Artan/desktop_icons.cfg")) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    let parts: Vec<&str> = line.trim().split(',').collect();
                    if parts.len() == 3 {
                        if let (Ok(c), Ok(r)) = (parts[1].parse::<usize>(), parts[2].parse::<usize>()) {
                            saved_pos.push((String::from(parts[0]), c, r));
                        }
                    }
                }
            }
        }

        let prev_sel: Vec<String> = self
            .shortcuts
            .iter()
            .filter(|s| s.selected)
            .map(|s| s.id.clone())
            .collect();

        entries.sort_by(|a, b| {
            let a_cut = a.name.to_ascii_lowercase().ends_with(ARTCUT_EXT);
            let b_cut = b.name.to_ascii_lowercase().ends_with(ARTCUT_EXT);
            b_cut
                .cmp(&a_cut)
                .then_with(|| b.is_dir.cmp(&a.is_dir))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });

        let mut next_list: Vec<ShortcutItem> = Vec::new();
        let mut occupied: Vec<(usize, usize)> = Vec::new();
        let find_free = |occ: &[(usize, usize)]| -> (usize, usize) {
            for c in 0..max_c {
                for r in 0..max_r {
                    if !occ.contains(&(c, r)) {
                        return (c, r);
                    }
                }
            }
            (0, 0)
        };

        for ent in entries {
            if ent.name.starts_with('.') {
                continue;
            }
            let full_path = format!("{}/{}", self.desktop_dir, ent.name);
            let low = ent.name.to_ascii_lowercase();
            let id = format!("desk:{}", low);

            if !ent.is_dir && low.ends_with(ARTCUT_EXT) {
                if let Some(bytes) = read_file_vec(&full_path) {
                    if let Ok(text) = core::str::from_utf8(&bytes) {
                        if let Some(cut) = ArtCutRef::parse(text) {
                            let pref = match (cut.col, cut.row) {
                                (Some(c), Some(r)) => Some((c.min(max_c - 1), r.min(max_r - 1))),
                                _ => saved_pos
                                    .iter()
                                    .find(|(sid, _, _)| sid == &id)
                                    .map(|(_, c, r)| ((*c).min(max_c - 1), (*r).min(max_r - 1))),
                            };
                            let (col, row) = match pref {
                                Some(p) if !occupied.contains(&p) => p,
                                _ => find_free(&occupied),
                            };
                            occupied.push((col, row));

                            let icon = Self::icon_from_name(cut.icon, cut.target, cut.kind);
                            next_list.push(ShortcutItem {
                                id: id.clone(),
                                label: String::from(cut.name),
                                label_key: cut.name_key.map(String::from),
                                source_file: full_path.clone(),
                                target_path: String::from(cut.target),
                                icon,
                                col,
                                row,
                                selected: prev_sel.contains(&id),
                            });
                            continue;
                        }
                    }
                }
            }

            let pref = saved_pos
                .iter()
                .find(|(sid, _, _)| sid == &id)
                .map(|(_, c, r)| ((*c).min(max_c - 1), (*r).min(max_r - 1)));
            let (col, row) = match pref {
                Some(p) if !occupied.contains(&p) => p,
                _ => find_free(&occupied),
            };
            occupied.push((col, row));

            next_list.push(ShortcutItem {
                id: id.clone(),
                label: ent.name.clone(),
                label_key: None,
                source_file: full_path.clone(),
                target_path: full_path,
                icon: Self::icon_for_filename(&ent.name, ent.is_dir),
                col,
                row,
                selected: prev_sel.contains(&id),
            });
        }

        // Persistent virtual Trash icon pinned to bottom-right slot unless user moved it.
        let trash_dir = format!("/Artan/Users/{}/.Trash", self.username);
        let _ = create_dir(&trash_dir);
        let trash_count = list_dir_entries(&trash_dir)
            .iter()
            .filter(|e| !e.name.ends_with(".trashinfo"))
            .count();
        let trash_id = String::from("sys:trash");
        let trash_pref = saved_pos
            .iter()
            .find(|(k, _, _)| k == &trash_id)
            .map(|(_, c, r)| (*c, *r))
            .unwrap_or((max_c.saturating_sub(1), max_r.saturating_sub(1)));
        let (tc, tr) = if !occupied.contains(&trash_pref) {
            trash_pref
        } else {
            find_free(&occupied)
        };
        occupied.push((tc, tr));
        next_list.push(ShortcutItem {
            id: trash_id.clone(),
            label: if trash_count > 0 {
                format!("Trash ({})", trash_count)
            } else {
                translate_system("desktop.trash").unwrap_or_else(|| String::from("Trash"))
            },
            label_key: None,
            source_file: trash_dir.clone(),
            target_path: trash_dir,
            icon: IconId::Trash,
            col: tc,
            row: tr,
            selected: prev_sel.contains(&trash_id),
        });

        self.shortcuts = next_list;
        if let Some(h) = self.hovered {
            if h >= self.shortcuts.len() {
                self.hovered = None;
            }
        }
        if let Some(g) = shell_get_desktop_gen() {
            self.last_gens = g;
        }
    }

    fn save_positions(&self) {
        let mut out = String::new();
        for sc in &self.shortcuts {
            out.push_str(&format!("{},{},{}\n", sc.id, sc.col, sc.row));
            if sc.source_file.to_ascii_lowercase().ends_with(ARTCUT_EXT) {
                if let Some(bytes) = read_file_vec(&sc.source_file) {
                    if let Ok(text) = core::str::from_utf8(&bytes) {
                        if let Some(mut cut) = ArtCutRef::parse(text) {
                            if cut.col != Some(sc.col) || cut.row != Some(sc.row) {
                                cut.col = Some(sc.col);
                                cut.row = Some(sc.row);
                                let mut body = String::new();
                                if cut.write_to(&mut body).is_ok() {
                                    let _ = write_file(&sc.source_file, body.as_bytes());
                                }
                            }
                        }
                    }
                }
            }
        }
        let data_dir = format!("/Artan/Users/{}/Data", self.username);
        let _ = create_dir(&data_dir);
        let _ = write_file(&self.icons_cfg_path(), out.as_bytes());
    }

    fn clamp_to_grid(&mut self) {
        let (cols, rows) = self.grid_dims();
        let max_c = cols.saturating_sub(1);
        let max_r = rows.saturating_sub(1);
        for sc in &mut self.shortcuts {
            sc.col = sc.col.min(max_c);
            sc.row = sc.row.min(max_r);
        }
    }

    fn launch_selected(&self) {
        for sc in &self.shortcuts {
            if sc.selected {
                let _ = shell_open_path(&sc.source_file);
            }
        }
    }

    fn find_nearest_free_cell(&self, pref_col: usize, pref_row: usize, skip_idx: Option<usize>) -> (usize, usize) {
        let (cols, rows) = self.grid_dims();
        let is_occ = |c: usize, r: usize| -> bool {
            self.shortcuts
                .iter()
                .enumerate()
                .any(|(i, s)| skip_idx != Some(i) && s.col == c && s.row == r)
        };
        let pc = pref_col.min(cols.saturating_sub(1));
        let pr = pref_row.min(rows.saturating_sub(1));
        if !is_occ(pc, pr) {
            return (pc, pr);
        }
        let mut best = (pc, pr);
        let mut best_dist = i32::MAX;
        for c in 0..cols {
            for r in 0..rows {
                if !is_occ(c, r) {
                    let d = (c as i32 - pc as i32).abs() + (r as i32 - pr as i32).abs();
                    if d < best_dist {
                        best_dist = d;
                        best = (c, r);
                    }
                }
            }
        }
        best
    }

    fn create_or_move_app_shortcut(&mut self, x: i32, y: i32, target_path: &str, name: &str, icon_name: &str) -> bool {
        let target = target_path.trim();
        if target.is_empty() {
            return false;
        }
        let (pref_c, pref_r) = self.point_to_cell(x, y);

        // If a desktop `.artcut` shortcut for this exact app already exists, move it to the drop cell!
        if let Some(existing_idx) = self.shortcuts.iter().position(|s| {
            s.source_file.to_ascii_lowercase().ends_with(ARTCUT_EXT)
                && s.target_path.eq_ignore_ascii_case(target)
        }) {
            let (nc, nr) = self.find_nearest_free_cell(pref_c, pref_r, Some(existing_idx));
            self.shortcuts[existing_idx].col = nc;
            self.shortcuts[existing_idx].row = nr;
            for (i, s) in self.shortcuts.iter_mut().enumerate() {
                s.selected = i == existing_idx;
            }
            self.save_positions();
            let disp = self.display_label(&self.shortcuts[existing_idx]);
            let ttl = translate_system("desktop.shortcut_moved_title")
                .unwrap_or_else(|| String::from("Desktop Shortcut Moved"));
            notify(&ttl, &disp, notify_tone::INFO);
            return true;
        }

        let (col, row) = self.find_nearest_free_cell(pref_c, pref_r, None);
        let stem = target
            .rsplit('/')
            .next()
            .unwrap_or("app")
            .trim_end_matches(".artapp")
            .trim_end_matches(".ARTAPP");
        let clean_slug: String = stem
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let base_slug = if clean_slug.is_empty() {
            String::from("AppShortcut")
        } else {
            clean_slug
        };

        let _ = create_dir(&self.desktop_dir);
        let mut fname = format!("{}{}", base_slug, ARTCUT_EXT);
        let mut full_path = format!("{}/{}", self.desktop_dir, fname);
        if read_file_vec(&full_path).is_some() {
            for n in 2..=99u32 {
                fname = format!("{}_{}{}", base_slug, n, ARTCUT_EXT);
                full_path = format!("{}/{}", self.desktop_dir, fname);
                if read_file_vec(&full_path).is_none() {
                    break;
                }
            }
        }

        let clean_name = if name.trim().is_empty() { stem } else { name.trim() };
        let raw_icon = if icon_name.trim().is_empty() { stem } else { icon_name.trim() };
        let clean_icon = raw_icon.strip_prefix("artan.").unwrap_or(raw_icon);
        let name_key_opt = match stem.to_ascii_lowercase().as_str() {
            "terminal" => Some("shortcut.terminal"),
            "filemanager" => Some("shortcut.files"),
            "monitor" => Some("shortcut.monitor"),
            "settings" => Some("shortcut.settings"),
            "uikit" => Some("shortcut.uikit"),
            "notepad" => Some("shortcut.notepad"),
            "devices" => Some("shortcut.devices"),
            "calculator" => Some("shortcut.calculator"),
            "photos" => Some("shortcut.photos"),
            "clock" => Some("shortcut.clock"),
            "video" => Some("shortcut.video"),
            "media" => Some("shortcut.media"),
            "archive" => Some("shortcut.archive"),
            "capture" => Some("shortcut.capture"),
            _ => None,
        };

        let cut = ArtCutRef {
            version: 1,
            name: clean_name,
            name_key: name_key_opt,
            kind: ArtCutKind::App,
            target,
            icon: clean_icon,
            args: "",
            col: Some(col),
            row: Some(row),
        };
        let mut body = String::new();
        if cut.write_to(&mut body).is_err() {
            return false;
        }
        if write_file(&full_path, body.as_bytes()).is_none() {
            return false;
        }

        self.sync_from_desktop_dir(false);
        let new_id = format!("desk:{}", fname.to_ascii_lowercase());
        let mut disp_name = String::from(clean_name);
        for sc in &mut self.shortcuts {
            sc.selected = sc.id == new_id;
            if sc.selected {
                sc.col = col;
                sc.row = row;
            }
        }
        if let Some(sc) = self.shortcuts.iter().find(|s| s.id == new_id) {
            disp_name = self.display_label(sc);
        }
        self.save_positions();
        let ttl = translate_system("desktop.shortcut_created_title")
            .unwrap_or_else(|| String::from("Desktop Shortcut Created"));
        notify(&ttl, &disp_name, notify_tone::SUCCESS);
        true
    }

    fn commit_icon_move(&mut self, anchor_idx: usize, indices: &[usize], mx: i32, my: i32) {
        let Some(anchor) = self.shortcuts.get(anchor_idx) else {
            return;
        };
        let (cols, rows) = self.grid_dims();
        let (target_c, target_r) = self.point_to_cell(mx, my);
        let dcol = target_c as i32 - anchor.col as i32;
        let drow = target_r as i32 - anchor.row as i32;
        if dcol == 0 && drow == 0 {
            return;
        }

        let mut static_occ: Vec<(usize, usize)> = Vec::new();
        for (i, sc) in self.shortcuts.iter().enumerate() {
            if !indices.contains(&i) {
                static_occ.push((sc.col, sc.row));
            }
        }

        let mut moved_occ: Vec<(usize, usize)> = Vec::new();
        for &idx in indices {
            let Some(sc) = self.shortcuts.get(idx) else {
                continue;
            };
            let nc = (sc.col as i32 + dcol).clamp(0, (cols - 1) as i32) as usize;
            let nr = (sc.row as i32 + drow).clamp(0, (rows - 1) as i32) as usize;
            let mut chosen = (nc, nr);
            if static_occ.contains(&chosen) || moved_occ.contains(&chosen) {
                'search: for c in 0..cols {
                    for r in 0..rows {
                        if !static_occ.contains(&(c, r)) && !moved_occ.contains(&(c, r)) {
                            chosen = (c, r);
                            break 'search;
                        }
                    }
                }
            }
            moved_occ.push(chosen);
            self.shortcuts[idx].col = chosen.0;
            self.shortcuts[idx].row = chosen.1;
        }
        self.save_positions();
    }

    fn inline_rename_rect(&self, idx: usize) -> Option<Rect> {
        let sc = self.shortcuts.get(idx)?;
        let cell = self.cell_rect(sc.col, sc.row).inset(2, 4);
        let icon_sz = self.icon_px();
        let w = (cell.w + 24).max(112);
        let x = (cell.x + (cell.w - w) / 2).clamp(4, (self.width - w - 4).max(4));
        let y = (cell.y + icon_sz + 10).clamp(4, (self.height - 30).max(4));
        Some(Rect::new(x, y, w, 26))
    }

    fn begin_inline_rename_selected(&mut self) -> bool {
        let Some(idx) = self.shortcuts.iter().position(|s| s.selected) else {
            return false;
        };
        let is_artcut = self.shortcuts[idx]
            .source_file
            .to_ascii_lowercase()
            .ends_with(ARTCUT_EXT);
        let is_dir = stat_path(&self.shortcuts[idx].source_file)
            .map(|s| s.is_dir)
            .unwrap_or(false);
        let initial = if is_artcut {
            self.display_label(&self.shortcuts[idx])
        } else {
            self.shortcuts[idx].label.clone()
        };
        let mut input = TextInput::new("").with_max_len(180).with_value(&initial);
        input.select_filename_stem(is_artcut || is_dir);
        self.drag = None;
        self.inline_rename = Some(DesktopInlineRename { idx, input });
        true
    }

    fn commit_inline_rename(&mut self) -> bool {
        let Some(st) = self.inline_rename.take() else {
            return false;
        };
        let clean = st.input.text.trim().trim_matches('/');
        if clean.is_empty() || clean.contains('/') || clean == "." || clean == ".." {
            return true;
        }
        let Some(sc_clone) = self.shortcuts.get(st.idx).cloned() else {
            return true;
        };
        let col = sc_clone.col;
        let row = sc_clone.row;

        if sc_clone.source_file.to_ascii_lowercase().ends_with(ARTCUT_EXT) {
            if let Some(bytes) = read_file_vec(&sc_clone.source_file) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    if let Some(parsed) = ArtCutRef::parse(txt) {
                        let updated = ArtCutRef {
                            version: parsed.version,
                            name: clean,
                            name_key: None,
                            kind: parsed.kind,
                            target: parsed.target,
                            icon: parsed.icon,
                            args: parsed.args,
                            col: Some(col),
                            row: Some(row),
                        };
                        let mut body = String::new();
                        if updated.write_to(&mut body).is_ok()
                            && write_file(&sc_clone.source_file, body.as_bytes()).is_some()
                        {
                            let _ = sync();
                            if let Some(sc) = self.shortcuts.get_mut(st.idx) {
                                sc.label = String::from(clean);
                                sc.label_key = None;
                            }
                            self.save_positions();
                            if let Some(g) = shell_get_desktop_gen() {
                                self.last_gens = g;
                            }
                        }
                    }
                }
            }
            return true;
        }

        let new_path = format!("{}/{}", self.desktop_dir, clean);
        if new_path == sc_clone.source_file {
            return true;
        }
        let case_only = new_path.eq_ignore_ascii_case(&sc_clone.source_file);
        if !case_only && path_exists(&new_path) {
            let ttl = translate_system("common.rename").unwrap_or_else(|| String::from("Rename"));
            notify(&ttl, &format!("'{}' already exists", clean), notify_tone::WARNING);
            return true;
        }
        if rename_path(&sc_clone.source_file, &new_path) {
            let _ = sync();
            if let Some(sc) = self.shortcuts.get_mut(st.idx) {
                sc.id = format!("desk:{}", clean.to_ascii_lowercase());
                sc.label = String::from(clean);
                sc.label_key = None;
                sc.source_file = new_path.clone();
                sc.target_path = new_path;
                sc.col = col;
                sc.row = row;
            }
            self.save_positions();
            if let Some(g) = shell_get_desktop_gen() {
                self.last_gens = g;
            }
        }
        true
    }

    fn copy_selected_to_clipboard(&mut self, is_cut: bool) -> bool {
        let paths: Vec<String> = self
            .shortcuts
            .iter()
            .filter(|s| s.selected && !s.source_file.is_empty())
            .map(|s| s.source_file.clone())
            .collect();
        if paths.is_empty() {
            return false;
        }
        if clipboard_set_files(&paths, is_cut) {
            let ttl = if is_cut {
                translate_system("common.cut").unwrap_or_else(|| String::from("Cut"))
            } else {
                translate_system("common.copy").unwrap_or_else(|| String::from("Copy"))
            };
            notify(&ttl, &format!("{} item(s)", paths.len()), notify_tone::INFO);
            return true;
        }
        false
    }

    fn paste_clipboard_to_desktop(&mut self, win: &mut ArtanWindow, at_pos: Option<(i32, i32)>) -> bool {
        let _ = create_dir(&self.desktop_dir);
        let (pref_c, pref_r) = at_pos
            .map(|(x, y)| self.point_to_cell(x, y))
            .unwrap_or((0, 0));

        if let Some((paths, is_cut)) = clipboard_get_files() {
            win.setCursor(cursor_kind::WAIT);
            let mut placed: Vec<(String, (usize, usize))> = Vec::new();
            let mut extra_occ: Vec<(usize, usize)> = self.shortcuts.iter().map(|s| (s.col, s.row)).collect();
            let (cols, rows) = self.grid_dims();

            for src in &paths {
                let Some(st) = stat_path(src) else {
                    continue;
                };
                let base = src.rsplit('/').next().unwrap_or("item");
                let dst = if is_cut {
                    let direct = format!("{}/{}", self.desktop_dir, base);
                    if direct.eq_ignore_ascii_case(src) {
                        continue;
                    }
                    if path_exists(&direct) {
                        unique_dest_path(&self.desktop_dir, base, st.is_dir)
                    } else {
                        direct
                    }
                } else {
                    unique_dest_path(&self.desktop_dir, base, st.is_dir)
                };
                let ok = if is_cut {
                    move_tree(src, &dst)
                } else {
                    copy_tree(src, &dst)
                };
                if ok {
                    // Pick nearest free grid cell to preferred drop/right-click location
                    let mut chosen = (pref_c, pref_r);
                    let mut best_dist = i32::MAX;
                    for c in 0..cols {
                        for r in 0..rows {
                            if extra_occ.contains(&(c, r)) {
                                continue;
                            }
                            let d = (c as i32 - pref_c as i32).abs() + (r as i32 - pref_r as i32).abs();
                            if d < best_dist {
                                best_dist = d;
                                chosen = (c, r);
                            }
                        }
                    }
                    extra_occ.push(chosen);
                    let leaf_low = dst
                        .rsplit('/')
                        .next()
                        .unwrap_or(base)
                        .to_ascii_lowercase();
                    placed.push((format!("desk:{}", leaf_low), chosen));
                }
            }

            if is_cut && !placed.is_empty() {
                clipboard_clear_if_cut();
            }
            let _ = sync();
            win.setCursor(cursor_kind::ARROW);

            if !placed.is_empty() {
                self.sync_from_desktop_dir(false);
                for sc in &mut self.shortcuts {
                    sc.selected = false;
                }
                for (id, (c, r)) in &placed {
                    if let Some(sc) = self.shortcuts.iter_mut().find(|s| s.id == *id) {
                        sc.col = *c;
                        sc.row = *r;
                        sc.selected = true;
                    }
                }
                self.save_positions();
                if let Some(g) = shell_get_desktop_gen() {
                    self.last_gens = g;
                }
                let ttl = translate_system("common.paste").unwrap_or_else(|| String::from("Paste"));
                notify(&ttl, &format!("{} item(s)", placed.len()), notify_tone::SUCCESS);
                return true;
            }
            return false;
        }

        // Plain UTF-8 text clipboard -> create Clipboard.txt on Desktop
        let (clip_text, _) = clipboard_get_with_mime();
        if !clip_text.is_empty() {
            let dst = unique_dest_path(&self.desktop_dir, "Clipboard.txt", false);
            if write_file(&dst, clip_text.as_bytes()).is_some() {
                let _ = sync();
                let cell = self.find_nearest_free_cell(pref_c, pref_r, None);
                self.sync_from_desktop_dir(false);
                let leaf_low = dst.rsplit('/').next().unwrap_or("clipboard.txt").to_ascii_lowercase();
                let new_id = format!("desk:{}", leaf_low);
                for sc in &mut self.shortcuts {
                    sc.selected = sc.id == new_id;
                    if sc.selected {
                        sc.col = cell.0;
                        sc.row = cell.1;
                    }
                }
                self.save_positions();
                if let Some(g) = shell_get_desktop_gen() {
                    self.last_gens = g;
                }
                return true;
            }
        }
        false
    }

    fn create_new_item_inline(&mut self, is_folder: bool) -> bool {
        let _ = create_dir(&self.desktop_dir);
        let (pref_c, pref_r) = self
            .last_menu_pos
            .take()
            .map(|(x, y)| self.point_to_cell(x, y))
            .unwrap_or((0, 0));
        let cell = self.find_nearest_free_cell(pref_c, pref_r, None);
        let base = if is_folder {
            translate_system("filemanager.new_folder_default")
                .unwrap_or_else(|| String::from("New Folder"))
        } else {
            translate_system("desktop.ctx.new_text_default")
                .unwrap_or_else(|| String::from("New Text Document.txt"))
        };
        let mut fname = base.clone();
        let mut full = format!("{}/{}", self.desktop_dir, fname);
        if path_exists(&full) {
            let (stem, ext) = if !is_folder {
                match base.rfind('.') {
                    Some(dot) if dot > 0 => (&base[..dot], &base[dot..]),
                    _ => (base.as_str(), ""),
                }
            } else {
                (base.as_str(), "")
            };
            for n in 2..=999u32 {
                fname = format!("{} ({}){}", stem, n, ext);
                full = format!("{}/{}", self.desktop_dir, fname);
                if !path_exists(&full) {
                    break;
                }
            }
        }
        let created = if is_folder {
            create_dir(&full)
        } else {
            write_file(&full, b"").is_some()
        };
        if !created {
            return false;
        }
        let _ = sync();
        self.sync_from_desktop_dir(false);
        let new_id = format!("desk:{}", fname.to_ascii_lowercase());
        for sc in &mut self.shortcuts {
            sc.selected = sc.id == new_id;
            if sc.selected {
                sc.col = cell.0;
                sc.row = cell.1;
            }
        }
        self.save_positions();
        if let Some(g) = shell_get_desktop_gen() {
            self.last_gens = g;
        }
        self.begin_inline_rename_selected()
    }

    fn delete_selected_items(&mut self) -> bool {
        let mut removed_any = false;
        for sc in &self.shortcuts {
            if sc.selected && remove_tree(&sc.source_file) {
                removed_any = true;
            }
        }
        if removed_any {
            let _ = sync();
            self.shortcuts.retain(|s| !s.selected);
            self.save_positions();
            if let Some(g) = shell_get_desktop_gen() {
                self.last_gens = g;
            }
        }
        removed_any
    }
}

impl AppHandler for DesktopShell {
    fn onCreate(&mut self, _win: &mut ArtanWindow) {
        let _ = shell_register_desktop();
        self.refresh_user_and_apps();
        self.sync_from_desktop_dir(true);
    }

    fn onWorkAreaChanged(
        &mut self,
        _win: &mut ArtanWindow,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) {
        self.wa_x = x;
        self.wa_y = y;
        self.width = width.max(160);
        self.height = height.max(64);
        self.clamp_to_grid();
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width.max(160);
        self.height = height.max(64);
        self.clamp_to_grid();
    }

    fn onLanguageChanged(&mut self, _win: &mut ArtanWindow) {
        self.installed_apps = shell_list_installed_apps();
    }

    fn onShellCommand(&mut self, win: &mut ArtanWindow, cmd: i32) -> bool {
        match cmd {
            shell_cmd::OPEN_SELECTED => {
                self.launch_selected();
                false
            }
            shell_cmd::COPY_SELECTED => self.copy_selected_to_clipboard(false),
            shell_cmd::CUT_SELECTED => self.copy_selected_to_clipboard(true),
            shell_cmd::PASTE_AT_DESKTOP => {
                let pos = self.last_menu_pos.take();
                self.paste_clipboard_to_desktop(win, pos)
            }
            shell_cmd::RENAME_SELECTED => self.begin_inline_rename_selected(),
            shell_cmd::DELETE_SELECTED => self.delete_selected_items(),
            shell_cmd::NEW_FOLDER_INLINE => self.create_new_item_inline(true),
            shell_cmd::NEW_TEXT_INLINE => self.create_new_item_inline(false),
            shell_cmd::RESET_SHORTCUTS => {
                self.seed_default_artcuts();
                self.sync_from_desktop_dir(false);
                true
            }
            shell_cmd::RELOAD_DESKTOP => {
                self.refresh_user_and_apps();
                self.sync_from_desktop_dir(true);
                true
            }
            shell_cmd::DND_SOURCE_REFRESH => {
                self.dnd_refresh_at_ms = Some(uptime_ms().saturating_add(220));
                false
            }
            shell_cmd::SIMULATE_CRASH => {
                // Deliberate Ring 3 page fault to verify kernel Shell Watchdog auto-recovery live.
                unsafe {
                    core::ptr::write_volatile(0x10 as *mut u64, 0xDEAD_BEEF);
                }
                false
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if let Some(at) = self.dnd_refresh_at_ms {
            if now_ms >= at {
                self.dnd_refresh_at_ms = None;
                self.sync_from_desktop_dir(false);
                return true;
            }
        }
        if now_ms.saturating_sub(self.last_poll_ms) < 220 {
            return false;
        }
        self.last_poll_ms = now_ms;
        if let Some(gens) = shell_get_desktop_gen() {
            if gens != self.last_gens {
                let user_changed = gens.1 != self.last_gens.1;
                let reset_req = gens.2 != self.last_gens.2;
                self.last_gens = gens;
                if user_changed {
                    self.refresh_user_and_apps();
                }
                if reset_req {
                    self.seed_default_artcuts();
                }
                self.sync_from_desktop_dir(user_changed);
                return true;
            }
        }
        false
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, left_held: bool) -> bool {
        if x < 0 || y < 0 {
            win.setCursor(cursor_kind::ARROW);
            if self.hovered.take().is_some() {
                return true;
            }
            return false;
        }

        if let Some(edit_r) = self
            .inline_rename
            .as_ref()
            .and_then(|st| self.inline_rename_rect(st.idx))
        {
            if let Some(ref mut st) = self.inline_rename {
                let (dirty, _) = st.input.interact(edit_r, PointerEvent::Move { x, y });
                if edit_r.contains(x, y) {
                    win.setCursor(cursor_kind::IBEAM);
                    return dirty;
                }
                if dirty {
                    return true;
                }
            }
        }

        if left_held {
            if let Some(mut drag) = self.drag.take() {
                let dirty = match &mut drag {
                    DragState::Marquee { x0, y0, x1, y1 } => {
                        if *x1 != x || *y1 != y {
                            *x1 = x;
                            *y1 = y;
                            let mbox = Self::marquee_rect(*x0, *y0, *x1, *y1);
                            for i in 0..self.shortcuts.len() {
                                let cr = self
                                    .cell_rect(self.shortcuts[i].col, self.shortcuts[i].row)
                                    .inset(6, 6);
                                self.shortcuts[i].selected = Self::rects_intersect(mbox, cr);
                            }
                            true
                        } else {
                            false
                        }
                    }
                    DragState::MoveIcons {
                        indices,
                        start_mx,
                        start_my,
                        mx,
                        my,
                        moved,
                        drop_folder_idx,
                        ..
                    } => {
                        if (*start_mx - x).abs() > 4 || (*start_my - y).abs() > 4 {
                            *moved = true;
                        }
                        let mut changed = *mx != x || *my != y;
                        *mx = x;
                        *my = y;
                        if *moved && shell_has_window_at(self.wa_x + x, self.wa_y + y) {
                            let paths: Vec<String> = indices
                                .iter()
                                .filter_map(|&di| self.shortcuts.get(di))
                                .filter(|s| s.id != "sys:trash" && !s.source_file.is_empty())
                                .map(|s| s.source_file.clone())
                                .collect();
                            if !paths.is_empty() {
                                let joined = paths.join("\n");
                                let _ = win.beginDrag(&joined, clipboard_mime::FILE_CUT);
                                self.hovered = None;
                                return true;
                            }
                        }
                        let next_drop = if *moved {
                            self.hit_test(x, y)
                                .filter(|ti| !indices.contains(ti))
                                .and_then(|ti| {
                                    let (target_dir, _) = self.folder_target_dir(ti)?;
                                    let any_valid = indices.iter().any(|&di| {
                                        self.shortcuts
                                            .get(di)
                                            .map(|s| {
                                                s.id != "sys:trash"
                                                    && !s.source_file.is_empty()
                                                    && !is_same_or_descendant(&s.source_file, &target_dir)
                                            })
                                            .unwrap_or(false)
                                    });
                                    if any_valid { Some(ti) } else { None }
                                })
                        } else {
                            None
                        };
                        if *drop_folder_idx != next_drop {
                            *drop_folder_idx = next_drop;
                            changed = true;
                        }
                        changed
                    }
                };
                self.drag = Some(drag);
                return dirty;
            }
        }

        let new_hov = self.hit_test(x, y);
        win.setCursor(if new_hov.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        if new_hov != self.hovered {
            self.hovered = new_hov;
            return true;
        }
        false
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        if let Some(edit_r) = self
            .inline_rename
            .as_ref()
            .and_then(|st| self.inline_rename_rect(st.idx))
        {
            if button == 1 && edit_r.contains(x, y) {
                if let Some(ref mut st) = self.inline_rename {
                    let _ = st.input.interact(edit_r, PointerEvent::Down { x, y, button });
                    win.setCursor(cursor_kind::IBEAM);
                    return true;
                }
            } else {
                let _ = self.commit_inline_rename();
            }
        }

        let hit = self.hit_test(x, y);

        if button == 2 {
            self.last_menu_pos = Some((x, y));
            let mut dirty = false;
            let on_sc = if let Some(idx) = hit {
                if !self.shortcuts[idx].selected {
                    for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                        sc.selected = i == idx;
                    }
                    dirty = true;
                }
                true
            } else {
                for sc in &mut self.shortcuts {
                    if sc.selected {
                        sc.selected = false;
                        dirty = true;
                    }
                }
                false
            };
            let _ = shell_open_desktop_menu(self.wa_x + x, self.wa_y + y, on_sc);
            return dirty;
        }

        if button != 1 {
            return false;
        }

        let now = uptime_ms();
        if let Some(idx) = hit {
            let sel_count = self.shortcuts.iter().filter(|s| s.selected).count();
            let collapse_on_release = self.shortcuts[idx].selected && sel_count > 1;
            if !self.shortcuts[idx].selected {
                for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                    sc.selected = i == idx;
                }
            }

            if let Some((prev_idx, prev_ms)) = self.last_click {
                if prev_idx == idx && now.saturating_sub(prev_ms) <= DOUBLE_CLICK_MS {
                    self.last_click = None;
                    self.drag = None;
                    let _ = shell_open_path(&self.shortcuts[idx].source_file);
                    return true;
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
            self.drag = Some(DragState::MoveIcons {
                anchor_idx: idx,
                indices,
                start_mx: x,
                start_my: y,
                mx: x,
                my: y,
                moved: false,
                collapse_on_release,
                drop_folder_idx: None,
            });
            true
        } else {
            self.last_click = None;
            for sc in &mut self.shortcuts {
                sc.selected = false;
            }
            self.drag = Some(DragState::Marquee {
                x0: x,
                y0: y,
                x1: x,
                y1: y,
            });
            true
        }
    }

    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        if let Some(edit_r) = self
            .inline_rename
            .as_ref()
            .and_then(|st| self.inline_rename_rect(st.idx))
        {
            if let Some(ref mut st) = self.inline_rename {
                let (dirty, _) = st.input.interact(edit_r, PointerEvent::Up { x, y, button });
                if dirty {
                    return true;
                }
            }
        }
        let Some(drag) = self.drag.take() else {
            return false;
        };
        match drag {
            DragState::Marquee { .. } => true,
            DragState::MoveIcons {
                anchor_idx,
                indices,
                moved,
                collapse_on_release,
                drop_folder_idx,
                ..
            } => {
                if moved {
                    if let Some(target_idx) = drop_folder_idx {
                        if !self.move_icons_into_folder(&indices, target_idx) {
                            self.commit_icon_move(anchor_idx, &indices, x, y);
                        }
                    } else {
                        self.commit_icon_move(anchor_idx, &indices, x, y);
                    }
                } else if collapse_on_release {
                    for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                        sc.selected = i == anchor_idx;
                    }
                }
                true
            }
        }
    }

    fn onDrop(&mut self, win: &mut ArtanWindow, x: i32, y: i32, mime: u32, payload: &str) -> bool {
        if mime == clipboard_mime::APP_SHORTCUT {
            let line = payload.lines().next().unwrap_or(payload).trim();
            let mut parts = line.split('|');
            let path = parts.next().unwrap_or("").trim();
            let name = parts.next().unwrap_or("").trim();
            let icon = parts.next().unwrap_or("").trim();
            return self.create_or_move_app_shortcut(x, y, path, name, icon);
        }
        if mime == clipboard_mime::FILE_PATHS || mime == clipboard_mime::FILE_CUT {
            let lines: Vec<&str> = payload
                .lines()
                .map(|l| l.trim())
                .filter(|l| l.starts_with('/'))
                .collect();
            if lines.is_empty() {
                return false;
            }
            let drop_folder = self
                .hit_test(x, y)
                .and_then(|ti| {
                    let (dir, is_tr) = self.folder_target_dir(ti)?;
                    let lbl = self.display_label(&self.shortcuts[ti]);
                    Some((dir, lbl, is_tr))
                });

            if drop_folder.is_none() && lines.len() == 1 {
                let line = lines[0];
                let low = line.to_ascii_lowercase();
                if low.ends_with(".artapp")
                    && (low.starts_with("/system/apps/") || low.starts_with("/artan/apps/"))
                {
                    let stem = line
                        .rsplit('/')
                        .next()
                        .unwrap_or("App")
                        .trim_end_matches(".artapp")
                        .trim_end_matches(".ARTAPP");
                    return self.create_or_move_app_shortcut(x, y, line, stem, stem);
                }
            }

            win.setCursor(cursor_kind::WAIT);
            if let Some((target_dir, target_label, is_trash)) = drop_folder {
                let mut count = 0usize;
                for src in &lines {
                    if is_same_or_descendant(src, &target_dir) {
                        continue;
                    }
                    if is_trash {
                        if self.move_item_to_trash(src) {
                            count += 1;
                        }
                        continue;
                    }
                    let Some(st) = stat_path(src) else {
                        continue;
                    };
                    let base = src.rsplit('/').next().unwrap_or("item");
                    let direct = format!("{}/{}", target_dir.trim_end_matches('/'), base);
                    let dst = if path_exists(&direct) {
                        unique_dest_path(&target_dir, base, st.is_dir)
                    } else {
                        direct
                    };
                    let is_sys = src.to_ascii_lowercase().starts_with("/system/");
                    let ok = if mime == clipboard_mime::FILE_CUT && !is_sys {
                        move_tree(src, &dst)
                    } else {
                        copy_tree(src, &dst)
                    };
                    if ok {
                        count += 1;
                    }
                }
                let _ = sync();
                win.setCursor(cursor_kind::ARROW);
                if count > 0 {
                    self.sync_from_desktop_dir(false);
                    if let Some(g) = shell_get_desktop_gen() {
                        self.last_gens = g;
                    }
                    notify(
                        &target_label,
                        &format!("Dropped {} item(s)", count),
                        notify_tone::SUCCESS,
                    );
                    return true;
                }
                return false;
            }

            // Drop onto empty Desktop area (supports single or multi-file drag from File Manager)
            let (pc, pr) = self.point_to_cell(x, y);
            let mut placed: Vec<(String, (usize, usize))> = Vec::new();
            let mut occ: Vec<(usize, usize)> = self.shortcuts.iter().map(|s| (s.col, s.row)).collect();
            let (cols, rows) = self.grid_dims();
            for src in &lines {
                let Some(st) = stat_path(src) else {
                    continue;
                };
                let is_sys = src.to_ascii_lowercase().starts_with("/system/");
                let do_move = mime == clipboard_mime::FILE_CUT && !is_sys;
                let base = src.rsplit('/').next().unwrap_or("item");
                let direct = format!("{}/{}", self.desktop_dir.trim_end_matches('/'), base);
                if do_move && direct.eq_ignore_ascii_case(src) {
                    continue;
                }
                let dst = if do_move && !path_exists(&direct) {
                    direct
                } else {
                    unique_dest_path(&self.desktop_dir, base, st.is_dir)
                };
                let ok = if do_move {
                    move_tree(src, &dst)
                } else {
                    copy_tree(src, &dst)
                };
                if ok {
                    let mut chosen = (pc, pr);
                    let mut best_d = i32::MAX;
                    for c in 0..cols {
                        for r in 0..rows {
                            if occ.contains(&(c, r)) {
                                continue;
                            }
                            let d = (c as i32 - pc as i32).abs() + (r as i32 - pr as i32).abs();
                            if d < best_d {
                                best_d = d;
                                chosen = (c, r);
                            }
                        }
                    }
                    occ.push(chosen);
                    let leaf_low = dst.rsplit('/').next().unwrap_or(base).to_ascii_lowercase();
                    placed.push((format!("desk:{}", leaf_low), chosen));
                }
            }
            let _ = sync();
            win.setCursor(cursor_kind::ARROW);
            if !placed.is_empty() {
                self.sync_from_desktop_dir(false);
                for sc in &mut self.shortcuts {
                    sc.selected = false;
                }
                for (id, (c, r)) in &placed {
                    if let Some(sc) = self.shortcuts.iter_mut().find(|s| s.id == *id) {
                        sc.col = *c;
                        sc.row = *r;
                        sc.selected = true;
                    }
                }
                self.save_positions();
                if let Some(g) = shell_get_desktop_gen() {
                    self.last_gens = g;
                }
                return true;
            }
        }
        false
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.inline_rename.is_some() {
            if ch == keys::ESC {
                self.inline_rename = None;
                return true;
            }
            if ch == keys::ENTER || ch == '\r' {
                return self.commit_inline_rename();
            }
            let edit_r = self
                .inline_rename
                .as_ref()
                .and_then(|st| self.inline_rename_rect(st.idx));
            if let Some(ref mut st) = self.inline_rename {
                let _ = st.input.handle_key_ex(edit_r, ch);
                return true;
            }
            return true;
        }

        match ch {
            '\n' | '\r' => {
                self.launch_selected();
                false
            }
            keys::F2 => self.begin_inline_rename_selected(),
            keys::F5 => {
                self.sync_from_desktop_dir(false);
                true
            }
            keys::CTRL_C => self.copy_selected_to_clipboard(false),
            keys::CTRL_X => self.copy_selected_to_clipboard(true),
            keys::CTRL_V => self.paste_clipboard_to_desktop(win, self.last_menu_pos),
            '\x1b' => {
                let mut changed = self.drag.take().is_some();
                clipboard_clear_if_cut();
                for sc in &mut self.shortcuts {
                    if sc.selected {
                        sc.selected = false;
                        changed = true;
                    }
                }
                changed
            }
            keys::CTRL_A => {
                for sc in &mut self.shortcuts {
                    sc.selected = true;
                }
                !self.shortcuts.is_empty()
            }
            keys::DELETE => self.delete_selected_items(),
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let cut_paths: Vec<String> = match clipboard_get_files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        };
        let renaming_idx = self.inline_rename.as_ref().map(|r| r.idx);

        let drop_target_idx = match &self.drag {
            Some(DragState::MoveIcons {
                moved: true,
                drop_folder_idx,
                ..
            }) => *drop_folder_idx,
            _ => None,
        };

        for (i, sc) in self.shortcuts.iter().enumerate() {
            let cell = self.cell_rect(sc.col, sc.row).inset(4, 4);
            let being_dragged = matches!(
                &self.drag,
                Some(DragState::MoveIcons { indices, moved: true, .. }) if indices.contains(&i)
            );
            let is_cut = cut_paths
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&sc.source_file));
            let alpha: u8 = if being_dragged {
                110
            } else if is_cut {
                122
            } else {
                255
            };
            let is_drop = drop_target_idx == Some(i);
            let is_hov = !being_dragged && self.hovered == Some(i);

            if is_drop {
                canvas.fill_rounded_rect(cell, 12, theme.accent.with_alpha(96));
                canvas.stroke_rounded_rect(cell, 12, theme.border_focus.with_alpha(245));
                canvas.stroke_rounded_rect(cell.inset(1, 1), 11, theme.accent.with_alpha(220));
            } else if sc.selected {
                canvas.fill_rounded_rect(cell, 12, theme.accent.with_alpha(68));
            } else if is_hov {
                let bg = if theme.is_light {
                    Color::rgba(255, 255, 255, 112)
                } else {
                    theme.surface_alt.with_alpha(118)
                };
                canvas.fill_rounded_rect(cell, 12, bg);
            }

            let icon_sz = self.icon_px();
            let lift = if is_hov { 2 } else { 0 };
            let ix = cell.x + (cell.w - icon_sz) / 2;
            let iy = cell.y + 8 - lift;
            draw_icon(canvas, theme, sc.icon, ix, iy, icon_sz, alpha);

            if renaming_idx != Some(i) {
                let label = self.display_label(sc);
                let tw = Canvas::measure_text(&label, 1);
                let tx = cell.x + ((cell.w - tw) / 2).max(4);
                let ty = cell.y + icon_sz + 16;
                let shadow = Color::rgb(4, 6, 12);
                let fg = if is_cut {
                    Color::rgba(235, 240, 248, 168)
                } else {
                    Color::rgb(250, 252, 255)
                };
                canvas.draw_text(tx, ty + 1, &label, shadow, cell.w - 8);
                canvas.draw_text(tx + 1, ty + 1, &label, shadow, cell.w - 8);
                canvas.draw_text(tx, ty, &label, fg, cell.w - 8);
            }
        }

        // Windows-style inline rename box rendered directly on top of the icon's label pill
        if let Some(ref st) = self.inline_rename {
            if let Some(edit_r) = self.inline_rename_rect(st.idx) {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                } else {
                    theme.surface.with_alpha(250)
                };
                canvas.fill_rounded_rect(edit_r, 7, bg);
                st.input.draw(canvas, theme, edit_r);
            }
        }

        match &self.drag {
            Some(DragState::MoveIcons {
                indices,
                start_mx,
                start_my,
                mx,
                my,
                moved: true,
                drop_folder_idx,
                ..
            }) => {
                let dx = *mx - *start_mx;
                let dy = *my - *start_my;
                for &idx in indices {
                    if let Some(sc) = self.shortcuts.get(idx) {
                        let base = self.cell_rect(sc.col, sc.row).inset(4, 4);
                        let gr = Rect::new(base.x + dx, base.y + dy, base.w, base.h);
                        canvas.fill_rounded_rect(gr, 10, theme.accent.with_alpha(118));
                        canvas.stroke_rounded_rect(gr, 10, theme.border_focus.with_alpha(230));
                        let icon_sz = 32;
                        draw_icon(
                            canvas,
                            theme,
                            sc.icon,
                            gr.x + (gr.w - icon_sz) / 2,
                            gr.y + 10,
                            icon_sz,
                            236,
                        );
                        let label = self.display_label(sc);
                        let tw = Canvas::measure_text(&label, 1);
                        let tx = gr.x + ((gr.w - tw) / 2).max(4);
                        canvas.draw_text(tx, gr.y + 52, &label, Color::rgb(255, 255, 255), gr.w - 8);
                    }
                }
                if let Some(ti) = *drop_folder_idx {
                    if let Some(target_sc) = self.shortcuts.get(ti) {
                        let badge = format!("-> {}", self.display_label(target_sc));
                        let bw = (Canvas::measure_text(&badge, 1) + 22).clamp(72, 220);
                        let bx = (*mx + 14).clamp(6, (self.width - bw - 6).max(6));
                        let by = (*my + 14).clamp(6, (self.height - 32).max(6));
                        let br = Rect::new(bx, by, bw, 26);
                        canvas.fill_rounded_rect(br, 8, theme.surface.with_alpha(236));
                        canvas.stroke_rounded_rect(br, 8, theme.accent.with_alpha(235));
                        canvas.draw_text_centered(br, &badge, theme.text_primary, 1);
                    }
                }
            }
            Some(DragState::Marquee { x0, y0, x1, y1 }) => {
                let m = Self::marquee_rect(*x0, *y0, *x1, *y1);
                if m.w > 3 || m.h > 3 {
                    canvas.fill_rounded_rect(m, 6, theme.accent.with_alpha(64));
                    canvas.stroke_rounded_rect(m, 6, theme.border_focus.with_alpha(230));
                }
            }
            _ => {}
        }
    }
}

fn run(_args: &str) -> i32 {
    let wa = shell_get_work_area().unwrap_or(WorkAreaInfo {
        x: 0,
        y: 44,
        width: 1280,
        height: 628,
        screen_width: 1280,
        screen_height: 720,
        active_workspace: 0,
    });
    ArtanApp::run_layer_background(
        WindowConfig {
            app_id: "artan.desktop",
            title: "Artan Desktop Workspace Shell",
            width: wa.width.max(160) as u32,
            height: wa.height.max(64) as u32,
            min_width: 160,
            min_height: 64,
        },
        DesktopShell::new(wa),
    )
}
