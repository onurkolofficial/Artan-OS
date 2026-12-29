use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::artcut::{ArtCutKind, ArtCutRef, ARTCUT_EXT};
use libartan::{
    clipboard_clear_if_cut, clipboard_get_files, clipboard_get_with_mime, clipboard_set_files,
    create_dir, fop_kind, is_archive_extension, is_audio_extension, is_image_extension,
    is_text_extension, is_video_extension, list_dir_entries, notify, notify_tone, path_exists,
    read_file_vec, rename_path, shell_get_active_user, shell_get_desktop_gen,
    shell_list_installed_apps, shell_open_path, spawn_app, stat_path, submit_file_op, sync,
    translate_system,
    unique_dest_path, write_file,
};
use libartan_ui::{ArtanWindow, IconId, Rect, TextInput};

use crate::app::DesktopShell;
use crate::data::shortcut_store::is_same_or_descendant;
use crate::layouts::grid_layout::DesktopLayout;
use crate::models::desktop_model::*;

impl DesktopShell {
    pub(crate) fn sync_view_tree(&mut self) {
        let cells: Vec<(usize, Rect)> = self
            .shortcuts
            .iter()
            .enumerate()
            .map(|(i, sc)| (i, self.cell_rect(sc.col, sc.row).inset(4, 4)))
            .collect();
        let rename_r = self
            .inline_rename
            .as_ref()
            .and_then(|st| self.inline_rename_rect(st.idx));
        DesktopLayout::sync_view_tree(&mut self.tree, self.width, self.height, &cells, rename_r);
    }

    pub(crate) fn cell_w(&self) -> i32 {
        match self.icon_size_mode {
            0 => 74,
            2 => 104,
            _ => CELL_W,
        }
    }

    pub(crate) fn cell_h(&self) -> i32 {
        match self.icon_size_mode {
            0 => 78,
            2 => 108,
            _ => CELL_H,
        }
    }

    pub(crate) fn icon_px(&self) -> i32 {
        match self.icon_size_mode {
            0 => 28,
            2 => 48,
            _ => 36,
        }
    }

    pub(crate) fn load_icon_size(&mut self) {
        self.icon_size_mode = crate::data::shortcut_store::load_icon_size_mode(&self.username);
    }

    pub(crate) fn grid_dims(&self) -> (usize, usize) {
        let cw = self.cell_w();
        let ch = self.cell_h();
        let usable_w = (self.width - GRID_PAD * 2).max(cw);
        let usable_h = (self.height - GRID_PAD * 2).max(ch);
        ((usable_w / cw).max(1) as usize, (usable_h / ch).max(1) as usize)
    }

    pub(crate) fn cell_rect(&self, col: usize, row: usize) -> Rect {
        let cw = self.cell_w();
        let ch = self.cell_h();
        Rect::new(
            GRID_PAD + (col as i32) * cw,
            GRID_PAD + (row as i32) * ch,
            cw,
            ch,
        )
    }

    pub(crate) fn point_to_cell(&self, x: i32, y: i32) -> (usize, usize) {
        let (cols, rows) = self.grid_dims();
        let col = ((x - GRID_PAD) / self.cell_w()).clamp(0, (cols - 1) as i32) as usize;
        let row = ((y - GRID_PAD) / self.cell_h()).clamp(0, (rows - 1) as i32) as usize;
        (col, row)
    }

    pub(crate) fn hit_test(&self, x: i32, y: i32) -> Option<usize> {
        for (i, sc) in self.shortcuts.iter().enumerate() {
            if self.cell_rect(sc.col, sc.row).inset(4, 4).contains(x, y) {
                return Some(i);
            }
        }
        None
    }

    /// Resolves a desktop shortcut at `idx` to `(target_dir, is_trash)` if items can be dropped into it.
    pub(crate) fn folder_target_dir(&self, idx: usize) -> Option<(String, bool)> {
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

    pub(crate) fn move_icons_into_folder(&mut self, indices: &[usize], target_idx: usize) -> bool {
        let Some((target_dir, is_trash)) = self.folder_target_dir(target_idx) else {
            return false;
        };
        let mut sources: Vec<String> = Vec::new();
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
            if stat_path(&sc.source_file).is_some() {
                sources.push(sc.source_file.clone());
            }
        }
        if sources.is_empty() {
            return false;
        }
        let kind = if is_trash { fop_kind::TRASH } else { fop_kind::MOVE };
        if is_trash {
            let _ = create_dir(&target_dir);
        }
        submit_file_op(kind, &sources, &target_dir).is_some()
    }

