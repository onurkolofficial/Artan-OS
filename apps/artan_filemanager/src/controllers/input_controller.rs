//! # File Manager Pointer & Interaction Controller (`src/controllers/input_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{create_dir, cursor_kind, exec_shell, spawn_app, sync};
use libartan_ui::{
    ArtanWindow, BreadcrumbAction, GridAction, IconId, MenuEntry, ModalResult, PointerEvent, Rect,
    TableAction, CSD_HEADER_H,
};

use crate::app::FileManagerWindow;
use crate::data::fs_service::{is_same_or_descendant, normalized_rect, rects_overlap};
use crate::id;
use crate::models::file_model::*;

impl FileManagerWindow {
    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.modal.open {
            let res = self.modal.interact(self.width, self.height, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            match res {
                ModalResult::Confirmed(TAG_NEW_DIR, name) => {
                    let clean = name.trim().trim_matches('/');
                    if !clean.is_empty() {
                        let p = self.join_path(clean);
                        if create_dir(&p) {
                            let _ = sync();
                            self.refresh();
                            self.status_note = format!("Created folder: {}", clean);
                        }
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_DELETE, _) => {
                    let targets = core::mem::take(&mut self.pending_deletes);
                    let _ = self.submit_delete_or_trash(targets);
                    return true;
                }
                ModalResult::Confirmed(TAG_EMPTY_TRASH, _) => {
                    self.empty_trash();
                    self.refresh();
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return vis,
            }
        }

        if self.inline_rename.is_some() {
            let edit_r = self
                .inline_rename
                .as_ref()
                .and_then(|st| self.inline_rename_rect(st.vis_idx));
            let (px, py) = ev.coords();
            let inside_edit = edit_r.map(|r| r.contains(px, py)).unwrap_or(false);
            match ev {
                PointerEvent::Down { .. } => {
                    if inside_edit {
                        if let (Some(r), Some(ref mut st)) = (edit_r, self.inline_rename.as_mut()) {
                            let _ = st.input.interact(r, ev);
                            win.setCursor(cursor_kind::IBEAM);
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                    } else {
                        let _ = self.commit_inline_rename();
                    }
                }
                PointerEvent::Move { .. } | PointerEvent::Up { .. } => {
                    if let (Some(r), Some(ref mut st)) = (edit_r, self.inline_rename.as_mut()) {
                        let (dirty, _) = st.input.interact(r, ev);
                        if inside_edit {
                            win.setCursor(cursor_kind::IBEAM);
                            let _ = self.ui.finish(ev);
                            return dirty;
                        }
                        if dirty {
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                    }
                }
            }
        }

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(cmd) = picked {
                match cmd {
                    CTX_OPEN => {
                        if let Some(ent) = self.selected_entry() {
                            self.open_entry(&ent);
                        }
                    }
                    CTX_NOTEPAD => {
                        if let Some(ent) = self.selected_entry() {
                            if !ent.is_dir {
                                let p = self.join_path(&ent.name);
                                let _ = spawn_app("/System/Apps/notepad.artapp", &p);
                            }
                        }
                    }
                    CTX_CUT => {
                        let _ = self.copy_selected_files(true);
                    }
                    CTX_COPY => {
                        let _ = self.copy_selected_files(false);
                    }
                    CTX_PASTE => {
                        let _ = self.paste_into_cwd(win);
                    }
                    CTX_RENAME => {
                        if let Some(vis) = self.selected_vis_idx() {
                            let _ = self.begin_inline_rename(vis);
                        }
                    }
                    CTX_REFRESH => self.refresh(),
                    CTX_NEW_DIR => {
                        let _ = self.create_new_folder_inline();
                    }
                    CTX_NEW_TEXT => {
                        let _ = self.create_new_text_file_inline();
                    }
                    CTX_OPEN_TERMINAL => {
                        let target_dir = self
                            .selected_entry()
                            .filter(|e| e.is_dir)
                            .map(|e| self.join_path(&e.name))
                            .unwrap_or_else(|| String::from(self.cwd()));
                        self.open_terminal_at(&target_dir);
                    }
                    CTX_SORT_NAME => {
                        self.table.toggle_sort(0);
                        self.sort_and_filter();
                    }
                    CTX_SORT_TYPE => {
                        self.table.toggle_sort(1);
                        self.sort_and_filter();
                    }
                    CTX_SORT_MOD => {
                        self.table.toggle_sort(2);
                        self.sort_and_filter();
                    }
                    CTX_SORT_SIZE => {
                        self.table.toggle_sort(3);
                        self.sort_and_filter();
                    }
                    CTX_TOGGLE_HIDDEN => {
                        self.show_hidden = !self.show_hidden;
                        self.refresh();
                    }
                    CTX_EMPTY_TRASH => {
                        if !win.confirmDialog(
                            TAG_EMPTY_TRASH,
                            1,
                            "Empty Trash",
                            "Permanently delete all items in Trash?",
                            "Empty Trash",
                        ) {
                            self.modal.open_confirm(
                                TAG_EMPTY_TRASH,
                                "Empty Trash",
                                "Permanently delete all items in Trash?",
                                "Empty Trash",
                            );
                        }
                    }
                    CTX_EJECT_DRIVE => {
                        if let Some(dp) = self.ctx_drive_path.take() {
                            let res = exec_shell(&format!("eject {}", dp));
                            let cur = String::from(self.cwd());
                            if is_same_or_descendant(&dp, &cur) {
                                let home = self.home_dir.clone();
                                self.navigate_to(home, true);
                            }
                            self.refresh_drives();
                            if self.cwd().trim_end_matches('/').eq_ignore_ascii_case("/Volumes") {
                                self.refresh();
                            }
                            let msg = res.trim();
                            self.status_note = if msg.is_empty() {
                                format!("Ejected {}", dp)
                            } else {
                                String::from(msg.lines().next().unwrap_or(msg))
                            };
                        }
                    }
                    CTX_RESTORE => {
                        if let Some(ent) = self.selected_entry() {
                            if self.restore_from_trash(&ent.name) {
                                self.refresh();
                            }
                        }
                    }
                    CTX_DELETE => {
                        let _ = self.prompt_delete_selected(win);
                    }
                    CTX_RUN_ADMIN => {
                        if let Some(ent) = self.selected_entry() {
                            let target = self.join_path(&ent.name);
                            self.pending_admin_target = target.clone();
                            let _ = win.adminAuthDialog(
                                TAG_RUN_ADMIN,
                                "",
                                "",
                                &target,
                            );
                        }
                    }
                    CTX_OPEN_WITH => {
                        if let Some(ent) = self.selected_entry() {
                            if !ent.is_dir {
                                let target = self.join_path(&ent.name);
                                let _ = win.openWithDialog(TAG_OPEN_WITH, &target);
                            }
                        }
                    }
                    CTX_PROPERTIES => {
                        let target = self
                            .selected_entry()
                            .map(|e| self.join_path(&e.name))
                            .unwrap_or_else(|| String::from(self.cwd()));
                        let _ = win.propertiesDialog(TAG_PROPERTIES, &target);
                    }
                    _ => {}
                }
                let _ = self.ui.finish(ev);
                return true;
            }
            if consumed {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        // Top Multi-Tab CSD Header
        let (mx, my) = ev.coords();
        if my >= 0 && my < CSD_HEADER_H {
            let (tabs, closes, plus_r) = self.tab_strip_rects();
            let mut excludes = Vec::with_capacity(tabs.len() + 1);
            for r in &tabs {
                excludes.push(*r);
            }
            if plus_r.w > 0 {
                excludes.push(plus_r);
            }
            if plus_r.w > 0 && self.ui.interact(id::BTN_TAB_NEW, plus_r, ev) {
                self.open_new_tab(self.home_dir.clone());
                let _ = self.ui.finish(ev);
                return true;
            }
            for i in 0..tabs.len() {
                if tabs.len() > 1 && closes[i].contains(mx, my) {
                    if self.ui.interact(id::tab_close_id(i), closes[i], ev) {
                        self.close_tab(i);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                } else if self.ui.interact(id::tab_id(i), tabs[i], ev) {
                    self.switch_tab(i);
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
            if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
                let _ = self.ui.finish(ev);
                return true;
            }
            let dirty = self.ui.finish(ev);
            win.setCursor(if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            return dirty;
        }

        // Navigation + Unified Breadcrumb + Search + View/More Toolbar
        let (tbar, nav, path_r, search_r, right_btns, empty_trash_r) = self.toolbar_rects();
        let mut acted = false;
        if matches!(ev, PointerEvent::Down { .. }) {
            if self.tooltip.clear() {
                acted = true;
            }
        } else if let PointerEvent::Move { x, y } = ev {
            if self.update_toolbar_tooltip(x, y) {
                acted = true;
            }
        }

        let cur_cwd = String::from(self.cwd());
        match self.breadcrumb.interact(path_r, &cur_cwd, ev) {
            BreadcrumbAction::Clicked(_, dest) => {
                self.navigate_to(dest, true);
                let _ = self.ui.finish(ev);
                return true;
            }
            BreadcrumbAction::EnteredEdit => {
                self.search.focused = false;
                self.inline_rename = None;
                let _ = self.tooltip.clear();
                win.setCursor(cursor_kind::IBEAM);
                let _ = self.ui.finish(ev);
                return true;
            }
            BreadcrumbAction::Redraw => {
                if self.breadcrumb.editing && path_r.contains(mx, my) {
                    win.setCursor(cursor_kind::IBEAM);
                    let _ = self.ui.finish(ev);
                    return true;
                }
                acted = true;
            }
            BreadcrumbAction::CancelledEdit => {
                acted = true;
            }
            _ => {}
        }

        let (s_dirty, _) = self.search.interact(search_r, ev);
        if s_dirty {
            self.sort_and_filter();
            acted = true;
        }
        let can_back = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.back_stack.is_empty())
            .unwrap_or(false);
        let can_fwd = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.fwd_stack.is_empty())
            .unwrap_or(false);
        let can_up = self.cwd() != "/";

        if self.ui.interact(id::BTN_BACK, nav[0], ev) && can_back {
            self.navigate_back();
            acted = true;
        }
        if self.ui.interact(id::BTN_FWD, nav[1], ev) && can_fwd {
            self.navigate_forward();
            acted = true;
        }
        if self.ui.interact(id::BTN_UP, nav[2], ev) && can_up {
            self.navigate_up();
            acted = true;
        }
        if self.ui.interact(id::BTN_REFRESH, nav[3], ev) {
            self.refresh_drives();
            self.refresh();
            acted = true;
        }
        if self.ui.interact(id::BTN_TABLE_VIEW, right_btns[0], ev) && self.view_grid {
            self.inline_rename = None;
            self.view_grid = false;
            acted = true;
        }
        if self.ui.interact(id::BTN_GRID_VIEW, right_btns[1], ev) && !self.view_grid {
            self.inline_rename = None;
            self.view_grid = true;
            self.rebuild_grid_items();
            acted = true;
        }
        if self.ui.interact(id::BTN_MORE_MENU, right_btns[2], ev) {
            let items = self.build_more_dropdown_menu();
            self.ctx_menu.show_anchored_right(
                right_btns[2].right(),
                right_btns[2].bottom() + 4,
                self.width,
                self.height,
                items,
            );
            let _ = self.ui.finish(ev);
            return true;
        }
        if let Some(et_r) = empty_trash_r {
            if self.ui.interact(id::BTN_EMPTY_TRASH, et_r, ev) {
                if !win.confirmDialog(
                    TAG_EMPTY_TRASH,
                    1,
                    "Empty Trash",
                    "Permanently delete all items in Trash?",
                    "Empty Trash",
                ) {
                    self.modal.open_confirm(
                        TAG_EMPTY_TRASH,
                        "Empty Trash",
                        "Permanently delete all items in Trash?",
                        "Empty Trash",
                    );
                }
                acted = true;
            }
        }

        let mut tbar_ex = vec![
            nav[0],
            nav[1],
            nav[2],
            nav[3],
            path_r,
            search_r,
            right_btns[0],
            right_btns[1],
            right_btns[2],
        ];
        if let Some(et_r) = empty_trash_r {
            tbar_ex.push(et_r);
        }
        if self.drag.interact(win, tbar, ev, &tbar_ex, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // Left Sidebar (PLACES + DRIVES + SYSTEM, scrollable)
        let side_r = self.tree.rectOf(id::SIDEBAR);
        if side_r.w > 0 {
            let total_h = self.sidebar_content_height();
            self.sidebar_scroll.set_bounds(total_h, side_r.h);
            let sb_track = Self::sidebar_scrollbar_track(side_r);
            if self.sidebar_scroll.interact_scrollbar(sb_track, ev) {
                acted = true;
            } else if side_r.contains(mx, my) {
                let places = self.places();
                let sys_items = self.system_places();
                let item_w = side_r.w - 20;
                let mut y = side_r.y - self.sidebar_scroll.offset + 30;
                let mut clicked_path: Option<String> = None;
                let mut side_btns = Vec::new();
                for (i, pl) in places.iter().enumerate() {
                    let r = Rect::new(side_r.x + 10, y, item_w, 32);
                    if r.bottom() > side_r.y && r.y < side_r.bottom() {
                        side_btns.push(r);
                        if self.ui.interact(id::place_id(i), r, ev) {
                            clicked_path = Some(pl.path.clone());
                        }
                    }
                    y += 34;
                }
                y += 32; // DRIVES section heading
                let mut right_clicked_drive: Option<(String, i32, i32)> = None;
                for (i, dr) in self.drives.iter().enumerate() {
                    let r = Rect::new(side_r.x + 10, y, item_w, 32);
                    if r.bottom() > side_r.y && r.y < side_r.bottom() {
                        side_btns.push(r);
                        if let PointerEvent::Down { x, y: py, button: 2 } = ev {
                            if r.contains(x, py)
                                && dr.path.len() > 9
                                && dr.path[..9].eq_ignore_ascii_case("/Volumes/")
                            {
                                right_clicked_drive = Some((dr.path.clone(), x, py));
                            }
                        }
                        if self.ui.interact(id::drive_id(i), r, ev) {
                            clicked_path = Some(dr.path.clone());
                        }
                    }
                    y += 34;
                }
                if let Some((dp, rx, ry)) = right_clicked_drive {
                    self.ctx_drive_path = Some(dp);
                    let lbl = self.loc.tr("filemanager.ctx.eject", "Safe Eject");
                    let items = vec![MenuEntry::item(CTX_EJECT_DRIVE, &lbl)
                        .with_icon(IconId::Disk)];
                    self.ctx_menu.show(rx, ry, self.width, self.height, items);
                    let _ = self.ui.finish(ev);
                    return true;
                }
                y += 32; // SYSTEM section heading
                for (i, sp) in sys_items.iter().enumerate() {
                    let r = Rect::new(side_r.x + 10, y, item_w, 32);
                    if r.bottom() > side_r.y && r.y < side_r.bottom() {
                        side_btns.push(r);
                        if self.ui.interact(id::system_id(i), r, ev) {
                            clicked_path = Some(sp.path.clone());
                        }
                    }
                    y += 34;
                }
                if let Some(p) = clicked_path {
                    self.navigate_to(p, true);
                    acted = true;
                } else if self.drag.interact(win, side_r, ev, &side_btns, false) {
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
        }

        // Main Pane: Unified Sortable TableView OR GridView with Marquee Selection
        let main_r = self.tree.rectOf(id::MAIN_PANE);
        if self.view_grid {
            let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
            if let Some((x0, y0, _, _)) = self.grid_marquee {
                match ev {
                    PointerEvent::Move { x, y } => {
                        let cx = x.clamp(grid_vp.x, grid_vp.right());
                        let cy = y.clamp(grid_vp.y, grid_vp.bottom());
                        self.grid_marquee = Some((x0, y0, cx, cy));
                        let mbox = normalized_rect(x0, y0, cx, cy);
                        self.grid.multi_selected.clear();
                        for i in 0..self.grid.items.len() {
                            if rects_overlap(mbox, self.grid.cell_rect(grid_vp, i)) {
                                self.grid.multi_selected.push(i);
                            }
                        }
                        self.grid.selected = self.grid.multi_selected.first().copied();
                        self.sync_tab_selection();
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                    PointerEvent::Up { .. } => {
                        self.grid_marquee = None;
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                    _ => {}
                }
            }

            if let PointerEvent::Down { x, y, button: 1 } = ev {
                if grid_vp.contains(x, y)
                    && x < grid_vp.right() - 10
                    && self.grid.item_at(grid_vp, x, y).is_none()
                {
                    self.set_selected_vis_idx(None);
                    self.grid_marquee = Some((x, y, x, y));
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }

            let prev_multi = self.grid.multi_selected.clone();
            let (dirty_g, gact) = self.grid.interact(grid_vp, ev);
            if dirty_g {
                acted = true;
            }
            match gact {
                GridAction::Selected(vis_idx) => {
                    if prev_multi.len() > 1 && prev_multi.contains(&vis_idx) {
                        self.grid.multi_selected = prev_multi;
                        self.grid.selected = Some(vis_idx);
                        self.sync_tab_selection();
                    } else {
                        self.set_selected_vis_idx(Some(vis_idx));
                    }
                    acted = true;
                }
                GridAction::Activated(vis_idx) => {
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis_idx)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        self.open_entry(&ent);
                    }
                    acted = true;
                }
                GridAction::ContextMenu(vis_idx, cx, cy) => {
                    if !self.grid.multi_selected.contains(&vis_idx) {
                        self.set_selected_vis_idx(Some(vis_idx));
                    }
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis_idx)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        let items = self.build_item_context_menu(&ent);
                        self.ctx_menu.show(cx, cy, self.width, self.height, items);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                GridAction::None => {
                    if let PointerEvent::Down { x, y, button: 2 } = ev {
                        if main_r.contains(x, y) && !self.ctx_menu.open {
                            let items = self.build_empty_context_menu();
                            self.ctx_menu.show(x, y, self.width, self.height, items);
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                    }
                }
            }
        } else {
            let labels = self.table_col_labels();
            let cols = self.table_col_specs(main_r.w, &labels);
            match self.table.interact(main_r, &cols, ev) {
                TableAction::HeaderClicked(_) => {
                    self.sort_and_filter();
                    acted = true;
                }
                TableAction::Selected(_) | TableAction::SelectionChanged => {
                    self.sync_tab_selection();
                    acted = true;
                }
                TableAction::Activated(vis) => {
                    self.sync_tab_selection();
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        self.open_entry(&ent);
                    }
                    acted = true;
                }
                TableAction::RightClicked(vis, rx, ry) => {
                    self.sync_tab_selection();
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        let items = self.build_item_context_menu(&ent);
                        self.ctx_menu.show(rx, ry, self.width, self.height, items);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                TableAction::EmptyRightClicked(rx, ry) => {
                    let items = self.build_empty_context_menu();
                    self.ctx_menu.show(rx, ry, self.width, self.height, items);
                    let _ = self.ui.finish(ev);
                    return true;
                }
                TableAction::Redraw => {
                    acted = true;
                }
                TableAction::None => {}
            }
        }

        let item_hovered = if self.view_grid {
            self.grid.hovered.is_some()
        } else {
            self.table.hovered_row.is_some() || self.table.hovered_col.is_some()
        };
        win.setCursor(if search_r.contains(mx, my) || self.breadcrumb.is_over_edit_area(path_r, mx, my) {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() || item_hovered || self.breadcrumb.is_over_segment() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }

    // ── Custom Drawing Helpers ──────────────────────────────────────────────

}
