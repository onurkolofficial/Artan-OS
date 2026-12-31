//! # Full-Window Hardware Detail & Advanced Settings View (`src/views/detail_view.rs`)
//!
//! Opened on double-clicking any hardware item in the list, pressing `Enter`, or
//! clicking "Details & Settings" in the right-hand inspector. Displays structured
//! specifications, live supplementary telemetry, and real kernel hardware controls.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_option_row, draw_outline_icon,
    draw_section_header, draw_segmented_control, draw_toggle, ButtonVariant, Canvas, Color,
    IconId, NumberInput, PointerEvent, Rect, ScrollState, SegmentedControl, SelectBox, Theme,
    UiState, WidgetId, NUMBER_INPUT_HEIGHT, SELECT_BOX_HEIGHT,
};

use crate::id;
use crate::models::device_model::{
    DetailLiveState, DeviceEntry, DevicePrefs, HardwareKind, DISPLAY_MODES, KBD_SLUGS,
};

const HDR_H: i32 = 68;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;
const BTN_ROW_H: i32 = 34;

pub enum DetailAction {
    None,
    Close,
    Refresh,
    CopyEntry,
    ExecShell(String),
    SpawnCamera,
}

pub struct DetailPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub action: DetailAction,
}

struct DetailLayout {
    hdr: Rect,
    back_btn: Rect,
    ref_btn: Rect,
    copy_btn: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> DetailLayout {
    let hdr = Rect::new(area.x, area.y, area.w, HDR_H);
    let back_btn = Rect::new(hdr.x + 12, hdr.y + (HDR_H - 32) / 2, 86, 32);
    let copy_w = 88;
    let ref_w = 88;
    let copy_btn = Rect::new(hdr.right() - copy_w - 12, hdr.y + (HDR_H - 30) / 2, copy_w, 30);
    let ref_btn = Rect::new(copy_btn.x - ref_w - 8, hdr.y + (HDR_H - 30) / 2, ref_w, 30);

    let vp_y = hdr.bottom() + 10;
    let viewport = Rect::new(area.x, vp_y, area.w, (area.bottom() - vp_y).max(120));
    let sb_track = Rect::new(
        viewport.right() - 8,
        viewport.y + 4,
        6,
        (viewport.h - 8).max(16),
    );
    let content_w = (viewport.w - 16).max(260);

    DetailLayout {
        hdr,
        back_btn,
        ref_btn,
        copy_btn,
        viewport,
        sb_track,
        content_w,
    }
}

fn trailing_rect(row: Rect, w: i32, h: i32) -> Rect {
    let actual_w = w.min((row.w * 56 / 100).max(112));
    Rect::new(
        row.right() - actual_w - 10,
        row.y + (row.h - h) / 2,
        actual_w,
        h,
    )
}

fn interact_segmented(
    ui: &mut UiState,
    id_base: WidgetId,
    rect: Rect,
    count: usize,
    ev: PointerEvent,
) -> Option<usize> {
    for i in 0..count {
        let item_r = SegmentedControl::item_rect(rect, count, i);
        if ui.interact(id_base + i as WidgetId, item_r, ev) {
            return Some(i);
        }
    }
    None
}

fn specs_card_height(
    entry: &DeviceEntry,
    state: &DetailLiveState,
    prefs: &DevicePrefs,
    content_w: i32,
) -> i32 {
    let two_col = content_w >= 540;
    let prop_rows = if entry.props.is_empty() {
        1
    } else if two_col {
        (entry.props.len() + 1) / 2
    } else {
        entry.props.len()
    };
    let mut h = 56 + (prop_rows as i32) * 32 + 12;
    if !state.extra_lines.is_empty() {
        let n = state.extra_lines.len().min(6) as i32;
        h += 24 + n * 20 + 10;
    }
    if prefs.show_raw_line {
        h += 48;
    }
    h
}

fn adv_card_height(kind: HardwareKind) -> i32 {
    let body = match kind {
        HardwareKind::Cpu => BTN_ROW_H + GAP,
        HardwareKind::Power => (ROW_H + GAP) + (BTN_ROW_H + GAP),
        HardwareKind::Network => (TOG_H + GAP) + (BTN_ROW_H + GAP),
        HardwareKind::Bluetooth => (TOG_H + GAP) + (BTN_ROW_H + GAP),
        HardwareKind::Audio => {
            (ROW_H + GAP) * 3 + (TOG_H + GAP) * 2 + (BTN_ROW_H + GAP)
        }
        HardwareKind::Display => {
            (ROW_H + GAP) * 2 + (TOG_H + GAP) + (BTN_ROW_H + GAP)
        }
        HardwareKind::Camera => BTN_ROW_H + GAP,
        HardwareKind::Storage => BTN_ROW_H + GAP,
        HardwareKind::Usb | HardwareKind::Input => (ROW_H + GAP) + (BTN_ROW_H + GAP),
        HardwareKind::Driver => BTN_ROW_H + GAP,
        HardwareKind::Gpu | HardwareKind::Pci => 42 + GAP + BTN_ROW_H + GAP,
    };
    56 + body + 12
}

fn total_content_height(
    entry: &DeviceEntry,
    state: &DetailLiveState,
    prefs: &DevicePrefs,
    feedback: &str,
    content_w: i32,
) -> i32 {
    let specs_h = specs_card_height(entry, state, prefs, content_w);
    let adv_h = adv_card_height(entry.kind);
    let fb_h = if feedback.is_empty() { 0 } else { 44 + GAP };
    specs_h + 12 + adv_h + fb_h + 16
}

fn display_mode_items() -> Vec<String> {
    DISPLAY_MODES.iter().map(|s| String::from(*s)).collect()
}

fn kbd_items(loc: &LocaleCatalog) -> Vec<String> {
    vec![
        loc.tr("devices.det.kbd_trq", "Turkish Q (trq)"),
        loc.tr("devices.det.kbd_trf", "Turkish F (trf)"),
        loc.tr("devices.det.kbd_us", "US English (us)"),
    ]
}

fn adv_controls_top_y(
    l: &DetailLayout,
    entry: &DeviceEntry,
    state: &DetailLiveState,
    prefs: &DevicePrefs,
    sy: i32,
) -> i32 {
    let specs_h = specs_card_height(entry, state, prefs, l.content_w);
    l.viewport.y - sy + specs_h + 12 + 56
}

fn display_res_anchor(
    l: &DetailLayout,
    entry: &DeviceEntry,
    state: &DetailLiveState,
    prefs: &DevicePrefs,
    sy: i32,
) -> Rect {
    let y0 = adv_controls_top_y(l, entry, state, prefs, sy);
    let row_y = y0 + (ROW_H + GAP) + (TOG_H + GAP);
    let row = Rect::new(l.viewport.x + 14, row_y, l.content_w - 28, ROW_H);
    trailing_rect(row, 210, SELECT_BOX_HEIGHT)
}

fn kbd_anchor(
    l: &DetailLayout,
    entry: &DeviceEntry,
    state: &DetailLiveState,
    prefs: &DevicePrefs,
    sy: i32,
) -> Rect {
    let y0 = adv_controls_top_y(l, entry, state, prefs, sy);
    let row = Rect::new(l.viewport.x + 14, y0, l.content_w - 28, ROW_H);
    trailing_rect(row, 220, SELECT_BOX_HEIGHT)
}

fn action_btn_rects(x0: i32, y: i32, w: i32, count: usize) -> [Rect; 3] {
    let gap = 8;
    match count {
        1 => [Rect::new(x0, y, w.min(220), BTN_ROW_H), Rect::default(), Rect::default()],
        2 => {
            let bw = ((w - gap) / 2).min(220);
            [
                Rect::new(x0, y, bw, BTN_ROW_H),
                Rect::new(x0 + bw + gap, y, bw, BTN_ROW_H),
                Rect::default(),
            ]
        }
        _ => {
            let bw = ((w - gap * 2) / 3).min(200);
            [
                Rect::new(x0, y, bw, BTN_ROW_H),
                Rect::new(x0 + bw + gap, y, bw, BTN_ROW_H),
                Rect::new(x0 + (bw + gap) * 2, y, bw, BTN_ROW_H),
            ]
        }
    }
}

pub fn has_open_popup(kind: HardwareKind, sel_disp_res: &SelectBox, sel_kbd: &SelectBox) -> bool {
    match kind {
        HardwareKind::Display => sel_disp_res.open,
        HardwareKind::Usb | HardwareKind::Input => sel_kbd.open,
        _ => false,
    }
}

pub fn close_popups(sel_disp_res: &mut SelectBox, sel_kbd: &mut SelectBox) {
    sel_disp_res.open = false;
    sel_disp_res.hovered = None;
    sel_kbd.open = false;
    sel_kbd.hovered = None;
}

/// Handles keyboard input on the Detail Page. Returns `(consumed, action)`.
#[allow(clippy::too_many_arguments)]
pub fn handle_detail_key(
    kind: HardwareKind,
    state: &mut DetailLiveState,
    num_audio_vol: &mut NumberInput,
    num_mic_vol: &mut NumberInput,
    num_brightness: &mut NumberInput,
    sel_disp_res: &mut SelectBox,
    sel_kbd: &mut SelectBox,
    ch: char,
) -> (bool, DetailAction) {
    // 1. Open SelectBox takes priority
    if kind == HardwareKind::Display && sel_disp_res.open {
        let (consumed, picked) = sel_disp_res.on_key(DISPLAY_MODES.len(), ch);
        if let Some(idx) = picked {
            state.disp_mode_idx = idx.min(DISPLAY_MODES.len() - 1);
            return (
                true,
                DetailAction::ExecShell(format!("display mode {}", DISPLAY_MODES[state.disp_mode_idx])),
            );
        }
        if consumed {
            return (true, DetailAction::None);
        }
    }
    if matches!(kind, HardwareKind::Usb | HardwareKind::Input) && sel_kbd.open {
        let (consumed, picked) = sel_kbd.on_key(KBD_SLUGS.len(), ch);
        if let Some(idx) = picked {
            state.kbd_idx = idx.min(KBD_SLUGS.len() - 1);
            return (
                true,
                DetailAction::ExecShell(format!("kbd {}", KBD_SLUGS[state.kbd_idx])),
            );
        }
        if consumed {
            return (true, DetailAction::None);
        }
    }

    // 2. Focused NumberInputs
    if kind == HardwareKind::Audio {
        if num_audio_vol.focused {
            let (c, v) = num_audio_vol.handle_key(ch);
            if c {
                if let Some(vol) = v {
                    state.audio_vol = vol.clamp(0, 100);
                    return (
                        true,
                        DetailAction::ExecShell(format!("audio vol {}", state.audio_vol)),
                    );
                }
                return (true, DetailAction::None);
            }
        }
        if num_mic_vol.focused {
            let (c, v) = num_mic_vol.handle_key(ch);
            if c {
                if let Some(vol) = v {
                    state.mic_vol = vol.clamp(0, 100);
                    return (
                        true,
                        DetailAction::ExecShell(format!("audio mic vol {}", state.mic_vol)),
                    );
                }
                return (true, DetailAction::None);
            }
        }
    } else if kind == HardwareKind::Display && num_brightness.focused {
        let (c, v) = num_brightness.handle_key(ch);
        if c {
            if let Some(b) = v {
                state.disp_brightness = b.clamp(40, 100);
                return (
                    true,
                    DetailAction::ExecShell(format!("display brightness {}", state.disp_brightness)),
                );
            }
            return (true, DetailAction::None);
        }
    }

    (false, DetailAction::None)
}

/// Handles mouse wheel scrolling on the Detail Page. Returns `(dirty, action)`.
#[allow(clippy::too_many_arguments)]
pub fn scroll_detail_wheel(
    area: Rect,
    entry: &DeviceEntry,
    state: &mut DetailLiveState,
    prefs: &DevicePrefs,
    feedback: &str,
    scroll: &mut ScrollState,
    num_audio_vol: &mut NumberInput,
    num_mic_vol: &mut NumberInput,
    num_brightness: &mut NumberInput,
    sel_disp_res: &mut SelectBox,
    sel_kbd: &mut SelectBox,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, DetailAction) {
    let l = compute_layout(area);
    scroll.set_bounds(
        total_content_height(entry, state, prefs, feedback, l.content_w),
        l.viewport.h,
    );

    // 1. Open SelectBox scroll first
    if entry.kind == HardwareKind::Display && sel_disp_res.open {
        let anchor = display_res_anchor(&l, entry, state, prefs, scroll.offset);
        return (
            sel_disp_res.on_scroll(anchor, DISPLAY_MODES.len(), area, mx, my, delta_y),
            DetailAction::None,
        );
    }
    if matches!(entry.kind, HardwareKind::Usb | HardwareKind::Input) && sel_kbd.open {
        let anchor = kbd_anchor(&l, entry, state, prefs, scroll.offset);
        return (
            sel_kbd.on_scroll(anchor, KBD_SLUGS.len(), area, mx, my, delta_y),
            DetailAction::None,
        );
    }

    // 2. NumberInput wheel stepping
    if l.viewport.contains(mx, my) {
        let y0 = adv_controls_top_y(&l, entry, state, prefs, scroll.offset);
        let x0 = l.viewport.x + 14;
        let rw = l.content_w - 28;
        match entry.kind {
            HardwareKind::Audio => {
                let r_vol = trailing_rect(Rect::new(x0, y0, rw, ROW_H), 148, NUMBER_INPUT_HEIGHT);
                if let Some(v) = num_audio_vol.scroll_wheel(r_vol, mx, my, delta_y) {
                    state.audio_vol = v.clamp(0, 100);
                    return (
                        true,
                        DetailAction::ExecShell(format!("audio vol {}", state.audio_vol)),
                    );
                }
                let mic_y = y0 + (ROW_H + GAP) + (TOG_H + GAP) + (ROW_H + GAP) + (TOG_H + GAP);
                let r_mic =
                    trailing_rect(Rect::new(x0, mic_y, rw, ROW_H), 148, NUMBER_INPUT_HEIGHT);
                if let Some(v) = num_mic_vol.scroll_wheel(r_mic, mx, my, delta_y) {
                    state.mic_vol = v.clamp(0, 100);
                    return (
                        true,
                        DetailAction::ExecShell(format!("audio mic vol {}", state.mic_vol)),
                    );
                }
            }
            HardwareKind::Display => {
                let r_br = trailing_rect(Rect::new(x0, y0, rw, ROW_H), 148, NUMBER_INPUT_HEIGHT);
                if let Some(b) = num_brightness.scroll_wheel(r_br, mx, my, delta_y) {
                    state.disp_brightness = b.clamp(40, 100);
                    return (
                        true,
                        DetailAction::ExecShell(format!(
                            "display brightness {}",
                            state.disp_brightness
                        )),
                    );
                }
            }
            _ => {}
        }
    }

    (scroll.scroll_wheel(delta_y, 38), DetailAction::None)
}

/// Handles pointer events on the Detail Page.
#[allow(clippy::too_many_arguments)]
pub fn handle_detail_pointer(
    area: Rect,
    ui: &mut UiState,
    entry: &DeviceEntry,
    state: &mut DetailLiveState,
    prefs: &DevicePrefs,
    feedback: &str,
    scroll: &mut ScrollState,
    num_audio_vol: &mut NumberInput,
    num_mic_vol: &mut NumberInput,
    num_brightness: &mut NumberInput,
    sel_disp_res: &mut SelectBox,
    sel_kbd: &mut SelectBox,
    ev: PointerEvent,
) -> DetailPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(
        total_content_height(entry, state, prefs, feedback, l.content_w),
        l.viewport.h,
    );

