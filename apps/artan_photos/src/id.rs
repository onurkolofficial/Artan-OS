use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    HDR_BTN_HOME       = "photos.hdr.home",
    HDR_BTN_OPEN       = "photos.hdr.open",
    HDR_BTN_GRID       = "photos.hdr.grid",
    HDR_BTN_INFO       = "photos.hdr.info",
    HDR_BTN_FS         = "photos.hdr.fs",
    HDR_BTN_SETTINGS   = "photos.hdr.settings",

    VIEWPORT           = "photos.viewport",
    DOCK               = "photos.dock",
    BTN_HOME_OPEN      = "photos.home.open",
    BTN_EMPTY_OPEN     = "photos.empty.open",
    BTN_NAV_PREV       = "photos.nav.prev",
    BTN_NAV_NEXT       = "photos.nav.next",
    BTN_GRID_REFRESH   = "photos.grid.refresh",

    BTN_PREV           = "photos.btn.prev",
    BTN_NEXT           = "photos.btn.next",
    BTN_ZOUT           = "photos.btn.zout",
    BTN_ZFIT           = "photos.btn.zfit",
    BTN_ZIN            = "photos.btn.zin",
    BTN_ROT_CCW        = "photos.btn.rot_ccw",
    BTN_ROT_CW         = "photos.btn.rot_cw",
    BTN_FLIP_H         = "photos.btn.flip_h",
    BTN_FLIP_V         = "photos.btn.flip_v",
    BTN_SLIDE          = "photos.btn.slide",
    BTN_WP             = "photos.btn.wp",

    BTN_INSP_COPY      = "photos.insp.copy",
    BTN_INSP_WP        = "photos.insp.wp",
    BTN_FS_EXIT        = "photos.fs.exit",

    SET_BACK           = "photos.set.back",
    SET_RESET          = "photos.set.reset",
    SET_CAT_VIEWING    = "photos.set.cat.viewing",
    SET_CAT_GALLERY    = "photos.set.cat.gallery",
    SET_CAT_SHORTCUTS  = "photos.set.cat.shortcuts",
    SET_TOG_CHECKER    = "photos.set.tog.checker",
    SET_TOG_START_INFO = "photos.set.tog.start_info",
    SET_TOG_SLIDE_LOOP = "photos.set.tog.slide_loop",
    SET_TOG_WP_NOTIFY  = "photos.set.tog.wp_notify",
}

pub const ID_SET_SEG_START_MODE: WidgetId = 0x6900_0100;
pub const ID_SET_SEG_THUMB_SIZE: WidgetId = 0x6900_0110;
pub const ID_SET_NUM_ZOOM_BASE: WidgetId = 0x6900_0120;
pub const ID_SET_NUM_SLIDE_BASE: WidgetId = 0x6900_0130;

#[inline]
pub const fn home_card(idx: usize) -> WidgetId {
    ui_id_indexed("photos.home.card", idx)
}
