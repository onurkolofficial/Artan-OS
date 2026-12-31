//! # Archive Manager Non-Overlapping Responsive Layout (`src/layouts/archive_layout.rs`)

use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::id;

pub const TOOLBAR_H: i32 = 46;
pub const SUB_BAR_H: i32 = 34;
pub const FOOTER_H: i32 = 28;
pub const SIDEBAR_W: i32 = 208;

pub struct ArchiveLayout;

impl ArchiveLayout {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        tree: &mut ViewTree,
        win_w: i32,
        win_h: i32,
        has_archive: bool,
        has_locked: bool,
        folder_browse: bool,
        show_preview: bool,
    ) {
        tree.beginLayout();

        // 1. Unified 44px CSD Header
        tree.register(id::TOP_BAR, Rect::new(0, 0, win_w, CSD_HEADER_H));
        let set_r = Rect::new(win_w - 152, (CSD_HEADER_H - 28) / 2, 28, 28);
        tree.register(id::BTN_HDR_SETTINGS, set_r).focusable();
        let hdr_unlock_r = if has_locked {
            Rect::new((set_r.x - 94).max(200), (CSD_HEADER_H - 28) / 2, 86, 28)
        } else {
            Rect::new(0, 0, 0, 0)
        };
        tree.register(id::BTN_HDR_UNLOCK, hdr_unlock_r);

        // 2. Non-overlapping Action Toolbar (46px)
        let bar = Rect::new(0, CSD_HEADER_H, win_w, TOOLBAR_H);
        tree.register(id::TOOLBAR, bar);
        let by = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let bh = BUTTON_HEIGHT_COMPACT;

        let left_specs = [
            (id::BTN_OPEN, 66),
            (id::BTN_NEW_ARCHIVE, 86),
            (id::BTN_EXTRACT_ALL, 98),
            (id::BTN_EXTRACT_ONE, 78),
            (id::BTN_TEST, 58),
        ];
        let mut x = 10;
        for (wid, w) in left_specs {
            tree.register(wid, Rect::new(x, by, w, bh)).focusable();
            x += w + 6;
        }
        let left_end = x + 4;

        let view_r = Rect::new(win_w - 40, by, 30, bh);
        tree.register(id::BTN_VIEW_MODE, view_r).focusable();

        let filter_avail = view_r.x - 8 - left_end;
        let filter_r = if filter_avail >= 84 {
            let fw = filter_avail.min(220);
            Rect::new(view_r.x - 8 - fw, by, fw, bh)
        } else {
            Rect::new(0, 0, 0, 0)
        };
        tree.register(id::FILTER_INPUT, filter_r).focusable();

        // 3. Optional Virtual-Folder Breadcrumb Sub-bar (34px)
        let show_sub = has_archive && folder_browse;
        let sub_r = if show_sub {
            Rect::new(0, bar.bottom(), win_w, SUB_BAR_H)
        } else {
            Rect::new(0, bar.bottom(), 0, 0)
        };
        tree.register(id::SUB_BAR, sub_r);
        if show_sub {
            tree.register(id::BTN_UP_DIR, Rect::new(10, sub_r.y + 4, 28, 26))
                .focusable();
            tree.register(
                id::ARCHIVE_BREADCRUMB,
                Rect::new(44, sub_r.y + 2, (win_w - 54).max(80), 30),
            );
        } else {
            tree.register(id::BTN_UP_DIR, Rect::new(0, 0, 0, 0));
            tree.register(id::ARCHIVE_BREADCRUMB, Rect::new(0, 0, 0, 0));
        }

        // 4. Body Workspace vs Welcome / Empty State
        let body_y = if show_sub {
            sub_r.bottom() + 6
        } else {
            bar.bottom() + 8
        };
        let body_h = (win_h - body_y - FOOTER_H - 6).max(120);

        if !has_archive {
            let cw = (win_w - 48).clamp(360, 560);
            let ch = (body_h - 24).clamp(246, 304);
            let card = Rect::new((win_w - cw) / 2, body_y + (body_h - ch) / 2, cw, ch);
            tree.register(id::WELCOME_CARD, card);

            let btn_w = 158;
            let btn_h = 36;
            let gap = 12;
            let bx = card.x + (card.w - (btn_w * 2 + gap)) / 2;
            let cby = card.y + 148;
            tree.register(id::WELCOME_OPEN, Rect::new(bx, cby, btn_w, btn_h))
                .focusable();
            tree.register(
                id::WELCOME_CREATE,
                Rect::new(bx + btn_w + gap, cby, btn_w, btn_h),
            )
            .focusable();

            tree.register(id::INFO_SIDEBAR, Rect::new(0, 0, 0, 0));
            tree.register(id::BTN_SIDE_UNLOCK, Rect::new(0, 0, 0, 0));
            tree.register(id::MAIN_TABLE, Rect::new(0, 0, 0, 0));
            tree.register(id::PREVIEW_PANE, Rect::new(0, 0, 0, 0));
        } else {
            tree.register(id::WELCOME_CARD, Rect::new(0, 0, 0, 0));
            tree.register(id::WELCOME_OPEN, Rect::new(0, 0, 0, 0));
            tree.register(id::WELCOME_CREATE, Rect::new(0, 0, 0, 0));

            let sb = if win_w >= 680 {
                Rect::new(10, body_y, SIDEBAR_W, body_h)
            } else {
                Rect::new(0, 0, 0, 0)
            };
            tree.register(id::INFO_SIDEBAR, sb);
            let side_unlock = if sb.w > 0 && has_locked {
                Rect::new(sb.x + 12, sb.y + 114, sb.w - 24, 32)
            } else {
                Rect::new(0, 0, 0, 0)
            };
            tree.register(id::BTN_SIDE_UNLOCK, side_unlock);

            let rx = if sb.w > 0 { sb.right() + 10 } else { 10 };
            let rw = (win_w - rx - 10).max(200);

            if show_preview && body_h >= 270 {
                let prev_h = 132;
                let gap = 8;
                let table_h = (body_h - prev_h - gap).max(110);
                let table_r = Rect::new(rx, body_y, rw, table_h);
                let prev_r = Rect::new(rx, table_r.bottom() + gap, rw, prev_h);
                tree.register(id::MAIN_TABLE, table_r);
                tree.register(id::PREVIEW_PANE, prev_r);
            } else {
                tree.register(id::MAIN_TABLE, Rect::new(rx, body_y, rw, body_h));
                tree.register(id::PREVIEW_PANE, Rect::new(0, 0, 0, 0));
            }
        }

        // 5. Status Footer
        tree.register(id::STATUS_BAR, Rect::new(0, win_h - FOOTER_H, win_w, FOOTER_H));
    }
}
