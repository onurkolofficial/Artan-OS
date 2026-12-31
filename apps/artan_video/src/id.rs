use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    HDR_BTN_HOME       = "video.hdr.home",
    HDR_BTN_OPEN       = "video.hdr.open",
    HDR_BTN_INFO       = "video.hdr.info",
    HDR_BTN_PLAYLIST   = "video.hdr.playlist",
    HDR_BTN_FS         = "video.hdr.fs",
    HDR_BTN_SETTINGS   = "video.hdr.settings",

    VIEWPORT           = "video.viewport",
    DRAWER             = "video.drawer",
    SCRUBBER           = "video.scrubber",
    TRANSPORT_BAR      = "video.transport",
    BTN_HOME_OPEN      = "video.home.open",
    BTN_EMPTY_OPEN     = "video.empty.open",
    BTN_DRAWER_REFRESH = "video.drawer.refresh",
    BTN_INFO_COPY      = "video.info.copy",

    BTN_PREV_VID       = "video.btn.prev_vid",
    BTN_PREV_F         = "video.btn.prev_f",
    BTN_PLAY           = "video.btn.play",
    BTN_NEXT_F         = "video.btn.next_f",
    BTN_NEXT_VID       = "video.btn.next_vid",
    BTN_LOOP           = "video.btn.loop",
    BTN_SPEED          = "video.btn.speed",
    BTN_SCALE          = "video.btn.scale",

    BTN_FS_EXIT        = "video.fs.exit",

    SET_BACK           = "video.set.back",
    SET_RESET          = "video.set.reset",
    SET_CAT_PLAYBACK   = "video.set.cat.playback",
    SET_CAT_DISPLAY    = "video.set.cat.display",
    SET_CAT_SHORTCUTS  = "video.set.cat.shortcuts",
    SET_TOG_AUTOPLAY   = "video.set.tog.autoplay",
    SET_TOG_LOOP       = "video.set.tog.loop",
    SET_TOG_AUTO_NEXT  = "video.set.tog.auto_next",
    SET_TOG_OSD        = "video.set.tog.osd",
    SET_TOG_START_PL   = "video.set.tog.start_pl",
    SET_TOG_FRAME_CNT  = "video.set.tog.frame_cnt",
}

pub const ID_SET_SEG_SCALE_BASE: WidgetId = 0x6800_0100;
pub const ID_SET_NUM_STEP_BASE: WidgetId = 0x6800_0120;

#[inline]
pub const fn home_card(idx: usize) -> WidgetId {
    ui_id_indexed("video.home.card", idx)
}
