use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{
    audio_get_endpoints, audio_mic_stop, capture_status, capture_stop_recording, win_flags,
    CaptureStatusDesc,
};
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, PointerEvent, Theme, UiState, ViewTree,
    WindowConfig,
};

use crate::layouts::capture_layout::CaptureLayout;
use crate::models::capture_model::*;

pub(crate) struct CaptureBar {
    pub(crate) ui: UiState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) settings: AppSettings,
    pub(crate) prefs: CapturePrefs,
    pub(crate) mode: CaptureMode,
    pub(crate) use_region: bool,
    pub(crate) voice_recording: bool,
    pub(crate) voice_start_ms: u64,
    pub(crate) mic_peak: u8,
    pub(crate) status: CaptureStatusDesc,
    pub(crate) last_sig: (u32, u32, u32, u32, u32),
    pub(crate) close_after_save: bool,
    pub(crate) pending_close_at_ms: Option<u64>,
    pub(crate) pulse_tick: u32,
    pub(crate) prefs_poll_tick: u32,
    pub(crate) tree: ViewTree,
}

impl CaptureBar {
    fn new(args: &str) -> Self {
        let settings = AppSettings::load("artan.capture");
        let loc = LocaleCatalog::for_current_app("artan.capture");
        let prefs = CapturePrefs::load(&settings);
        prefs.sync_to_kernel();

        let arg = args.trim();
        let status = capture_status().unwrap_or_default();
        let mode = if arg == "--voice" || arg == "--mic" {
            CaptureMode::Voice
        } else if arg == "--video" || status.recording != 0 {
            CaptureMode::Video
        } else {
            CaptureMode::Photo
        };
        let use_region = arg == "--region";

        Self {
            ui: UiState::new(),
            loc,
            settings,
            prefs,
            mode,
            use_region,
            voice_recording: false,
            voice_start_ms: 0,
            mic_peak: 0,
            status,
            last_sig: (0, 0, 0, 0, 0),
            close_after_save: false,
            pending_close_at_ms: None,
            pulse_tick: 0,
            prefs_poll_tick: 0,
            tree: ViewTree::new(),
        }
    }

    pub(crate) fn rebuild_layout(&mut self) {
        CaptureLayout::build(&mut self.tree, self.mode);
    }
}

impl AppHandler for CaptureBar {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        let title = self.loc.tr("capture.title", "Screen Capture");
        win.setTitle(&title);
        self.prefs.sync_to_kernel();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc = LocaleCatalog::for_current_app("artan.capture");
        let title = self.loc.tr("capture.title", "Screen Capture");
        win.setTitle(&title);
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        match ch {
            '\x1b' => {
                if self.voice_recording {
                    self.voice_recording = false;
                    let _ = audio_mic_stop();
                }
                if self.status.recording != 0 {
                    let _ = capture_stop_recording();
                }
                win.requestClose();
                true
            }
            '\n' | '\r' => {
                self.trigger_primary(win);
                true
            }
            '1' if !self.is_any_recording() => {
                self.mode = CaptureMode::Photo;
                true
            }
            '2' if !self.is_any_recording() => {
                self.mode = CaptureMode::Video;
                true
            }
            '3' if !self.is_any_recording() => {
                self.mode = CaptureMode::Voice;
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, win: &mut ArtanWindow, now_ms: u64) -> bool {
        if let Some(close_at) = self.pending_close_at_ms {
            if now_ms >= close_at {
                self.pending_close_at_ms = None;
                win.requestClose();
                return true;
            }
        }
        let mut dirty = false;
        if let Some(st) = capture_status() {
            let was_rec = self.status.recording != 0;
            let was_sel = self.status.selecting_region != 0;
            self.status = st;
            let sig = Self::sig(&st);
            if sig != self.last_sig {
                self.last_sig = sig;
                dirty = true;
            }
            if self.prefs.hide_bar_on_record && st.recording != 0 && !self.voice_recording {
                win.requestClose();
                return true;
            }
            if self.close_after_save
                && ((was_rec && st.recording == 0)
                    || (was_sel && st.selecting_region == 0 && st.recording == 0))
            {
                win.requestClose();
                return true;
            }
        }
        if self.is_any_recording() {
            if let Some(ep) = audio_get_endpoints() {
                if ep.mic_peak != self.mic_peak {
                    self.mic_peak = ep.mic_peak;
                    dirty = true;
                }
            }
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            if self.pulse_tick % 3 == 0 {
                dirty = true;
            }
        } else {
            self.prefs_poll_tick = self.prefs_poll_tick.wrapping_add(1);
            if self.prefs_poll_tick % 20 == 0 && self.reload_prefs() {
                dirty = true;
            }
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.rebuild_layout();
        self.render_main(canvas, theme);
    }

    fn onSaveState(&mut self) {
        self.save_prefs();
    }
}

pub fn run(args: &str) -> i32 {
    if args.trim() == "--settings" {
        return crate::views::settings_window::run_settings();
    }
    let flags = win_flags::BORDERLESS
        | win_flags::ALWAYS_ON_TOP
        | win_flags::TOP_CENTER
        | win_flags::NO_RESIZE
        | win_flags::SKIP_TASKBAR;
    ArtanApp::run_with_flags(
        WindowConfig {
            app_id: "artan.capture",
            title: "Screen Capture",
            width: BAR_W as u32,
            height: BAR_H as u32,
            min_width: BAR_W as u32,
            min_height: BAR_H as u32,
        },
        flags,
        CaptureBar::new(args),
    )
}
