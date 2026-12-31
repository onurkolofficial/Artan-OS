use libartan_ui::{artan_ids, WidgetId};

artan_ids! {
    HDR_BTN_SETTINGS      = "camera.hdr.settings",
    VIEWFINDER            = "camera.viewfinder",
    HUD_BTN_TIMER         = "camera.hud.timer",
    HUD_BTN_GRID          = "camera.hud.grid",
    HUD_BTN_MIRROR        = "camera.hud.mirror",
    HUD_BTN_SCALE         = "camera.hud.scale",
    HUD_BTN_FILTER        = "camera.hud.filter",
    BOTTOM_BAR            = "camera.bottom_bar",
    BTN_GALLERY           = "camera.btn.gallery",
    BTN_SHUTTER           = "camera.btn.shutter",
    BTN_FOLDER            = "camera.btn.folder",

    SET_BACK              = "camera.set.back",
    SET_RESET             = "camera.set.reset",
    SET_CAT_CAPTURE       = "camera.set.cat.capture",
    SET_CAT_VIEWFINDER    = "camera.set.cat.viewfinder",
    SET_CAT_EFFECTS       = "camera.set.cat.effects",
    SET_CAT_DEVICE        = "camera.set.cat.device",
    SET_TOG_MIRROR        = "camera.set.tog.mirror",
    SET_TOG_AUTO_OPEN     = "camera.set.tog.auto_open",
    SET_TOG_HUD           = "camera.set.tog.hud",
    SET_TOG_FILTER_STRIP  = "camera.set.tog.filter_strip",
    SET_TOG_FLASH         = "camera.set.tog.flash",
    SET_TOG_SOUND         = "camera.set.tog.sound",
    SET_BTN_OPEN_PICTURES = "camera.set.btn.open_pictures",
    SET_BTN_OPEN_VIDEOS   = "camera.set.btn.open_videos",
}

pub const ID_FILTER_CHIP_BASE: WidgetId = 0x6400_0100;
pub const ID_SEG_MODE_BASE: WidgetId = 0x6400_0200;
pub const ID_SEG_RES_BASE: WidgetId = 0x6400_0210;

pub const ID_SET_SEG_RES_BASE: WidgetId = 0x6400_0300;
pub const ID_SET_SEG_MODE_BASE: WidgetId = 0x6400_0310;
pub const ID_SET_SEG_TIMER_BASE: WidgetId = 0x6400_0320;
pub const ID_SET_SEG_SCALE_BASE: WidgetId = 0x6400_0330;
pub const ID_SET_SEG_GRID_BASE: WidgetId = 0x6400_0340;
pub const ID_SET_NUM_POLL_BASE: WidgetId = 0x6400_0360;
pub const ID_SET_FILTER_CARD_BASE: WidgetId = 0x6400_0380;
