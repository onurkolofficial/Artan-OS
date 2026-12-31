use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    HDR_BTN_SETTINGS = "clock.hdr.settings",
    SIDEBAR          = "clock.sidebar",
    CONTENT          = "clock.content",
    SIDE_SETTINGS    = "clock.side.settings",

    SW_TOGGLE        = "clock.sw.toggle",
    SW_LAP           = "clock.sw.lap",
    SW_RESET         = "clock.sw.reset",
    TM_TOGGLE        = "clock.tm.toggle",
    TM_RESET         = "clock.tm.reset",
    TM_P1            = "clock.tm.p1",
    TM_P3            = "clock.tm.p3",
    TM_P5            = "clock.tm.p5",
    TM_P10           = "clock.tm.p10",
    TM_ADD10S        = "clock.tm.add10s",
    TM_ADD1M         = "clock.tm.add1m",
    TM_SUB10S        = "clock.tm.sub10s",
    AL_H_DEC         = "clock.al.h_dec",
    AL_H_INC         = "clock.al.h_inc",
    AL_M_DEC         = "clock.al.m_dec",
    AL_M_INC         = "clock.al.m_inc",
    AL_ADD           = "clock.al.add",
    AL_TEST          = "clock.al.test",

    SET_BACK           = "clock.set.back",
    SET_RESET          = "clock.set.reset",
    SET_CAT_DISPLAY    = "clock.set.cat.display",
    SET_CAT_ALERTS     = "clock.set.cat.alerts",
    SET_CAT_SHORTCUTS  = "clock.set.cat.shortcuts",
    SET_TOG_SECONDS    = "clock.set.tog.seconds",
    SET_TOG_ANALOG     = "clock.set.tog.analog",
    SET_TOG_TRAY       = "clock.set.tog.tray",
    SET_TOG_CHIME      = "clock.set.tog.chime",
    SET_TOG_NOTIFY     = "clock.set.tog.notify",
    SET_BTN_TEST_CHIME = "clock.set.btn.test_chime",
}

pub const ID_SET_SEG_FMT_BASE: WidgetId = 0x6500_0100;
pub const ID_SET_SEG_START_BASE: WidgetId = 0x6500_0110;
pub const ID_SET_SEG_CHIME_BASE: WidgetId = 0x6500_0120;
pub const ID_SET_NUM_TIMER_BASE: WidgetId = 0x6500_0140;
pub const ID_SET_NUM_ALSTEP_BASE: WidgetId = 0x6500_0150;

#[inline]
pub const fn side_tab(idx: usize) -> WidgetId {
    ui_id_indexed("clock.side.tab", idx)
}

#[inline]
pub const fn alarm_toggle(idx: usize) -> WidgetId {
    ui_id_indexed("clock.al.toggle", idx)
}

#[inline]
pub const fn alarm_del(idx: usize) -> WidgetId {
    ui_id_indexed("clock.al.del", idx)
}