    let mut out = DetailPointerOut {
        dirty: false,
        over_ibeam: false,
        action: DetailAction::None,
    };

    // 1. Intercept open SelectBox popup FIRST so clicks never fall through
    if entry.kind == HardwareKind::Display && sel_disp_res.open {
        let anchor = display_res_anchor(&l, entry, state, prefs, scroll.offset);
        let (consumed, picked) = sel_disp_res.interact(anchor, DISPLAY_MODES.len(), area, ev);
        if let Some(idx) = picked {
            state.disp_mode_idx = idx.min(DISPLAY_MODES.len() - 1);
            out.dirty = true;
            out.action =
                DetailAction::ExecShell(format!("display mode {}", DISPLAY_MODES[state.disp_mode_idx]));
            return out;
        }
        if consumed {
            out.dirty = true;
            return out;
        }
    }
    if matches!(entry.kind, HardwareKind::Usb | HardwareKind::Input) && sel_kbd.open {
        let anchor = kbd_anchor(&l, entry, state, prefs, scroll.offset);
        let (consumed, picked) = sel_kbd.interact(anchor, KBD_SLUGS.len(), area, ev);
        if let Some(idx) = picked {
            state.kbd_idx = idx.min(KBD_SLUGS.len() - 1);
            out.dirty = true;
            out.action = DetailAction::ExecShell(format!("kbd {}", KBD_SLUGS[state.kbd_idx]));
            return out;
        }
        if consumed {
            out.dirty = true;
            return out;
        }
    }

