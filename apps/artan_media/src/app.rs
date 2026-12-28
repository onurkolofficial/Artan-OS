use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{audio_play_state, exec_shell};
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState, DragRegionState,
    ListView, ModalDialog, ModalResult, PointerEvent, TextInput, Theme, UiState, ViewTree,
    WidgetEvent, WindowConfig,
};

use crate::layouts::media_layout::MediaLayout;
use crate::models::media_model::*;

pub(crate) struct MediaApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) filter: TextInput,
    pub(crate) list: ListView,
    pub(crate) tracks: Vec<TrackItem>,
    pub(crate) visible_indices: Vec<usize>,
    pub(crate) selected: usize,
    pub(crate) volume: u8,
    pub(crate) muted: bool,
    pub(crate) repeat: bool,
    pub(crate) shuffle: bool,
    pub(crate) playing: bool,
    pub(crate) paused: bool,
    pub(crate) elapsed_ms_frozen: u64,
    pub(crate) status: String,
    pub(crate) eq_phase: u32,
    pub(crate) eq_active_ticks: u32,
    pub(crate) play_start_ms: u64,
    pub(crate) play_dur_ms: u64,
    pub(crate) last_vol_apply_ms: u64,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) init_arg: String,
    pub(crate) tree: ViewTree,
}

impl MediaApp {
    fn new(arg: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.media");
        let mut filter = TextInput::new(&loc.tr("media.filter", "Filter tracks by title or codec..."))
            .with_max_len(48);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            filter,
            list: ListView::new().with_empty_text("No audio tracks found — click Open or drop a file"),
            tracks: Vec::new(),
            visible_indices: Vec::new(),
            selected: 0,
            volume: 80,
            muted: false,
            repeat: false,
            shuffle: false,
            playing: false,
            paused: false,
            elapsed_ms_frozen: 0,
            status: String::new(),
            eq_phase: 0,
            eq_active_ticks: 0,
            play_start_ms: 0,
            play_dur_ms: 0,
            last_vol_apply_ms: 0,
            win_w: 780,
            win_h: 560,
            init_arg: String::from(arg.trim()),
            tree: ViewTree::new(),
        }
    }


    pub(crate) fn rebuild_layout(&mut self) {
        MediaLayout::build(&mut self.tree, self.win_w, self.win_h);
    }
}

impl AppHandler for MediaApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        self.sync_audio_state();
        let arg = self.init_arg.clone();
        self.load_playlist(&arg);
        if !arg.is_empty() && !self.tracks.is_empty() {
            self.play_selected();
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.filter.placeholder = self.loc.tr("media.filter", "Filter tracks by title or codec...");
        win.setTitle(&self.loc.tr("media.title", "Media Player"));
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if accepted && tag == TAG_OPEN && !value.trim().is_empty() {
            self.load_playlist(value);
            if !self.tracks.is_empty() {
                self.play_selected();
            }
            return true;
        }
        false
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let lr = self.list_rect();
        self.list.on_scroll(lr, delta_y)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.load_playlist(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }
        if self.filter.focused {
            let fr = self.filter_rect();
            match self.filter.handle_key_ex(Some(fr), ch) {
                WidgetEvent::TextChanged => {
                    self.sync_list();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        match ch {
            ' ' => {
                self.toggle_play_pause();
                true
            }
            libartan_ui::keys::LEFT => {
                self.step_track(-1);
                true
            }
            libartan_ui::keys::RIGHT => {
                self.step_track(1);
                true
            }
            'm' | 'M' => {
                self.muted = !self.muted;
                let _ = exec_shell(if self.muted { "audio mute on" } else { "audio mute off" });
                true
            }
            _ => false,
        }
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.load_playlist(first);
            self.play_selected();
            return true;
        }
        false
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if self.playing && self.play_dur_ms > 0 {
            if self.paused {
                return false;
            }
            let (hw_active, hw_paused, _) = audio_play_state();
            if hw_paused {
                return false;
            }
            let elapsed = now_ms.saturating_sub(self.play_start_ms);
            if elapsed < self.play_dur_ms || hw_active {
                self.eq_active_ticks = 1;
                self.eq_phase = self.eq_phase.wrapping_add(1);
                return true;
            }
            self.eq_active_ticks = 0;
            self.play_dur_ms = 0;
            self.playing = false;
            if self.repeat && !self.tracks.is_empty() {
                self.play_selected();
            } else if self.tracks.len() > 1 {
                self.step_track(1);
                self.play_selected();
            }
            return true;
        }
        if self.eq_active_ticks > 0 {
            self.eq_active_ticks -= 1;
            self.eq_phase = self.eq_phase.wrapping_add(1);
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.media");
    let title = loc.tr("media.title", "Media Player");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.media",
            title: &title,
            width: 780,
            height: 560,
            min_width: 620,
            min_height: 420,
        },
        MediaApp::new(args),
    )
}
