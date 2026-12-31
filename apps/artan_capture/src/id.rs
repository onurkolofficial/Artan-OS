use libartan_ui::{artan_ids, WidgetId};

artan_ids! {
    MODE_PHOTO       = "capture.mode.photo",
    MODE_VIDEO       = "capture.mode.video",
    MODE_VOICE       = "capture.mode.voice",
    AREA_FULL        = "capture.area.full",
    AREA_REGION      = "capture.area.region",
    BTN_MIC          = "capture.btn.mic",
    BTN_FPS          = "capture.btn.fps",
    BTN_ACTION       = "capture.btn.action",
    BTN_SETTINGS     = "capture.btn.settings",
    BTN_CLOSE        = "capture.btn.close",

    SET_RESET           = "capture.set.reset",
    SET_CAT_FORMATS     = "capture.set.cat.formats",
    SET_CAT_PATHS       = "capture.set.cat.paths",
    SET_CAT_BEHAVIOR    = "capture.set.cat.behavior",
    SET_TOG_MIC         = "capture.set.tog.mic",
    SET_TOG_HIDE_BAR    = "capture.set.tog.hide_bar",
    SET_TOG_HIDE_REC    = "capture.set.tog.hide_rec",
    SET_TOG_AUTO_CLOSE  = "capture.set.tog.auto_close",
    SET_BTN_BROWSE_IMG  = "capture.set.btn.browse_img",
    SET_BTN_OPEN_IMG    = "capture.set.btn.open_img",
    SET_BTN_BROWSE_VID  = "capture.set.btn.browse_vid",
    SET_BTN_OPEN_VID    = "capture.set.btn.open_vid",
    SET_BTN_BROWSE_AUD  = "capture.set.btn.browse_aud",
    SET_BTN_OPEN_AUD    = "capture.set.btn.open_aud",
}

pub const ID_SET_SEG_IMG_FMT_BASE: WidgetId = 0x6600_0100;
pub const ID_SET_SEG_VID_FMT_BASE: WidgetId = 0x6600_0110;
pub const ID_SET_SEG_FPS_BASE: WidgetId = 0x6600_0120;
pub const ID_SET_SEG_VID_W_BASE: WidgetId = 0x6600_0130;
pub const ID_SET_NUM_QUAL_BASE: WidgetId = 0x6600_0150;
pub const ID_SET_PRESET_IMG_BASE: WidgetId = 0x6600_0200;
pub const ID_SET_PRESET_VID_BASE: WidgetId = 0x6600_0220;
pub const ID_SET_PRESET_AUD_BASE: WidgetId = 0x6600_0240;