    // 2. Top Header buttons
    if ui.interact(id::DET_BACK, l.back_btn, ev) {
        out.dirty = true;
        out.action = DetailAction::Close;
        return out;
    }
    if ui.interact(id::DET_REFRESH, l.ref_btn, ev) {
        out.dirty = true;
        out.action = DetailAction::Refresh;
        return out;
    }
    if ui.interact(id::DET_COPY, l.copy_btn, ev) {
        out.dirty = true;
        out.action = DetailAction::CopyEntry;
        return out;
    }

    // 3. Scrollbar
    if scroll.interact_scrollbar(l.sb_track, ev) {
        out.dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        return out;
    }

    // 4. Advanced Hardware Controls
    let mut y = adv_controls_top_y(&l, entry, state, prefs, scroll.offset);
    let x0 = l.viewport.x + 14;
    let rw = l.content_w - 28;

    match entry.kind {
        HardwareKind::Cpu => {
            let btns = action_btn_rects(x0, y, rw, 3);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("smp ping"));
            } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("acpi"));
            } else if ui.interact(id::DET_BTN_3, btns[2], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("thermal"));
            }
        }
        HardwareKind::Power => {
            let seg_r = trailing_rect(Rect::new(x0, y, rw, ROW_H), 312, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_DET_SEG_1_BASE, seg_r, 3, ev) {
                state.power_profile = idx.min(2);
                let mode = match state.power_profile {
                    0 => "saver",
                    2 => "performance",
                    _ => "balanced",
                };
                out.dirty = true;
                out.action = DetailAction::ExecShell(format!("battery {}", mode));
                return out;
            }
            y += ROW_H + GAP;
            let btns = action_btn_rects(x0, y, rw, 2);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("acpi"));
            } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("thermal"));
            }
        }
        HardwareKind::Network => {
            if ui.interact(id::DET_TOG_1, Rect::new(x0, y, rw, TOG_H), ev) {
                state.wifi_enabled = !state.wifi_enabled;
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from(if state.wifi_enabled {
                    "wifi on"
                } else {
                    "wifi off"
                }));
                return out;
            }
            y += TOG_H + GAP;
            let btns = action_btn_rects(x0, y, rw, 2);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("dhcp"));
            } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("ping 10.0.2.2"));
            }
        }
        HardwareKind::Bluetooth => {
            if ui.interact(id::DET_TOG_1, Rect::new(x0, y, rw, TOG_H), ev) {
                state.bt_enabled = !state.bt_enabled;
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from(if state.bt_enabled {
                    "bt on"
                } else {
                    "bt off"
                }));
                return out;
            }
            y += TOG_H + GAP;
            let btns = action_btn_rects(x0, y, rw, 2);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("bt discoverable"));
            } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("bt list"));
            }
        }
        HardwareKind::Audio => {
            let r_vol = trailing_rect(Rect::new(x0, y, rw, ROW_H), 148, NUMBER_INPUT_HEIGHT);
            if num_audio_vol.is_over_field(r_vol, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_audio_vol.interact(ui, id::ID_DET_NUM_1_BASE, r_vol, ev);
            out.dirty |= d;
            if let Some(vol) = v {
                state.audio_vol = vol.clamp(0, 100);
                out.action = DetailAction::ExecShell(format!("audio vol {}", state.audio_vol));
                return out;
            }
            y += ROW_H + GAP;

            if ui.interact(id::DET_TOG_1, Rect::new(x0, y, rw, TOG_H), ev) {
                state.audio_muted = !state.audio_muted;
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from(if state.audio_muted {
                    "audio mute on"
                } else {
                    "audio mute off"
                }));
                return out;
            }
            y += TOG_H + GAP;

            let seg_r = trailing_rect(Rect::new(x0, y, rw, ROW_H), 312, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_DET_SEG_1_BASE, seg_r, 3, ev) {
                state.audio_output = idx.min(2);
                let out_name = match state.audio_output {
                    1 => "speakers",
                    2 => "headphones",
                    _ => "auto",
                };
                out.dirty = true;
                out.action = DetailAction::ExecShell(format!("audio output {}", out_name));
                return out;
            }
            y += ROW_H + GAP;

            if ui.interact(id::DET_TOG_2, Rect::new(x0, y, rw, TOG_H), ev) {
                state.mic_enabled = !state.mic_enabled;
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from(if state.mic_enabled {
                    "audio mic on"
                } else {
                    "audio mic off"
                }));
                return out;
            }
            y += TOG_H + GAP;

            let r_mic = trailing_rect(Rect::new(x0, y, rw, ROW_H), 148, NUMBER_INPUT_HEIGHT);
            if num_mic_vol.is_over_field(r_mic, mx, my) {
                out.over_ibeam = true;
            }
            let (d2, v2) = num_mic_vol.interact(ui, id::ID_DET_NUM_2_BASE, r_mic, ev);
            out.dirty |= d2;
            if let Some(vol) = v2 {
                state.mic_vol = vol.clamp(0, 100);
                out.action = DetailAction::ExecShell(format!("audio mic vol {}", state.mic_vol));
                return out;
            }
            y += ROW_H + GAP;

            let btns = action_btn_rects(x0, y, rw, 1);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("audio chime"));
            }
        }
        HardwareKind::Display => {
            let r_br = trailing_rect(Rect::new(x0, y, rw, ROW_H), 148, NUMBER_INPUT_HEIGHT);
            if num_brightness.is_over_field(r_br, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_brightness.interact(ui, id::ID_DET_NUM_1_BASE, r_br, ev);
            out.dirty |= d;
            if let Some(b) = v {
                state.disp_brightness = b.clamp(40, 100);
                out.action =
                    DetailAction::ExecShell(format!("display brightness {}", state.disp_brightness));
                return out;
            }
            y += ROW_H + GAP;

            if ui.interact(id::DET_TOG_1, Rect::new(x0, y, rw, TOG_H), ev) {
                state.disp_night = !state.disp_night;
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("display night"));
                return out;
            }
            y += TOG_H + GAP;

            let anchor = trailing_rect(Rect::new(x0, y, rw, ROW_H), 210, SELECT_BOX_HEIGHT);
            let (d_sel, picked) = sel_disp_res.interact(anchor, DISPLAY_MODES.len(), area, ev);
            out.dirty |= d_sel;
            if let Some(idx) = picked {
                state.disp_mode_idx = idx.min(DISPLAY_MODES.len() - 1);
                out.action = DetailAction::ExecShell(format!(
                    "display mode {}",
                    DISPLAY_MODES[state.disp_mode_idx]
                ));
                return out;
            }
            y += ROW_H + GAP;

            let btns = action_btn_rects(x0, y, rw, 1);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("display auto"));
            }
        }
        HardwareKind::Camera => {
            let btns = action_btn_rects(x0, y, rw, 2);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::SpawnCamera;
            } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("camera status"));
            }
        }
        HardwareKind::Storage => {
            let btns = action_btn_rects(x0, y, rw, 3);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("sync"));
            } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("lspci"));
            } else if ui.interact(id::DET_BTN_3, btns[2], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("eject"));
            }
        }
        HardwareKind::Usb | HardwareKind::Input => {
            let anchor = trailing_rect(Rect::new(x0, y, rw, ROW_H), 220, SELECT_BOX_HEIGHT);
            let (d_sel, picked) = sel_kbd.interact(anchor, KBD_SLUGS.len(), area, ev);
            out.dirty |= d_sel;
            if let Some(idx) = picked {
                state.kbd_idx = idx.min(KBD_SLUGS.len() - 1);
                out.action = DetailAction::ExecShell(format!("kbd {}", KBD_SLUGS[state.kbd_idx]));
                return out;
            }
            y += ROW_H + GAP;

            let btns = action_btn_rects(x0, y, rw, 1);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("usb"));
            }
        }
        HardwareKind::Driver => {
            let btns = action_btn_rects(x0, y, rw, 3);
            if let Some(drv) = &entry.service_id {
                if ui.interact(id::DET_BTN_1, btns[0], ev) {
                    out.dirty = true;
                    out.action = DetailAction::ExecShell(format!("service start {}", drv));
                } else if ui.interact(id::DET_BTN_2, btns[1], ev) {
                    out.dirty = true;
                    out.action = DetailAction::ExecShell(format!("service stop {}", drv));
                } else if ui.interact(id::DET_BTN_3, btns[2], ev) {
                    out.dirty = true;
                    out.action = DetailAction::ExecShell(format!("service restart {}", drv));
                }
            }
        }
        HardwareKind::Gpu | HardwareKind::Pci => {
            y += 42 + GAP;
            let btns = action_btn_rects(x0, y, rw, 1);
            if ui.interact(id::DET_BTN_1, btns[0], ev) {
                out.dirty = true;
                out.action = DetailAction::ExecShell(String::from("lspci"));
            }
        }
    }

    out
}