    pub(crate) fn marquee_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
        let lx = x0.min(x1);
        let ly = y0.min(y1);
        Rect::new(lx, ly, (x0 - x1).abs(), (y0 - y1).abs())
    }

    pub(crate) fn rects_intersect(a: Rect, b: Rect) -> bool {
        a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
    }

    pub(crate) fn icons_cfg_path(&self) -> String {
        crate::data::shortcut_store::icons_cfg_path_for(&self.username)
    }

    pub(crate) fn icon_from_name(name: &str, target: &str, kind: ArtCutKind) -> IconId {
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

    pub(crate) fn icon_for_filename(name: &str, is_dir: bool) -> IconId {
        if is_dir {
            return IconId::Folder;
        }
        let low = name.to_ascii_lowercase();
        if low.ends_with(".artsc") {
            IconId::FileScript
        } else if low.ends_with(".artdrv") {
            IconId::DeviceManager
        } else if low.ends_with(".artcut") {
            IconId::Rocket
        } else if low.ends_with(".pdf") {
            IconId::FilePdf
        } else if is_image_extension(&low) {
            IconId::FileImage
        } else if is_video_extension(&low) {
            IconId::FileVideo
        } else if is_audio_extension(&low) {
            IconId::Audio
        } else if low.ends_with(".artapp") || is_archive_extension(&low) {
            IconId::Package
        } else if low.ends_with(".rs")
            || low.ends_with(".py")
            || low.ends_with(".js")
            || low.ends_with(".c")
            || low.ends_with(".h")
            || low.ends_with(".sh")
            || low.ends_with(".json")
            || low.ends_with(".toml")
            || low.ends_with(".xml")
            || low.ends_with(".html")
            || low.ends_with(".css")
            || low.ends_with(".yaml")
            || low.ends_with(".yml")
        {
            IconId::FileCode
        } else if is_text_extension(&low) {
            IconId::FileText
        } else {
            IconId::FileBinary
        }
    }

    pub(crate) fn display_label(&self, sc: &ShortcutItem) -> String {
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

    pub(crate) fn seed_default_artcuts(&self) {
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

    pub(crate) fn refresh_user_and_apps(&mut self) {
        if let Some(u) = shell_get_active_user() {
            self.username = u.username;
            self.desktop_dir = u.desktop_dir;
        }
        self.load_icon_size();
        self.installed_apps = shell_list_installed_apps();
    }

    pub(crate) fn sync_from_desktop_dir(&mut self, seed_if_empty: bool) {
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

    pub(crate) fn save_positions(&self) {
        if self.safe_mode {
            return;
        }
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

    pub(crate) fn clamp_to_grid(&mut self) {
        let (cols, rows) = self.grid_dims();
        let max_c = cols.saturating_sub(1);
        let max_r = rows.saturating_sub(1);
        for sc in &mut self.shortcuts {
            sc.col = sc.col.min(max_c);
            sc.row = sc.row.min(max_r);
        }
    }

    pub(crate) fn launch_selected(&self) {
        for sc in &self.shortcuts {
            if sc.selected {
                let _ = shell_open_path(&sc.source_file);
            }
        }
    }

    pub(crate) fn launch_selected_admin(&self) {
        for sc in &self.shortcuts {
            if !sc.selected {
                continue;
            }
            let mut target = sc.target_path.clone();
            if sc.source_file.to_ascii_lowercase().ends_with(ARTCUT_EXT) {
                if let Some(bytes) = read_file_vec(&sc.source_file) {
                    if let Ok(txt) = core::str::from_utf8(&bytes) {
                        if let Some(cut) = ArtCutRef::parse(txt) {
                            if !cut.target.is_empty() {
                                target = String::from(cut.target);
                            }
                        }
                    }
                }
            }
            let low = target.to_ascii_lowercase();
            if low.ends_with(".artapp") || low.ends_with(".elf") {
                let _ = spawn_app(&target, "--admin");
            } else {
                let _ = shell_open_path(&sc.source_file);
            }
        }
    }

    pub(crate) fn find_nearest_free_cell(&self, pref_col: usize, pref_row: usize, skip_idx: Option<usize>) -> (usize, usize) {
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

    pub(crate) fn create_or_move_app_shortcut(&mut self, x: i32, y: i32, target_path: &str, name: &str, icon_name: &str) -> bool {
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

    pub(crate) fn commit_icon_move(&mut self, anchor_idx: usize, indices: &[usize], mx: i32, my: i32) {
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

    pub(crate) fn inline_rename_rect(&self, idx: usize) -> Option<Rect> {
        let sc = self.shortcuts.get(idx)?;
        let cell = self.cell_rect(sc.col, sc.row).inset(2, 4);
        let icon_sz = self.icon_px();
        let w = (cell.w + 24).max(112);
        let x = (cell.x + (cell.w - w) / 2).clamp(4, (self.width - w - 4).max(4));
        let y = (cell.y + icon_sz + 10).clamp(4, (self.height - 30).max(4));
        Some(Rect::new(x, y, w, 26))
    }

    pub(crate) fn begin_inline_rename_selected(&mut self) -> bool {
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

    pub(crate) fn commit_inline_rename(&mut self) -> bool {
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
            if clean.to_ascii_lowercase().ends_with(ARTCUT_EXT) {
                self.sync_from_desktop_dir(false);
            } else {
                let is_dir = stat_path(&new_path).map(|s| s.is_dir).unwrap_or(false);
                if let Some(sc) = self.shortcuts.get_mut(st.idx) {
                    sc.id = format!("desk:{}", clean.to_ascii_lowercase());
                    sc.label = String::from(clean);
                    sc.label_key = None;
                    sc.icon = Self::icon_for_filename(clean, is_dir);
                    sc.source_file = new_path.clone();
                    sc.target_path = new_path;
                    sc.col = col;
                    sc.row = row;
                }
                self.save_positions();
            }
            if let Some(g) = shell_get_desktop_gen() {
                self.last_gens = g;
            }
        }
        true
    }

    pub(crate) fn copy_selected_to_clipboard(&mut self, is_cut: bool) -> bool {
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

    pub(crate) fn paste_clipboard_to_desktop(&mut self, _win: &mut ArtanWindow, at_pos: Option<(i32, i32)>) -> bool {
        let _ = create_dir(&self.desktop_dir);
        let (pref_c, pref_r) = at_pos
            .map(|(x, y)| self.point_to_cell(x, y))
            .unwrap_or((0, 0));

        if let Some((paths, is_cut)) = clipboard_get_files() {
            let mut valid: Vec<String> = Vec::new();
            for src in &paths {
                if stat_path(src).is_none() {
                    continue;
                }
                let base = src.rsplit('/').next().unwrap_or("item");
                if is_cut {
                    let direct = format!("{}/{}", self.desktop_dir, base);
                    if direct.eq_ignore_ascii_case(src) {
                        continue;
                    }
                }
                valid.push(src.clone());
            }
            if valid.is_empty() {
                return false;
            }
            let kind = if is_cut { fop_kind::MOVE } else { fop_kind::COPY };
            if submit_file_op(kind, &valid, &self.desktop_dir).is_some() {
                if is_cut {
                    clipboard_clear_if_cut();
                }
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

    pub(crate) fn create_new_item_inline(&mut self, is_folder: bool) -> bool {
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

    pub(crate) fn prompt_delete_selected(&mut self, win: &ArtanWindow) -> bool {
        let selected_items: Vec<(String, String)> = self
            .shortcuts
            .iter()
            .filter(|sc| sc.selected && sc.id != "sys:trash" && !sc.source_file.is_empty())
            .map(|sc| (sc.source_file.clone(), self.display_label(sc)))
            .collect();
        if selected_items.is_empty() {
            return false;
        }
        let targets: Vec<String> = selected_items.iter().map(|(p, _)| p.clone()).collect();
        self.pending_deletes = targets.clone();
        let count_s = format!("{}", targets.len());
        let (title, body) = if targets.len() == 1 {
            let name = &selected_items[0].1;
            let t = translate_system("dialog.delete.desktop_one")
                .unwrap_or_else(|| String::from("Delete Item"));
            let b = translate_system("dialog.delete.desktop_body_one")
                .unwrap_or_else(|| {
                    String::from("Are you sure you want to remove '{name}' from the desktop?")
                })
                .replace("{name}", name);
            (t, b)
        } else {
            let t = translate_system("dialog.delete.desktop_many")
                .unwrap_or_else(|| String::from("Delete {count} Items"))
                .replace("{count}", &count_s);
            let b = translate_system("dialog.delete.desktop_body_many")
                .unwrap_or_else(|| {
                    String::from(
                        "Are you sure you want to remove {count} selected items from the desktop?",
                    )
                })
                .replace("{count}", &count_s);
            (t, b)
        };
        if !win.deleteConfirmDialog(12, true, &title, &body, &targets) {
            return self.confirm_delete_pending();
        }
        false
    }

    pub(crate) fn confirm_delete_pending(&mut self) -> bool {
        let targets = core::mem::take(&mut self.pending_deletes);
        if targets.is_empty() {
            return false;
        }
        if submit_file_op(fop_kind::DELETE, &targets, "").is_some() {
            for sc in &mut self.shortcuts {
                sc.selected = false;
            }
            return true;
        }
        false
    }
}
