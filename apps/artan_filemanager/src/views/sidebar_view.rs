//! # File Manager Docked Places & Drives Sidebar View (`src/views/sidebar_view.rs`)

use alloc::string::String;

use libartan_ui::{
    draw_sidebar_item_styled, draw_sidebar_panel_styled, draw_sidebar_section_styled, Canvas, Rect,
    SidebarStyle, Theme,
};

use crate::app::FileManagerWindow;
use crate::id;

impl FileManagerWindow {
    pub(crate) fn draw_sidebar(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.tree.rectOf(id::SIDEBAR);
        if side.w <= 0 {
            return;
        }
        draw_sidebar_panel_styled(canvas, theme, side, SidebarStyle::Docked);

        let total_h = self.sidebar_content_height();
        self.sidebar_scroll.set_bounds(total_h, side.h);

        let cur = String::from(self.cwd().trim_end_matches('/'));
        let drop_p = self
            .sidebar_drop_path
            .as_ref()
            .map(|(p, _)| String::from(p.trim_end_matches('/')));
        let places = self.places();
        let sys_items = self.system_places();
        let item_w = side.w - 20;

        canvas.set_clip(Some(side));

        let mut y = side.y - self.sidebar_scroll.offset;
        let places_hdr = self.loc.tr("filemanager.section.places", "PLACES");
        let hdr_r = Rect::new(side.x + 10, y + 4, item_w, 24);
        if hdr_r.bottom() > side.y && hdr_r.y < side.bottom() {
            draw_sidebar_section_styled(canvas, theme, hdr_r, &places_hdr, SidebarStyle::Docked);
        }
        y += 30;
        for (i, pl) in places.iter().enumerate() {
            let r = Rect::new(side.x + 10, y, item_w, 32);
            if r.bottom() > side.y && r.y < side.bottom() {
                let p_clean = pl.path.trim_end_matches('/');
                let active = cur.as_str() == p_clean;
                let is_drop = drop_p.as_deref() == Some(p_clean);
                draw_sidebar_item_styled(
                    canvas,
                    theme,
                    &self.ui,
                    id::place_id(i),
                    r,
                    &pl.label,
                    pl.icon,
                    active,
                    is_drop,
                    SidebarStyle::Docked,
                );
            }
            y += 34;
        }

        let drv_hdr = self.loc.tr("filemanager.section.drives", "DRIVES");
        let drv_hdr_r = Rect::new(side.x + 10, y + 6, item_w, 24);
        if drv_hdr_r.bottom() > side.y && drv_hdr_r.y < side.bottom() {
            draw_sidebar_section_styled(canvas, theme, drv_hdr_r, &drv_hdr, SidebarStyle::Docked);
        }
        y += 32;
        for (i, dr) in self.drives.iter().enumerate() {
            let r = Rect::new(side.x + 10, y, item_w, 32);
            if r.bottom() > side.y && r.y < side.bottom() {
                let p_clean = dr.path.trim_end_matches('/');
                let active = cur.as_str() == p_clean;
                let is_drop = drop_p.as_deref() == Some(p_clean);
                draw_sidebar_item_styled(
                    canvas,
                    theme,
                    &self.ui,
                    id::drive_id(i),
                    r,
                    &dr.label,
                    dr.icon,
                    active,
                    is_drop,
                    SidebarStyle::Docked,
                );
            }
            y += 34;
        }

        let sys_hdr = self.loc.tr("filemanager.section.system", "SYSTEM");
        let sys_hdr_r = Rect::new(side.x + 10, y + 6, item_w, 24);
        if sys_hdr_r.bottom() > side.y && sys_hdr_r.y < side.bottom() {
            draw_sidebar_section_styled(canvas, theme, sys_hdr_r, &sys_hdr, SidebarStyle::Docked);
        }
        y += 32;
        for (i, sp) in sys_items.iter().enumerate() {
            let r = Rect::new(side.x + 10, y, item_w, 32);
            if r.bottom() > side.y && r.y < side.bottom() {
                let p_clean = sp.path.trim_end_matches('/');
                let active = cur.as_str() == p_clean;
                let is_drop = drop_p.as_deref() == Some(p_clean);
                draw_sidebar_item_styled(
                    canvas,
                    theme,
                    &self.ui,
                    id::system_id(i),
                    r,
                    &sp.label,
                    sp.icon,
                    active,
                    is_drop,
                    SidebarStyle::Docked,
                );
            }
            y += 34;
        }

        canvas.set_clip(None);
        let track = Self::sidebar_scrollbar_track(side);
        self.sidebar_scroll.draw_scrollbar(canvas, theme, track);
    }

}
