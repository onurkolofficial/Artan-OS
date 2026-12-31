use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::artcut::{ArtCutKind, ArtCutRef, ARTCUT_EXT};
use libartan::{
    clipboard_clear_if_cut, clipboard_mime, create_dir, cursor_kind, file_op_status, fop_kind,
    is_editable_text_or_script, read_file_vec, shell_cmd, shell_get_desktop_gen,
    shell_get_work_area, shell_has_window_at, shell_list_installed_apps,
    shell_open_desktop_menu_with_paths, shell_open_path, shell_register_desktop, spawn_app,
    stat_path, submit_file_op, uptime_ms,
    InstalledAppInfo, WorkAreaInfo,
};
use libartan_ui::{
    ctrl_held, keys, shift_held, AppHandler, ArtanApp, ArtanWindow, Canvas, PointerEvent, Theme,
    ViewTree, WindowConfig,
};

use crate::data::shortcut_store::is_same_or_descendant;
use crate::models::desktop_model::*;

pub(crate) struct DesktopShell {
    pub(crate) wa_x: i32,
    pub(crate) wa_y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) safe_mode: bool,
    pub(crate) username: String,
    pub(crate) desktop_dir: String,
    pub(crate) icon_size_mode: u8, // 0 = Small, 1 = Medium, 2 = Large
    pub(crate) installed_apps: Vec<InstalledAppInfo>,
    pub(crate) shortcuts: Vec<ShortcutItem>,
    pub(crate) hovered: Option<usize>,
    pub(crate) drag: Option<DragState>,
    pub(crate) inline_rename: Option<DesktopInlineRename>,
    pub(crate) pending_deletes: Vec<String>,
    pub(crate) last_menu_pos: Option<(i32, i32)>,
    pub(crate) last_click: Option<(usize, u64)>,
    pub(crate) selection_anchor: Option<usize>,
    pub(crate) last_gens: (u64, u64, u64),
    pub(crate) last_fop_gen: u64,
    pub(crate) last_poll_ms: u64,
    pub(crate) dnd_refresh_at_ms: Option<u64>,
    pub(crate) tree: ViewTree,
}


