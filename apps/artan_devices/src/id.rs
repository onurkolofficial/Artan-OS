use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    HDR_BTN_REFRESH  = "devices.hdr.refresh",
    HDR_BTN_SETTINGS = "devices.hdr.settings",
    SIDEBAR          = "devices.sidebar",
    CONTENT          = "devices.content",
    SIDE_SETTINGS    = "devices.side.settings",

    OV_BTN_REFRESH   = "devices.ov.refresh",
    OV_BTN_EXPORT    = "devices.ov.export",

    TOOLBAR          = "devices.toolbar",
    SEARCH_INPUT     = "devices.search",
    BTN_COPY         = "devices.btn.copy",
    DEVICE_LIST      = "devices.list",
    INSPECTOR        = "devices.inspector",
    BTN_OPEN_DETAIL  = "devices.insp.detail",
    BTN_INSP_COPY    = "devices.insp.copy",
    BTN_ACT_1        = "devices.btn.act1",
    BTN_ACT_2        = "devices.btn.act2",
    BTN_ACT_3        = "devices.btn.act3",

    DET_BACK         = "devices.det.back",
    DET_REFRESH      = "devices.det.refresh",
    DET_COPY         = "devices.det.copy",
    DET_TOG_1        = "devices.det.tog1",
    DET_TOG_2        = "devices.det.tog2",
    DET_BTN_1        = "devices.det.btn1",
    DET_BTN_2        = "devices.det.btn2",
    DET_BTN_3        = "devices.det.btn3",

    SET_BACK            = "devices.set.back",
    SET_RESET           = "devices.set.reset",
    SET_CAT_GENERAL     = "devices.set.cat.general",
    SET_CAT_DISPLAY     = "devices.set.cat.display",
    SET_CAT_SHORTCUTS   = "devices.set.cat.shortcuts",
    SET_TOG_AUTO_REF    = "devices.set.tog.auto_ref",
    SET_TOG_NOTIFY_COPY = "devices.set.tog.notify_copy",
    SET_TOG_SHOW_RAW    = "devices.set.tog.show_raw",
    SET_TOG_COMPACT     = "devices.set.tog.compact",
    SET_TOG_BADGES      = "devices.set.tog.badges",
    SET_TOG_EXPORT_ALL  = "devices.set.tog.export_all",
}

pub const ID_SET_NUM_REF_BASE: WidgetId = 0x6700_0120;
pub const ID_DET_SEG_1_BASE: WidgetId = 0x6700_0200;
pub const ID_DET_NUM_1_BASE: WidgetId = 0x6700_0220;
pub const ID_DET_NUM_2_BASE: WidgetId = 0x6700_0240;

#[inline]
pub const fn side_section(idx: usize) -> WidgetId {
    ui_id_indexed("devices.side.sec", idx)
}

#[inline]
pub const fn overview_card(idx: usize) -> WidgetId {
    ui_id_indexed("devices.ov.card", idx)
}
