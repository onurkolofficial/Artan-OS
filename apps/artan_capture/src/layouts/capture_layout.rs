use libartan_ui::{Rect, ViewTree};

use crate::app::CaptureBar;
use crate::id;
use crate::models::capture_model::CaptureMode;

pub struct CaptureLayout;

impl CaptureLayout {
    pub fn build(tree: &mut ViewTree, mode: CaptureMode) {
        tree.beginLayout();
        tree.register(id::MODE_PHOTO, Rect::new(13, 11, 36, 32)).focusable();
        tree.register(id::MODE_VIDEO, Rect::new(51, 11, 36, 32)).focusable();
        tree.register(id::MODE_VOICE, Rect::new(89, 11, 36, 32)).focusable();
        tree.register(id::AREA_FULL, Rect::new(143, 9, 104, 36)).focusable();
        tree.register(id::AREA_REGION, Rect::new(253, 9, 104, 36)).focusable();
        tree.register(id::BTN_MIC, Rect::new(372, 9, 36, 36)).focusable();
        tree.register(id::BTN_FPS, Rect::new(413, 9, 50, 36)).focusable();
        let act_r = match mode {
            CaptureMode::Video => Rect::new(469, 9, 98, 36),
            _ => Rect::new(372, 9, 195, 36),
        };
        tree.register(id::BTN_ACTION, act_r).focusable();
        tree.register(id::BTN_SETTINGS, Rect::new(581, 12, 30, 30))
            .focusable();
        tree.register(id::BTN_CLOSE, Rect::new(619, 12, 30, 30))
            .focusable();
    }
}

impl CaptureBar {
    pub(crate) fn rect_photo() -> Rect {
        Rect::new(13, 11, 36, 32)
    }
    pub(crate) fn rect_video() -> Rect {
        Rect::new(51, 11, 36, 32)
    }
    pub(crate) fn rect_voice() -> Rect {
        Rect::new(89, 11, 36, 32)
    }
    pub(crate) fn rect_full() -> Rect {
        Rect::new(143, 9, 104, 36)
    }
    pub(crate) fn rect_region() -> Rect {
        Rect::new(253, 9, 104, 36)
    }
    pub(crate) fn rect_mic() -> Rect {
        Rect::new(372, 9, 36, 36)
    }
    pub(crate) fn rect_fps() -> Rect {
        Rect::new(413, 9, 50, 36)
    }
    pub(crate) fn rect_action(&self) -> Rect {
        if self.status.recording != 0 || self.voice_recording || self.mode != CaptureMode::Photo {
            Rect::new(469, 9, 98, 36)
        } else {
            Rect::new(372, 9, 195, 36)
        }
    }
    pub(crate) fn rect_settings() -> Rect {
        Rect::new(581, 12, 30, 30)
    }
    pub(crate) fn rect_close() -> Rect {
        Rect::new(619, 12, 30, 30)
    }
}
