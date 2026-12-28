use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    BODY         = "clock.body",
    SW_TOGGLE    = "clock.sw.toggle",
    SW_LAP       = "clock.sw.lap",
    SW_RESET     = "clock.sw.reset",
    TM_TOGGLE    = "clock.tm.toggle",
    TM_RESET     = "clock.tm.reset",
    TM_P1        = "clock.tm.p1",
    TM_P3        = "clock.tm.p3",
    TM_P5        = "clock.tm.p5",
    TM_P10       = "clock.tm.p10",
    TM_ADD10S    = "clock.tm.add10s",
    TM_ADD1M     = "clock.tm.add1m",
    TM_SUB10S    = "clock.tm.sub10s",
    AL_H_DEC     = "clock.al.h_dec",
    AL_H_INC     = "clock.al.h_inc",
    AL_M_DEC     = "clock.al.m_dec",
    AL_M_INC     = "clock.al.m_inc",
    AL_ADD       = "clock.al.add",
    AL_TEST      = "clock.al.test",
}

#[inline]
pub const fn alarm_toggle(idx: usize) -> WidgetId {
    ui_id_indexed("clock.al.toggle", idx)
}

#[inline]
pub const fn alarm_del(idx: usize) -> WidgetId {
    ui_id_indexed("clock.al.del", idx)
}