fn draw_back_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    label: &str,
) {
    let hov = ui.is_hovered(wid);
    let act = ui.is_active(wid);
    let bg = if act {
        theme.accent.with_alpha(54)
    } else if hov {
        theme.accent.with_alpha(34)
    } else if theme.is_light {
        Color::rgba(0, 0, 0, 10)
    } else {
        Color::rgba(255, 255, 255, 14)
    };
    let rim = if hov || act {
        theme.accent.with_alpha(135)
    } else if theme.is_light {
        theme.border.with_alpha(64)
    } else {
        Color::rgba(255, 255, 255, 22)
    };
    canvas.fill_rounded_rect(rect, 9, bg);
    canvas.stroke_rounded_rect(rect, 9, rim);
    let fg = if hov || act {
        theme.accent
    } else {
        theme.text_primary
    };
    draw_outline_icon(
        canvas,
        IconId::ChevronLeft,
        rect.x + 10,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
    canvas.draw_text_px(
        rect.x + 28,
        rect.y + (rect.h - 14) / 2,
        label,
        fg,
        14,
        (rect.w - 34).max(16),
    );
}

fn badge_colors(theme: &Theme, badge: &str, running: Option<bool>) -> (Color, Color) {
    let up = badge.to_ascii_uppercase();
    if running == Some(true) || up == "ONLINE" || up == "RUNNING" || up == "ACTIVE" || up == "UP" {
        (theme.ok_green.with_alpha(40), theme.ok_green)
    } else if running == Some(false) || up == "STOPPED" || up == "DOWN" || up == "OFF" {
        (theme.warn_amber.with_alpha(40), theme.warn_amber)
    } else {
        (
            theme.accent.with_alpha(38),
            if theme.is_light {
                theme.accent.darken(10)
            } else {
                theme.accent.lighten(24)
            },
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_detail(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    entry: &DeviceEntry,
    state: &DetailLiveState,
    prefs: &DevicePrefs,
    feedback: &str,
    scroll: &mut ScrollState,
    num_audio_vol: &NumberInput,
    num_mic_vol: &NumberInput,
    num_brightness: &NumberInput,
    sel_disp_res: &SelectBox,
    sel_kbd: &SelectBox,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    let total_h = total_content_height(entry, state, prefs, feedback, l.content_w);
    scroll.set_bounds(total_h, l.viewport.h);

    // 1. Top Header Card
    draw_card(canvas, theme, l.hdr, 12);
    let back_lbl = loc.tr("devices.settings.back", "Back");
    draw_back_pill(canvas, theme, ui, id::DET_BACK, l.back_btn, &back_lbl);

    let icon_box = Rect::new(l.back_btn.right() + 14, l.hdr.y + 14, 40, 40);
    canvas.fill_rounded_rect(icon_box, 10, theme.accent.with_alpha(40));
    draw_icon(
        canvas,
        theme,
        entry.icon,
        icon_box.x + 9,
        icon_box.y + 9,
        22,
        255,
    );

    let bw = (Canvas::measure_text_px(&entry.badge, 11) + 16).clamp(50, 90);
    let badge_r = Rect::new(l.ref_btn.x - bw - 12, l.hdr.y + 23, bw, 22);
    let (bbg, bfg) = badge_colors(theme, &entry.badge, entry.running);
    canvas.fill_rounded_rect(badge_r, 7, bbg);
    canvas.draw_text_centered(badge_r, &entry.badge, bfg, 1);

    let tx = icon_box.right() + 12;
    let tw = (badge_r.x - tx - 10).max(80);
    canvas.draw_text_px(tx, l.hdr.y + 15, &entry.title, theme.text_primary, 15, tw);
    canvas.draw_text_px(tx, l.hdr.y + 37, &entry.subtitle, theme.text_muted, 12, tw);

    let ref_lbl = loc.tr("common.refresh", "Refresh");
    let copy_lbl = loc.tr("devices.det.copy", "Copy");
    draw_button(
        canvas,
        theme,
        ui,
        id::DET_REFRESH,
        l.ref_btn,
        &ref_lbl,
        ButtonVariant::Standard,
        1,
    );
    draw_button(
        canvas,
        theme,
        ui,
        id::DET_COPY,
        l.copy_btn,
        &copy_lbl,
        ButtonVariant::Standard,
        1,
    );

    // 2. Scrollable Content Viewport
    let sy = scroll.offset;
    let mut disp_res_anchor_drawn = Rect::default();
    let mut kbd_anchor_drawn = Rect::default();

    canvas.set_clip(Some(l.viewport));

    // Card A: Technical Specifications
    let specs_h = specs_card_height(entry, state, prefs, l.content_w);
    let specs_card = Rect::new(l.viewport.x, l.viewport.y - sy, l.content_w, specs_h);
    draw_card(canvas, theme, specs_card, 12);
    let specs_title = loc.tr("devices.det.specs_title", "Hardware Specifications");
    let specs_sub = loc.tr(
        "devices.det.specs_sub",
        "Parsed kernel telemetry, bus identifiers, and live device properties.",
    );
    draw_section_header(
        canvas,
        theme,
        Rect::new(specs_card.x + 14, specs_card.y + 8, specs_card.w - 28, 40),
        &specs_title,
        Some(&specs_sub),
    );
    draw_divider(
        canvas,
        theme,
        specs_card.x + 14,
        specs_card.y + 52,
        specs_card.w - 28,
    );

    let mut py = specs_card.y + 60;
    let inner_x = specs_card.x + 14;
    let inner_w = specs_card.w - 28;
    let two_col = l.content_w >= 540;

    if entry.props.is_empty() {
        let none_lbl = loc.tr("devices.det.no_props", "No structured properties reported");
        canvas.draw_text_px(inner_x + 4, py + 6, &none_lbl, theme.text_muted, 12, inner_w - 8);
        py += 32;
    } else if two_col {
        let col_gap = 10;
        let col_w = (inner_w - col_gap) / 2;
        for pair in entry.props.chunks(2) {
            for (ci, (k, v)) in pair.iter().enumerate() {
                let cell = Rect::new(inner_x + (ci as i32) * (col_w + col_gap), py, col_w, 28);
                canvas.fill_rounded_rect(
                    cell,
                    6,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 7)
                    } else {
                        Color::rgba(255, 255, 255, 10)
                    },
                );
                let kw = (col_w * 36 / 100).clamp(72, 118);
                canvas.draw_text_px(cell.x + 8, cell.y + 7, k, theme.text_muted, 11, kw - 6);
                canvas.draw_text_px(
                    cell.x + kw + 4,
                    cell.y + 7,
                    v,
                    theme.text_primary,
                    12,
                    (cell.w - kw - 12).max(40),
                );
            }
            py += 32;
        }
    } else {
        for (idx, (k, v)) in entry.props.iter().enumerate() {
            let cell = Rect::new(inner_x, py, inner_w, 28);
            if idx % 2 == 0 {
                canvas.fill_rounded_rect(
                    cell,
                    6,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 7)
                    } else {
                        Color::rgba(255, 255, 255, 10)
                    },
                );
            }
            let kw = (inner_w * 34 / 100).clamp(72, 130);
            canvas.draw_text_px(cell.x + 8, cell.y + 7, k, theme.text_muted, 11, kw - 6);
            canvas.draw_text_px(
                cell.x + kw + 4,
                cell.y + 7,
                v,
                theme.text_primary,
                12,
                (cell.w - kw - 12).max(40),
            );
            py += 32;
        }
    }

    if !state.extra_lines.is_empty() {
        py += 6;
        let extra_hdr = loc.tr("devices.det.live_telemetry", "Live Kernel Telemetry");
        canvas.draw_text_px(inner_x, py, &extra_hdr, theme.accent, 12, inner_w);
        py += 20;
        for line in state.extra_lines.iter().take(6) {
            canvas.draw_text_px(inner_x + 4, py, line, theme.text_primary, 11, inner_w - 8);
            py += 20;
        }
    }

    if prefs.show_raw_line {
        let raw_r = Rect::new(inner_x, py + 6, inner_w, 38);
        canvas.fill_rounded_rect(
            raw_r,
            8,
            if theme.is_light {
                Color::rgba(0, 0, 0, 9)
            } else {
                theme.bg.with_alpha(150)
            },
        );
        let raw_lbl = loc.tr("devices.insp.raw", "Raw Telemetry");
        canvas.draw_text_px(raw_r.x + 8, raw_r.y + 4, &raw_lbl, theme.text_muted, 10, raw_r.w - 16);
        canvas.draw_text_px(
            raw_r.x + 8,
            raw_r.y + 19,
            &entry.raw,
            theme.text_primary,
            11,
            raw_r.w - 16,
        );
    }

    // Card B: Advanced Hardware Settings & Controls
    let adv_h = adv_card_height(entry.kind);
    let adv_card = Rect::new(l.viewport.x, specs_card.bottom() + 12, l.content_w, adv_h);
    draw_card(canvas, theme, adv_card, 12);
    let adv_title = loc.tr("devices.det.adv_title", "Advanced Settings & Controls");
    let adv_sub = match entry.kind {
        HardwareKind::Cpu => loc.tr("devices.det.sub_cpu", "Run SMP core ping, ACPI and thermal diagnostics."),
        HardwareKind::Power => loc.tr("devices.det.sub_power", "Switch ACPI power performance profile and inspect sensors."),
        HardwareKind::Network => loc.tr("devices.det.sub_net", "Control Wi-Fi radio, renew DHCP lease, and test gateway reachability."),
        HardwareKind::Bluetooth => loc.tr("devices.det.sub_bt", "Toggle Bluetooth HCI radio, visibility, and scan devices."),
        HardwareKind::Audio => loc.tr("devices.det.sub_audio", "Adjust master/microphone volume, output route, and audio chime."),
        HardwareKind::Display => loc.tr("devices.det.sub_display", "Configure panel brightness (40-100%), Night Light, and resolution."),
        HardwareKind::Camera => loc.tr("devices.det.sub_camera", "Launch Camera Studio or query live UVC capture state."),
        HardwareKind::Storage => loc.tr("devices.det.sub_storage", "Flush VFS disk caches, refresh PCI storage bus, or eject media."),
        HardwareKind::Usb | HardwareKind::Input => loc.tr("devices.det.sub_usb", "Switch active keyboard layout or rescan the xHCI USB bus."),
        HardwareKind::Driver => loc.tr("devices.det.sub_driver", "Start, Stop, or Restart this isolated Ring 3 .artdrv driver."),
        HardwareKind::Gpu | HardwareKind::Pci => loc.tr("devices.det.sub_ro", "Hardware registers are managed directly by the Artan kernel."),
    };
    draw_section_header(
        canvas,
        theme,
        Rect::new(adv_card.x + 14, adv_card.y + 8, adv_card.w - 28, 40),
        &adv_title,
        Some(&adv_sub),
    );
    draw_divider(
        canvas,
        theme,
        adv_card.x + 14,
        adv_card.y + 52,
        adv_card.w - 28,
    );

    let mut cy = adv_card.y + 56;
    let cx = adv_card.x + 14;
    let cw = adv_card.w - 28;

    match entry.kind {
        HardwareKind::Cpu => {
            let btns = action_btn_rects(cx, cy, cw, 3);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.smp_ping", "SMP Ping"),
                ButtonVariant::Primary,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.det.btn_acpi", "ACPI Status"),
                ButtonVariant::Standard,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_3,
                btns[2],
                &loc.tr("devices.det.btn_thermal", "Thermal Info"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Power => {
            let row = Rect::new(cx, cy, cw, ROW_H);
            let lbl = loc.tr("devices.det.power_profile", "Power Profile");
            let p0 = loc.tr("devices.det.prof_saver", "Power Saver");
            let p1 = loc.tr("devices.act.balanced", "Balanced");
            let p2 = loc.tr("devices.act.perf", "Performance");
            draw_option_row(canvas, theme, ui, 0, row, &lbl, "", None, 320, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_DET_SEG_1_BASE,
                trailing_rect(row, 312, 32),
                &[p0.as_str(), p1.as_str(), p2.as_str()],
                Some(state.power_profile.min(2)),
            );
            cy += ROW_H + GAP;
            let btns = action_btn_rects(cx, cy, cw, 2);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.det.btn_acpi", "ACPI Status"),
                ButtonVariant::Standard,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.det.btn_thermal", "Thermal Info"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Network => {
            draw_toggle(
                canvas,
                theme,
                ui,
                id::DET_TOG_1,
                Rect::new(cx, cy, cw, TOG_H),
                &loc.tr("devices.det.wifi_radio", "Wi-Fi Wireless Radio"),
                state.wifi_enabled,
            );
            cy += TOG_H + GAP;
            let btns = action_btn_rects(cx, cy, cw, 2);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.dhcp", "Renew DHCP"),
                ButtonVariant::Primary,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.act.ping_gw", "Ping Gateway"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Bluetooth => {
            draw_toggle(
                canvas,
                theme,
                ui,
                id::DET_TOG_1,
                Rect::new(cx, cy, cw, TOG_H),
                &loc.tr("devices.det.bt_radio", "Bluetooth HCI Controller"),
                state.bt_enabled,
            );
            cy += TOG_H + GAP;
            let btns = action_btn_rects(cx, cy, cw, 2);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.det.bt_discover", "Make Discoverable"),
                ButtonVariant::Primary,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.det.bt_list", "List Paired Devices"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Audio => {
            let r1 = Rect::new(cx, cy, cw, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r1,
                &loc.tr("devices.det.audio_vol", "Master Output Volume"),
                "",
                None,
                156,
                false,
            );
            num_audio_vol.draw(
                canvas,
                theme,
                ui,
                id::ID_DET_NUM_1_BASE,
                trailing_rect(r1, 148, NUMBER_INPUT_HEIGHT),
            );
            cy += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::DET_TOG_1,
                Rect::new(cx, cy, cw, TOG_H),
                &loc.tr("devices.det.audio_mute", "Mute Master Output"),
                state.audio_muted,
            );
            cy += TOG_H + GAP;

            let r3 = Rect::new(cx, cy, cw, ROW_H);
            let o0 = loc.tr("devices.det.out_auto", "Auto");
            let o1 = loc.tr("devices.det.out_speakers", "Speakers");
            let o2 = loc.tr("devices.det.out_headphones", "Headphones");
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r3,
                &loc.tr("devices.det.audio_output", "Audio Output Route"),
                "",
                None,
                320,
                false,
            );
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_DET_SEG_1_BASE,
                trailing_rect(r3, 312, 32),
                &[o0.as_str(), o1.as_str(), o2.as_str()],
                Some(state.audio_output.min(2)),
            );
            cy += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::DET_TOG_2,
                Rect::new(cx, cy, cw, TOG_H),
                &loc.tr("devices.det.mic_enable", "Microphone Capture"),
                state.mic_enabled,
            );
            cy += TOG_H + GAP;

            let r5 = Rect::new(cx, cy, cw, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r5,
                &loc.tr("devices.det.mic_vol", "Microphone Input Gain"),
                "",
                None,
                156,
                false,
            );
            num_mic_vol.draw(
                canvas,
                theme,
                ui,
                id::ID_DET_NUM_2_BASE,
                trailing_rect(r5, 148, NUMBER_INPUT_HEIGHT),
            );
            cy += ROW_H + GAP;

            let btns = action_btn_rects(cx, cy, cw, 1);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.chime", "Audio Chime"),
                ButtonVariant::Primary,
                1,
            );
        }
        HardwareKind::Display => {
            let r1 = Rect::new(cx, cy, cw, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r1,
                &loc.tr("devices.det.brightness", "Display Brightness (40-100%)"),
                "",
                None,
                156,
                false,
            );
            num_brightness.draw(
                canvas,
                theme,
                ui,
                id::ID_DET_NUM_1_BASE,
                trailing_rect(r1, 148, NUMBER_INPUT_HEIGHT),
            );
            cy += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::DET_TOG_1,
                Rect::new(cx, cy, cw, TOG_H),
                &loc.tr("devices.act.night_light", "Night Light"),
                state.disp_night,
            );
            cy += TOG_H + GAP;

            let r3 = Rect::new(cx, cy, cw, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r3,
                &loc.tr("devices.det.resolution", "Display Resolution"),
                "",
                None,
                218,
                false,
            );
            let anchor = trailing_rect(r3, 210, SELECT_BOX_HEIGHT);
            disp_res_anchor_drawn = anchor;
            let cur_lbl = DISPLAY_MODES
                .get(state.disp_mode_idx)
                .copied()
                .unwrap_or("1600x900");
            let hov = anchor.contains(ui.mouse_x, ui.mouse_y) && !sel_disp_res.open;
            sel_disp_res.draw_header(canvas, theme, anchor, cur_lbl, hov);
            cy += ROW_H + GAP;

            let btns = action_btn_rects(cx, cy, cw, 1);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.auto_disp", "Auto Detect"),
                ButtonVariant::Primary,
                1,
            );
        }
        HardwareKind::Camera => {
            let btns = action_btn_rects(cx, cy, cw, 2);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.det.open_camera", "Open Camera App"),
                ButtonVariant::Primary,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.det.cam_probe", "Probe Camera"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Storage => {
            let btns = action_btn_rects(cx, cy, cw, 3);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.sync", "Flush Disks"),
                ButtonVariant::Primary,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.act.lspci", "Refresh PCI"),
                ButtonVariant::Standard,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_3,
                btns[2],
                &loc.tr("devices.det.eject", "Eject Media"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Usb | HardwareKind::Input => {
            let r1 = Rect::new(cx, cy, cw, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r1,
                &loc.tr("devices.det.kbd_layout", "Keyboard Layout"),
                "",
                None,
                228,
                false,
            );
            let anchor = trailing_rect(r1, 220, SELECT_BOX_HEIGHT);
            kbd_anchor_drawn = anchor;
            let kitems = kbd_items(loc);
            let cur_lbl = kitems
                .get(state.kbd_idx)
                .map(|s| s.as_str())
                .unwrap_or("Turkish Q (trq)");
            let hov = anchor.contains(ui.mouse_x, ui.mouse_y) && !sel_kbd.open;
            sel_kbd.draw_header(canvas, theme, anchor, cur_lbl, hov);
            cy += ROW_H + GAP;

            let btns = action_btn_rects(cx, cy, cw, 1);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.usb", "List USB"),
                ButtonVariant::Primary,
                1,
            );
        }
        HardwareKind::Driver => {
            let btns = action_btn_rects(cx, cy, cw, 3);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.drv.start", "Start Driver"),
                ButtonVariant::Primary,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_2,
                btns[1],
                &loc.tr("devices.drv.stop", "Stop Driver"),
                ButtonVariant::Danger,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_3,
                btns[2],
                &loc.tr("devices.drv.restart", "Restart Driver"),
                ButtonVariant::Standard,
                1,
            );
        }
        HardwareKind::Gpu | HardwareKind::Pci => {
            let info_r = Rect::new(cx, cy, cw, 38);
            canvas.fill_rounded_rect(
                info_r,
                8,
                theme.accent.with_alpha(if theme.is_light { 20 } else { 28 }),
            );
            let ro_msg = loc.tr(
                "devices.det.ro_notice",
                "This device exposes read-only kernel telemetry. No runtime configuration controls are required.",
            );
            canvas.draw_text_px(
                info_r.x + 12,
                info_r.y + 12,
                &ro_msg,
                theme.text_primary,
                12,
                info_r.w - 24,
            );
            cy += 42 + GAP;
            let btns = action_btn_rects(cx, cy, cw, 1);
            draw_button(
                canvas,
                theme,
                ui,
                id::DET_BTN_1,
                btns[0],
                &loc.tr("devices.act.lspci", "Refresh PCI"),
                ButtonVariant::Standard,
                1,
            );
        }
    }

    // Optional live command feedback banner
    if !feedback.is_empty() {
        let fb_r = Rect::new(l.viewport.x, adv_card.bottom() + 10, l.content_w, 38);
        canvas.fill_rounded_rect(
            fb_r,
            10,
            theme.ok_green.with_alpha(if theme.is_light { 26 } else { 32 }),
        );
        canvas.stroke_rounded_rect(fb_r, 10, theme.ok_green.with_alpha(96));
        canvas.draw_text_px(
            fb_r.x + 12,
            fb_r.y + 12,
            feedback,
            theme.text_primary,
            12,
            fb_r.w - 24,
        );
    }

    canvas.set_clip(None);
    scroll.draw_scrollbar(canvas, theme, l.sb_track);

    // 3. Floating SelectBox popups drawn unclipped above everything!
    if entry.kind == HardwareKind::Display && sel_disp_res.open {
        let items = display_mode_items();
        sel_disp_res.draw_popup(canvas, theme, disp_res_anchor_drawn, &items, area);
    } else if matches!(entry.kind, HardwareKind::Usb | HardwareKind::Input) && sel_kbd.open {
        let items = kbd_items(loc);
        sel_kbd.draw_popup(canvas, theme, kbd_anchor_drawn, &items, area);
    }
}
