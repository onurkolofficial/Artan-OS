//! # Artan UI MVC Primitives & Reusable Layout Templates (`sdk/libartan-ui/src/mvc.rs`)
//!
//! Provides standard MVC building blocks for Artan OS applications:
//! - Compile-time & runtime UI IDs (`artan_ids!`, `ui_id`, `ui_id_indexed`, `IntoUiId`)
//! - Element registry (`ViewTree` with `getById("view_id")` and `getById(id::VIEW_ID)`)
//! - Screen/subpage navigation stack (`AppRouter<Route>`)
//! - Reusable integer-only responsive window layout skeletons (`CsdToolbarLayout`,
//!   `TabWorkspaceLayout`, `SidebarDetailLayout`, `SplitWorkspaceLayout`)

#![allow(non_snake_case)]

pub use artan_ui::{
    artan_ids, ui_id, ui_id_indexed, AppRouter, ElementNode, IntoUiId, ViewTree,
};

use artan_ui::{Rect, SplitPane};

use crate::chrome::CSD_HEADER_H;

/// Standard layout slot identifiers registered by SDK layout templates.
pub mod slot_id {
    use artan_ui::artan_ids;

    artan_ids! {
        HEADER     = "slot.header",
        TOOLBAR    = "slot.toolbar",
        AUX_BAR    = "slot.aux_bar",
        SIDEBAR    = "slot.sidebar",
        BODY       = "slot.body",
        LEFT_PANE  = "slot.left_pane",
        RIGHT_PANE = "slot.right_pane",
        STATUSBAR  = "slot.statusbar",
    }
}

/// Standard CSD header + optional toolbar + content body + optional status bar layout.
#[derive(Debug, Clone, Copy)]
pub struct CsdToolbarLayout {
    pub header: Rect,
    pub toolbar: Rect,
    pub body: Rect,
    pub statusbar: Rect,
}

impl CsdToolbarLayout {
    pub fn compute(width: i32, height: i32, toolbar_h: i32, status_h: i32, pad: i32) -> Self {
        let header = Rect::new(0, 0, width.max(0), CSD_HEADER_H);
        let toolbar = if toolbar_h > 0 {
            Rect::new(0, CSD_HEADER_H, width.max(0), toolbar_h)
        } else {
            Rect::default()
        };
        let top = CSD_HEADER_H + toolbar_h.max(0) + pad;
        let status_y = (height - status_h.max(0)).max(top);
        let statusbar = if status_h > 0 {
            Rect::new(0, status_y, width.max(0), status_h)
        } else {
            Rect::default()
        };
        let body = Rect::new(
            pad,
            top,
            (width - pad * 2).max(0),
            (status_y - top - pad).max(0),
        );
        Self {
            header,
            toolbar,
            body,
            statusbar,
        }
    }

    pub fn register(&self, tree: &mut ViewTree) {
        tree.register(slot_id::HEADER, self.header);
        if self.toolbar.h > 0 {
            tree.register(slot_id::TOOLBAR, self.toolbar);
        }
        tree.register(slot_id::BODY, self.body);
        if self.statusbar.h > 0 {
            tree.register(slot_id::STATUSBAR, self.statusbar);
        }
    }
}

/// Multi-tab CSD header + toolbar + optional collapsible aux bar (e.g. Find/Replace) + body + status bar.
#[derive(Debug, Clone, Copy)]
pub struct TabWorkspaceLayout {
    pub header: Rect,
    pub toolbar: Rect,
    pub aux_bar: Rect,
    pub body: Rect,
    pub statusbar: Rect,
}

impl TabWorkspaceLayout {
    pub fn compute(
        width: i32,
        height: i32,
        toolbar_h: i32,
        aux_h: i32,
        status_h: i32,
        pad: i32,
    ) -> Self {
        let header = Rect::new(0, 0, width.max(0), CSD_HEADER_H);
        let toolbar = Rect::new(0, CSD_HEADER_H, width.max(0), toolbar_h.max(0));
        let after_tb = CSD_HEADER_H + toolbar_h.max(0) + 4;
        let aux_bar = if aux_h > 0 {
            Rect::new(pad, after_tb, (width - pad * 2).max(0), aux_h)
        } else {
            Rect::default()
        };
        let body_top = if aux_h > 0 {
            aux_bar.bottom() + 6
        } else {
            after_tb
        };
        let status_y = (height - status_h.max(0)).max(body_top);
        let statusbar = if status_h > 0 {
            Rect::new(0, status_y, width.max(0), status_h)
        } else {
            Rect::default()
        };
        let body = Rect::new(
            pad,
            body_top,
            (width - pad * 2).max(0),
            (status_y - body_top - 4).max(0),
        );
        Self {
            header,
            toolbar,
            aux_bar,
            body,
            statusbar,
        }
    }

