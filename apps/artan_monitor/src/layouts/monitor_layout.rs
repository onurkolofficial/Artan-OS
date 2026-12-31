//! # System Monitor Responsive Layout (`src/layouts/monitor_layout.rs`)
//!
//! Computes all sidebar, content, filter, table, startup list, and footer button
//! bounds once and registers them in [`ViewTree`] for `getById` lookups.

use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::id;
use crate::models::monitor_model::{
    SIDEBAR_W, TAB_APPLICATIONS, TAB_PROCESSES, TAB_SERVICES, TAB_STARTUP,
};

pub struct MonitorLayout;

impl MonitorLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, active_tab: usize) {
        tree.beginLayout();

        tree.register(id::TOP_BAR, Rect::new(0, 0, width.max(0), CSD_HEADER_H));

        let side = Rect::new(0, CSD_HEADER_H, SIDEBAR_W, (height - CSD_HEADER_H).max(120));
        tree.register(id::SIDEBAR, side);
        for idx in 0..5 {
            let item_r = Rect::new(12, CSD_HEADER_H + 38 + (idx as i32) * 42, SIDEBAR_W - 24, 36);
            tree.register(id::side_tab(idx), item_r).focusable();
        }
        let set_r = Rect::new(12, height - 48, SIDEBAR_W - 24, 36);
        tree.register(id::SIDE_SETTINGS, set_r).focusable();

        let content = Rect::new(
            SIDEBAR_W,
            CSD_HEADER_H,
            (width - SIDEBAR_W).max(240),
            (height - CSD_HEADER_H).max(160),
        );
        tree.register(id::CONTENT, content);

        let filter_r = Rect::new(
            content.x + 16,
            content.y + 12,
            (content.w - 32).max(140),
            BUTTON_HEIGHT_COMPACT,
        );
        tree.setVisible(id::PROC_FILTER, active_tab == TAB_PROCESSES);
        tree.register(id::PROC_FILTER, filter_r).focusable();

        let top_pad = if active_tab == TAB_PROCESSES { 54 } else { 42 };
        let table_y = content.y + top_pad;
        let table_r = Rect::new(
            content.x,
            table_y,
            content.w.max(200),
            (height - table_y - 82).max(100),
        );
        tree.setVisible(
            id::TAB_TABLE,
            matches!(active_tab, TAB_APPLICATIONS | TAB_PROCESSES | TAB_SERVICES),
        );
        tree.register(id::TAB_TABLE, table_r);

        let startup_y = content.y + 44;
        let startup_r = Rect::new(
            content.x + 16,
            startup_y,
            (content.w - 32).max(180),
            (height - startup_y - 84).max(100),
        );
        tree.setVisible(id::STARTUP_LIST, active_tab == TAB_STARTUP);
        tree.register(id::STARTUP_LIST, startup_r);

        let btn_left = Rect::new(content.x + 16, height - 74, 146, BUTTON_HEIGHT);
        let btn_app_ref = Rect::new(content.x + 16, height - 74, 118, BUTTON_HEIGHT);
        let btn_right = Rect::new(width - 172, height - 74, 156, BUTTON_HEIGHT);

        let new_task_r = if active_tab == TAB_APPLICATIONS {
            Rect::new(btn_app_ref.right() + 10, height - 74, 168, BUTTON_HEIGHT)
        } else {
            Rect::new(content.x + 16, height - 74, 168, BUTTON_HEIGHT)
        };
        tree.setVisible(
            id::BTN_NEW_TASK,
            matches!(active_tab, TAB_APPLICATIONS | TAB_PROCESSES),
        );
        tree.register(id::BTN_NEW_TASK, new_task_r).focusable();

        tree.setVisible(id::BTN_APP_REFRESH, active_tab == TAB_APPLICATIONS);
        tree.setVisible(id::BTN_END_APP, active_tab == TAB_APPLICATIONS);
        tree.register(id::BTN_APP_REFRESH, btn_app_ref).focusable();
        tree.register(id::BTN_END_APP, btn_right).focusable();

        tree.setVisible(id::BTN_END_TASK, active_tab == TAB_PROCESSES);
        tree.register(id::BTN_END_TASK, btn_right).focusable();

        let svc_y = height - 74;
        let bw = ((content.w - 56) / 4).max(86);
        let svc_ids = [
            id::BTN_SVC_START,
            id::BTN_SVC_STOP,
            id::BTN_SVC_RESTART,
            id::BTN_SVC_REFRESH,
        ];
        for (i, &sid) in svc_ids.iter().enumerate() {
            let r = Rect::new(content.x + 16 + (i as i32) * (bw + 8), svc_y, bw, BUTTON_HEIGHT);
            tree.setVisible(sid, active_tab == TAB_SERVICES);
            tree.register(sid, r).focusable();
        }

        tree.setVisible(id::BTN_STARTUP_REFRESH, active_tab == TAB_STARTUP);
        tree.setVisible(id::BTN_STARTUP_TOGGLE, active_tab == TAB_STARTUP);
        tree.register(id::BTN_STARTUP_REFRESH, btn_left).focusable();
        tree.register(id::BTN_STARTUP_TOGGLE, btn_right).focusable();
    }
}