impl DesktopShell {
    fn new(wa: WorkAreaInfo, safe_mode: bool) -> Self {
        Self {
            wa_x: wa.x,
            wa_y: wa.y,
            width: wa.width.max(160),
            height: wa.height.max(64),
            safe_mode,
            username: String::from("artan"),
            desktop_dir: String::from("/Artan/Users/artan/Desktop"),
            icon_size_mode: 1,
            installed_apps: Vec::new(),
            shortcuts: Vec::new(),
            hovered: None,
            drag: None,
            inline_rename: None,
            pending_deletes: Vec::new(),
            last_menu_pos: None,
            last_click: None,
            selection_anchor: None,
            last_gens: (u64::MAX, u64::MAX, u64::MAX),
            last_fop_gen: file_op_status().map(|s| s.1).unwrap_or(0),
            last_poll_ms: 0,
            dnd_refresh_at_ms: None,
            tree: ViewTree::new(),
        }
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
            shell_cmd::OPEN_SELECTED_ADMIN => {
                self.launch_selected_admin();
                false
            }
            shell_cmd::OPEN_WITH_SELECTED => {
                if let Some(sc) = self.shortcuts.iter().find(|s| s.selected) {
                    let mut target = sc.source_file.clone();
                    if target.to_ascii_lowercase().ends_with(ARTCUT_EXT) {
                        if let Some(bytes) = read_file_vec(&target) {
                            if let Ok(txt) = core::str::from_utf8(&bytes) {
                                if let Some(cut) = ArtCutRef::parse(txt) {
                                    if cut.kind == ArtCutKind::File && !cut.target.is_empty() {
                                        target = String::from(cut.target);
                                    }
                                }
                            }
                        }
                    }
                    if !target.is_empty() {
                        let _ = win.openWithDialog(11, &target);
                    }
                }
                false
            }
            shell_cmd::EDIT_SELECTED => {
                if let Some(sc) = self.shortcuts.iter().find(|s| s.selected) {
                    let path = if !sc.source_file.is_empty() {
                        sc.source_file.as_str()
                    } else {
                        sc.target_path.as_str()
                    };
                    if !path.is_empty() && is_editable_text_or_script(path) {
                        let _ = spawn_app("/System/Apps/notepad.artapp", path);
                    }
                }
                false
            }
            shell_cmd::COPY_SELECTED => self.copy_selected_to_clipboard(false),
            shell_cmd::CUT_SELECTED => self.copy_selected_to_clipboard(true),
            shell_cmd::PASTE_AT_DESKTOP => {
                let pos = self.last_menu_pos.take();
                self.paste_clipboard_to_desktop(win, pos)
            }
            shell_cmd::RENAME_SELECTED => self.begin_inline_rename_selected(),
            shell_cmd::DELETE_SELECTED => self.prompt_delete_selected(win),
            shell_cmd::PROPERTIES_SELECTED => {
                if let Some(sc) = self.shortcuts.iter().find(|s| s.selected) {
                    let _ = win.propertiesDialog(10, &sc.source_file);
                }
                false
            }
            shell_cmd::NEW_FOLDER_INLINE => self.create_new_item_inline(true),
            shell_cmd::NEW_TEXT_INLINE => self.create_new_item_inline(false),
            shell_cmd::RESET_SHORTCUTS => {
                self.seed_default_artcuts();
                self.sync_from_desktop_dir(false);
                true
            }
            shell_cmd::RELOAD_DESKTOP => {
                let prev_user = self.username.clone();
                self.refresh_user_and_apps();
                self.load_icon_size();
                self.sync_from_desktop_dir(prev_user != self.username);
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

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        _value: &str,
    ) -> bool {
        if tag == 12 {
            if accepted {
                return self.confirm_delete_pending();
            }
            self.pending_deletes.clear();
        }
        false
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
        let mut need_sync = false;
        let mut user_changed = false;
        if let Some((_, fop_gen)) = file_op_status() {
            if fop_gen != self.last_fop_gen {
                self.last_fop_gen = fop_gen;
                need_sync = true;
            }
        }
        if let Some(gens) = shell_get_desktop_gen() {
            if gens != self.last_gens {
                user_changed = gens.1 != self.last_gens.1;
                let reset_req = gens.2 != self.last_gens.2;
                self.last_gens = gens;
                if user_changed {
                    self.refresh_user_and_apps();
                }
                if reset_req {
                    self.seed_default_artcuts();
                }
                need_sync = true;
            }
        }
        if need_sync {
            self.sync_from_desktop_dir(user_changed);
            return true;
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
                    DragState::Marquee {
                        x0,
                        y0,
                        x1,
                        y1,
                        additive,
                        base_selected,
                    } => {
                        if *x1 != x || *y1 != y {
                            *x1 = x;
                            *y1 = y;
                            let mbox = Self::marquee_rect(*x0, *y0, *x1, *y1);
                            for i in 0..self.shortcuts.len() {
                                let cr = self
                                    .cell_rect(self.shortcuts[i].col, self.shortcuts[i].row)
                                    .inset(6, 6);
                                let hit = Self::rects_intersect(mbox, cr);
                                self.shortcuts[i].selected = if *additive {
                                    base_selected.contains(&i) || hit
                                } else {
                                    hit
                                };
                            }
                            if self.selection_anchor.is_none() {
                                self.selection_anchor =
                                    self.shortcuts.iter().position(|s| s.selected);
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
            let (on_sc, can_edit, can_open_with) = if let Some(idx) = hit {
                if !self.shortcuts[idx].selected {
                    for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                        sc.selected = i == idx;
                    }
                    dirty = true;
                }
                let sc = &self.shortcuts[idx];
                let is_dir = stat_path(&sc.source_file).map(|s| s.is_dir).unwrap_or(false);
                let editable = !is_dir
                    && sc.id != "sys:trash"
                    && !sc.source_file.is_empty()
                    && is_editable_text_or_script(&sc.source_file);
                let low_src = sc.source_file.to_ascii_lowercase();
                let open_with_ok = if is_dir
                    || sc.id == "sys:trash"
                    || sc.source_file.is_empty()
                    || low_src.ends_with(".artapp")
                    || low_src.ends_with(".elf")
                {
                    false
                } else if low_src.ends_with(ARTCUT_EXT) {
                    read_file_vec(&sc.source_file)
                        .and_then(|b| core::str::from_utf8(&b).ok().and_then(ArtCutRef::parse).map(|c| c.kind == ArtCutKind::File))
                        .unwrap_or(false)
                } else {
                    true
                };
                (true, editable, open_with_ok)
            } else {
                for sc in &mut self.shortcuts {
                    if sc.selected {
                        sc.selected = false;
                        dirty = true;
                    }
                }
                (false, false, false)
            };
            let mut sel_paths: Vec<String> = Vec::new();
            if on_sc {
                for sc in &self.shortcuts {
                    if !sc.selected || sc.id == "sys:trash" || sc.source_file.is_empty() {
                        continue;
                    }
                    let low = sc.source_file.to_ascii_lowercase();
                    if low.ends_with(ARTCUT_EXT) {
                        if let Some(bytes) = read_file_vec(&sc.source_file) {
                            if let Ok(txt) = core::str::from_utf8(&bytes) {
                                if let Some(cut) = ArtCutRef::parse(txt) {
                                    if matches!(cut.kind, ArtCutKind::File | ArtCutKind::Folder)
                                        && cut.target.starts_with('/')
                                    {
                                        sel_paths.push(String::from(cut.target));
                                    }
                                }
                            }
                        }
                    } else if sc.source_file.starts_with('/') {
                        sel_paths.push(sc.source_file.clone());
                    }
                }
            }
            let _ = shell_open_desktop_menu_with_paths(
                self.wa_x + x,
                self.wa_y + y,
                on_sc,
                can_edit,
                can_open_with,
                &sel_paths,
            );
            return dirty;
        }

        if button != 1 {
            return false;
        }

        let now = uptime_ms();
        let ctrl = ctrl_held();
        let shift = shift_held();
        if let Some(idx) = hit {
            if shift {
                let anchor = self
                    .selection_anchor
                    .filter(|&a| a < self.shortcuts.len())
                    .or_else(|| self.shortcuts.iter().position(|s| s.selected))
                    .unwrap_or(idx);
                self.selection_anchor = Some(anchor);
                let mut order: Vec<usize> = (0..self.shortcuts.len()).collect();
                order.sort_by_key(|&i| (self.shortcuts[i].col, self.shortcuts[i].row));
                let pos_a = order.iter().position(|&i| i == anchor).unwrap_or(0);
                let pos_b = order.iter().position(|&i| i == idx).unwrap_or(pos_a);
                let (lo, hi) = (pos_a.min(pos_b), pos_a.max(pos_b));
                if !ctrl {
                    for sc in &mut self.shortcuts {
                        sc.selected = false;
                    }
                }
                for &si in &order[lo..=hi] {
                    self.shortcuts[si].selected = true;
                }
                self.last_click = None;
                self.drag = None;
                return true;
            }
            if ctrl {
                self.shortcuts[idx].selected = !self.shortcuts[idx].selected;
                if self.shortcuts[idx].selected {
                    self.selection_anchor = Some(idx);
                }
                self.last_click = None;
                self.drag = None;
                return true;
            }

            let sel_count = self.shortcuts.iter().filter(|s| s.selected).count();
            let collapse_on_release = self.shortcuts[idx].selected && sel_count > 1;
            if !self.shortcuts[idx].selected {
                for (i, sc) in self.shortcuts.iter_mut().enumerate() {
                    sc.selected = i == idx;
                }
            }
            self.selection_anchor = Some(idx);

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
            let additive = ctrl || shift;
            let base_selected: Vec<usize> = if additive {
                self.shortcuts
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.selected)
                    .map(|(i, _)| i)
                    .collect()
            } else {
                for sc in &mut self.shortcuts {
                    sc.selected = false;
                }
                self.selection_anchor = None;
                Vec::new()
            };
            self.drag = Some(DragState::Marquee {
                x0: x,
                y0: y,
                x1: x,
                y1: y,
                additive,
                base_selected,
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

            let _ = win;
            if let Some((target_dir, _target_label, is_trash)) = drop_folder {
                let mut trash_batch: Vec<String> = Vec::new();
                let mut move_batch: Vec<String> = Vec::new();
                let mut copy_batch: Vec<String> = Vec::new();
                for src in &lines {
                    if is_same_or_descendant(src, &target_dir) || stat_path(src).is_none() {
                        continue;
                    }
                    if is_trash {
                        trash_batch.push(String::from(*src));
                    } else {
                        let is_sys = src.to_ascii_lowercase().starts_with("/system/");
                        if mime == clipboard_mime::FILE_CUT && !is_sys {
                            move_batch.push(String::from(*src));
                        } else {
                            copy_batch.push(String::from(*src));
                        }
                    }
                }
                let mut ok = false;
                if !trash_batch.is_empty() {
                    let _ = create_dir(&target_dir);
                    ok |= submit_file_op(fop_kind::TRASH, &trash_batch, &target_dir).is_some();
                }
                if !move_batch.is_empty() {
                    ok |= submit_file_op(fop_kind::MOVE, &move_batch, &target_dir).is_some();
                }
                if !copy_batch.is_empty() {
                    ok |= submit_file_op(fop_kind::COPY, &copy_batch, &target_dir).is_some();
                }
                return ok;
            }

            // Drop onto empty Desktop area (supports single or multi-file drag from File Manager)
            let mut move_batch: Vec<String> = Vec::new();
            let mut copy_batch: Vec<String> = Vec::new();
            for src in &lines {
                if stat_path(src).is_none() {
                    continue;
                }
                let is_sys = src.to_ascii_lowercase().starts_with("/system/");
                let do_move = mime == clipboard_mime::FILE_CUT && !is_sys;
                let base = src.rsplit('/').next().unwrap_or("item");
                let direct = format!("{}/{}", self.desktop_dir.trim_end_matches('/'), base);
                if do_move && direct.eq_ignore_ascii_case(src) {
                    continue;
                }
                if do_move {
                    move_batch.push(String::from(*src));
                } else {
                    copy_batch.push(String::from(*src));
                }
            }
            let _ = create_dir(&self.desktop_dir);
            let mut ok = false;
            if !move_batch.is_empty() {
                ok |= submit_file_op(fop_kind::MOVE, &move_batch, &self.desktop_dir).is_some();
            }
            if !copy_batch.is_empty() {
                ok |= submit_file_op(fop_kind::COPY, &copy_batch, &self.desktop_dir).is_some();
            }
            return ok;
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
                self.refresh_user_and_apps();
                self.load_icon_size();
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
            keys::DELETE => self.prompt_delete_selected(win),
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.sync_view_tree();
        self.render_desktop(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    let safe_mode = args
        .split_whitespace()
        .any(|a| a.eq_ignore_ascii_case("--syssafemode"));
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
            title: "Desktop Workspace Shell",
            width: wa.width.max(160) as u32,
            height: wa.height.max(64) as u32,
            min_width: 160,
            min_height: 64,
        },
        DesktopShell::new(wa, safe_mode),
    )
}