    pub fn register(&self, tree: &mut ViewTree) {
        tree.register(slot_id::HEADER, self.header);
        tree.register(slot_id::TOOLBAR, self.toolbar);
        if self.aux_bar.h > 0 {
            tree.register(slot_id::AUX_BAR, self.aux_bar);
        }
        tree.register(slot_id::BODY, self.body);
        if self.statusbar.h > 0 {
            tree.register(slot_id::STATUSBAR, self.statusbar);
        }
    }
}

/// CSD header + collapsible/responsive left sidebar + main content + status bar layout.
#[derive(Debug, Clone, Copy)]
pub struct SidebarDetailLayout {
    pub header: Rect,
    pub sidebar: Rect,
    pub content: Rect,
    pub statusbar: Rect,
    pub sidebar_visible: bool,
}

impl SidebarDetailLayout {
    pub fn compute(
        width: i32,
        height: i32,
        sidebar_w: i32,
        collapse_below: i32,
        force_hide: bool,
        status_h: i32,
        pad: i32,
    ) -> Self {
        let header = Rect::new(0, 0, width.max(0), CSD_HEADER_H);
        let top = CSD_HEADER_H + pad;
        let status_y = (height - status_h.max(0)).max(top);
        let statusbar = if status_h > 0 {
            Rect::new(0, status_y, width.max(0), status_h)
        } else {
            Rect::default()
        };
        let body_h = (status_y - top - pad).max(0);
        let show_sb = !force_hide && width >= collapse_below && sidebar_w > 0;
        let sidebar = if show_sb {
            Rect::new(pad, top, sidebar_w, body_h)
        } else {
            Rect::default()
        };
        let content_x = if show_sb { sidebar.right() + pad } else { pad };
        let content = Rect::new(content_x, top, (width - content_x - pad).max(0), body_h);
        Self {
            header,
            sidebar,
            content,
            statusbar,
            sidebar_visible: show_sb,
        }
    }

    pub fn register(&self, tree: &mut ViewTree) {
        tree.register(slot_id::HEADER, self.header);
        if self.sidebar_visible {
            tree.register(slot_id::SIDEBAR, self.sidebar);
        }
        tree.register(slot_id::BODY, self.content);
        if self.statusbar.h > 0 {
            tree.register(slot_id::STATUSBAR, self.statusbar);
        }
    }
}

/// CSD header + optional toolbar + draggable [`SplitPane`] dual-pane workspace + status bar.
#[derive(Debug, Clone, Copy)]
pub struct SplitWorkspaceLayout {
    pub header: Rect,
    pub toolbar: Rect,
    pub split_area: Rect,
    pub left_pane: Rect,
    pub divider: Rect,
    pub right_pane: Rect,
    pub statusbar: Rect,
}

impl SplitWorkspaceLayout {
    pub fn compute(
        width: i32,
        height: i32,
        toolbar_h: i32,
        status_h: i32,
        pad: i32,
        split: &SplitPane,
    ) -> Self {
        let base = CsdToolbarLayout::compute(width, height, toolbar_h, status_h, pad);
        let (left_pane, divider, right_pane) = split.panes(base.body);
        Self {
            header: base.header,
            toolbar: base.toolbar,
            split_area: base.body,
            left_pane,
            divider,
            right_pane,
            statusbar: base.statusbar,
        }
    }

    pub fn register(&self, tree: &mut ViewTree) {
        tree.register(slot_id::HEADER, self.header);
        if self.toolbar.h > 0 {
            tree.register(slot_id::TOOLBAR, self.toolbar);
        }
        tree.register(slot_id::BODY, self.split_area);
        tree.register(slot_id::LEFT_PANE, self.left_pane);
        tree.register(slot_id::RIGHT_PANE, self.right_pane);
        if self.statusbar.h > 0 {
            tree.register(slot_id::STATUSBAR, self.statusbar);
        }
    }
}
