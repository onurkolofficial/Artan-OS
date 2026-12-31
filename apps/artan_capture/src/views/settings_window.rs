//! # Screen Capture Dedicated Settings Window (`capture.artapp --settings`)
//!
//! Standard Artan OS 2-column frosted Settings CSD window providing:
//! - Output File Formats & Quality (`PNG`/`JPEG`/`BMP`, `AVI`/`MJPEG`, `WAV`, Quality %, FPS, Width)
//! - Custom Save Directories (editable `TextInput` + native folder chooser via `saveFileDialog`
//!   + quick preset chips + `Open` in File Manager)
//! - Behavior & Keyboard Shortcuts.

use alloc::format;
use alloc::string::String;

use libartan::cursor_kind;
use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_option_row, draw_outline_icon,
    draw_section_header, draw_segmented_control, draw_sidebar_item_styled,
    draw_sidebar_panel_styled, draw_sidebar_section_styled, draw_toggle, keys, AppHandler,
    ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color, CsdState, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, TextInput, Theme, UiState,
    WidgetId, WindowConfig, CSD_HEADER_H, NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::data::capture_service;
use crate::id;
use crate::models::capture_model::{CapturePrefs, CaptureSettingsCat, FPS_CHOICES, VIDEO_WIDTH_CHOICES};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;
const PATH_CARD_H: i32 = 104;

const TAG_BROWSE_IMG: u32 = 101;
const TAG_BROWSE_VID: u32 = 102;
const TAG_BROWSE_AUD: u32 = 103;

struct LayoutRects {
    sidebar: Rect,
    close_rect: Rect,
    cat_formats: Rect,
    cat_paths: Rect,
    cat_behavior: Rect,
    content_card: Rect,
    hdr_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> LayoutRects {
    let sb_w = (area.w / 3).clamp(160, 208);
    let sidebar = Rect::new(area.x, area.y, sb_w, area.h);
    let item_x = sidebar.x + 10;
    let item_w = (sidebar.w - 20).max(60);
    let close_rect = Rect::new(item_x, sidebar.y + 10, item_w, 32);
    let cat_formats = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_paths = Rect::new(item_x, cat_formats.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_behavior = Rect::new(item_x, cat_paths.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

    let cx = sidebar.right() + 12;
    let content_card = Rect::new(cx, area.y, (area.right() - cx).max(200), area.h);
    let reset_w = 128.min((content_card.w / 3).max(94));
    let reset_rect = Rect::new(
        content_card.right() - reset_w - 14,
        content_card.y + 14,
        reset_w,
        30,
    );
    let hdr_rect = Rect::new(
        content_card.x + 16,
        content_card.y + 10,
        (reset_rect.x - content_card.x - 24).max(60),
        42,
    );
    let viewport = Rect::new(
        content_card.x + 1,
        content_card.y + CARD_HDR_H + 1,
        (content_card.w - 2).max(80),
        (content_card.h - CARD_HDR_H - 2).max(40),
    );
    let sb_track = Rect::new(
        viewport.right() - 9,
        viewport.y + 6,
        6,
        (viewport.h - 12).max(16),
    );
    let content_w = (viewport.w - 30).max(180);

    LayoutRects {
        sidebar,
        close_rect,
        cat_formats,
        cat_paths,
        cat_behavior,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: CaptureSettingsCat) -> i32 {
    match cat {
        CaptureSettingsCat::Formats => 10 + (ROW_H + GAP) * 6 + 14,
        CaptureSettingsCat::Paths => 10 + (PATH_CARD_H + 10) * 3 + 12,
        CaptureSettingsCat::Behavior => 10 + (TOG_H + GAP) * 3 + (4 * 30 + 14) + GAP + 38 + 14,
    }
}

fn trailing_rect(row: Rect, w: i32, h: i32) -> Rect {
    let actual_w = w.min((row.w * 58 / 100).max(112));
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

fn draw_sidebar_close_pill(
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
        rect.x + 30,
        rect.y + (rect.h - 14) / 2,
        label,
        fg,
        14,
        (rect.w - 38).max(16),
    );
}

fn parent_dir_from_dialog(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches('/');
    if !trimmed.starts_with('/') {
        return None;
    }
    if let Some((parent, _leaf)) = trimmed.rsplit_once('/') {
        if parent.is_empty() {
            return Some(String::from("/"));
        }
        return Some(String::from(parent));
    }
    Some(String::from(trimmed))
}

struct PathCardRects {
    card: Rect,
    input: Rect,
    browse: Rect,
    open: Rect,
    presets: [Rect; 4],
}

fn path_card_layout(card: Rect) -> PathCardRects {
    let open_w = 56;
    let browse_w = 72;
    let input_y = card.y + 32;
    let open = Rect::new(card.right() - open_w - 10, input_y, open_w, 30);
    let browse = Rect::new(open.x - browse_w - 6, input_y, browse_w, 30);
    let input = Rect::new(card.x + 10, input_y, (browse.x - card.x - 16).max(80), 30);

    let py = card.y + 70;
    let gap = 6;
    let pw = ((card.w - 20 - gap * 3) / 4).max(46);
    let mut presets = [Rect::default(); 4];
    for i in 0..4 {
        presets[i] = Rect::new(card.x + 10 + (i as i32) * (pw + gap), py, pw, 24);
    }

    PathCardRects {
        card,
        input,
        browse,
        open,
        presets,
    }
}

pub struct CaptureSettingsWindow {
    ui: UiState,
    csd: CsdState,
    loc: LocaleCatalog,
    settings_store: AppSettings,
    prefs: CapturePrefs,
    cat: CaptureSettingsCat,
    scroll: ScrollState,
    num_quality: NumberInput,
    in_img_dir: TextInput,
    in_vid_dir: TextInput,
    in_aud_dir: TextInput,
    width: i32,
    height: i32,
}

impl CaptureSettingsWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.capture");
        let settings_store = AppSettings::load("artan.capture");
        let prefs = CapturePrefs::load(&settings_store);
        prefs.sync_to_kernel();

        let num_quality = NumberInput::new(prefs.jpeg_quality, 50, 98)
            .with_step(4)
            .with_suffix("%");
        let img_val = capture_service::resolve_dir(&prefs.image_dir, &capture_service::default_image_dir());
        let vid_val = capture_service::resolve_dir(&prefs.video_dir, &capture_service::default_video_dir());
        let aud_val = capture_service::resolve_dir(&prefs.audio_dir, &capture_service::default_audio_dir());

        let in_img_dir = TextInput::new("/Artan/Users/.../Pictures")
            .with_max_len(180)
            .with_value(&img_val);
        let in_vid_dir = TextInput::new("/Artan/Users/.../Videos")
            .with_max_len(180)
            .with_value(&vid_val);
        let in_aud_dir = TextInput::new("/Artan/Users/.../Music")
            .with_max_len(180)
            .with_value(&aud_val);

        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            loc,
            settings_store,
            prefs,
            cat: CaptureSettingsCat::Formats,
            scroll: ScrollState::new(),
            num_quality,
            in_img_dir,
            in_vid_dir,
            in_aud_dir,
            width: 720,
            height: 500,
        }
    }

    fn settings_area(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.width - 28).max(400),
            (self.height - CSD_HEADER_H - 22).max(240),
        )
    }

    fn save_and_sync(&mut self) {
        self.prefs.save(&mut self.settings_store);
        self.prefs.sync_to_kernel();
    }

    fn sync_path_inputs_from_prefs(&mut self) {
        let img = capture_service::resolve_dir(&self.prefs.image_dir, &capture_service::default_image_dir());
        let vid = capture_service::resolve_dir(&self.prefs.video_dir, &capture_service::default_video_dir());
        let aud = capture_service::resolve_dir(&self.prefs.audio_dir, &capture_service::default_audio_dir());
        self.in_img_dir.set_text(&img);
        self.in_vid_dir.set_text(&vid);
        self.in_aud_dir.set_text(&aud);
        self.in_img_dir.focused = false;
        self.in_vid_dir.focused = false;
        self.in_aud_dir.focused = false;
    }

    fn commit_editors(&mut self) -> bool {
        let mut changed = false;
        if self.num_quality.commit() {
            self.prefs.jpeg_quality = self.num_quality.value.clamp(50, 98);
            changed = true;
        }
        let clean = |s: &str, def: &str| -> String {
            let t = s.trim().trim_end_matches('/');
            if t.is_empty() || t == def || !t.starts_with('/') || t.contains("..") {
                String::new()
            } else {
                String::from(t)
            }
        };
        let def_i = capture_service::default_image_dir();
        let def_v = capture_service::default_video_dir();
        let def_a = capture_service::default_audio_dir();

        let ni = clean(&self.in_img_dir.text, &def_i);
        if ni != self.prefs.image_dir {
            self.prefs.image_dir = ni;
            changed = true;
        }
        let nv = clean(&self.in_vid_dir.text, &def_v);
        if nv != self.prefs.video_dir {
            self.prefs.video_dir = nv;
            changed = true;
        }
        let na = clean(&self.in_aud_dir.text, &def_a);
        if na != self.prefs.audio_dir {
            self.prefs.audio_dir = na;
            changed = true;
        }
        if changed {
            self.save_and_sync();
        }
        changed
    }

    fn preset_dirs(&self, primary_sub: &str) -> [(String, String); 4] {
        let home = capture_service::active_user_home();
        let p_lbl = match primary_sub {
            "Videos" => self.loc.tr("capture.dir.videos", "Videos"),
            "Music" => self.loc.tr("capture.dir.music", "Music"),
            _ => self.loc.tr("capture.dir.pictures", "Pictures"),
        };
        [
            (p_lbl, format!("{}/{}", home, primary_sub)),
            (
                self.loc.tr("capture.dir.desktop", "Desktop"),
                format!("{}/Desktop", home),
            ),
            (
                self.loc.tr("capture.dir.documents", "Documents"),
                format!("{}/Documents", home),
            ),
            (
                self.loc.tr("capture.dir.downloads", "Downloads"),
                format!("{}/Downloads", home),
            ),
        ]
    }

    fn draw_header(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(126)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(96)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );
        draw_icon(canvas, theme, IconId::CaptureApp, 14, 11, 22, 255);
        let title = self
            .loc
            .tr("capture.settings.win_title", "Screen Capture Settings");
        canvas.draw_text(44, 14, &title, theme.text_primary, (w - 160).max(80));
        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_path_card(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        pl: &PathCardRects,
        title: &str,
        input: &TextInput,
        browse_id: WidgetId,
        open_id: WidgetId,
        preset_base: WidgetId,
        presets: &[(String, String); 4],
    ) {
        draw_card(canvas, theme, pl.card, 10);
        canvas.draw_text_px(
            pl.card.x + 12,
            pl.card.y + 10,
            title,
            theme.text_primary,
            13,
            pl.card.w - 24,
        );

        let hov = pl.input.contains(self.ui.mouse_x, self.ui.mouse_y);
        input.draw_styled(canvas, theme, pl.input, input.focused, hov, true);

        let l_browse = self.loc.tr("capture.settings.browse", "Browse");
        let l_open = self.loc.tr("capture.settings.open", "Open");
        draw_button(
            canvas,
            theme,
            &self.ui,
            browse_id,
            pl.browse,
            &l_browse,
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            open_id,
            pl.open,
            &l_open,
            ButtonVariant::Subtle,
            1,
        );

        let cur = input.text.trim().trim_end_matches('/');
        for (idx, (lbl, dir)) in presets.iter().enumerate() {
            let wid = preset_base + idx as WidgetId;
            let r = pl.presets[idx];
            let selected = cur.eq_ignore_ascii_case(dir);
            let phov = self.ui.is_hovered(wid);
            let bg = if selected {
                theme.accent.with_alpha(if theme.is_light { 38 } else { 50 })
            } else if phov {
                if theme.is_light {
                    Color::rgba(0, 0, 0, 12)
                } else {
                    Color::rgba(255, 255, 255, 20)
                }
            } else if theme.is_light {
                Color::rgba(0, 0, 0, 6)
            } else {
                Color::rgba(255, 255, 255, 10)
            };
            let rim = if selected {
                theme.accent.with_alpha(170)
            } else if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 20)
            };
            canvas.fill_rounded_rect(r, 7, bg);
            canvas.stroke_rounded_rect(r, 7, rim);
            let fg = if selected {
                if theme.is_light {
                    theme.accent.darken(10)
                } else {
                    theme.accent.lighten(28)
                }
            } else {
                theme.text_primary
            };
            canvas.draw_text_centered(r, lbl, fg, 1);
        }
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            win.setCursor(cursor_kind::ARROW);
            return true;
        }

        let area = self.settings_area();
        let l = compute_layout(area);
        self.scroll.set_bounds(category_content_h(self.cat), l.viewport.h);

        let mut dirty = false;
        let mut over_ibeam = false;
        let (mx, my) = ev.coords();

        if self.ui.interact(id::SET_CLOSE, l.close_rect, ev) {
            self.commit_editors();
            win.requestClose();
            let _ = self.ui.finish(ev);
            return true;
        }

        for (cid, rect, target) in [
            (id::SET_CAT_FORMATS, l.cat_formats, CaptureSettingsCat::Formats),
            (id::SET_CAT_PATHS, l.cat_paths, CaptureSettingsCat::Paths),
            (id::SET_CAT_BEHAVIOR, l.cat_behavior, CaptureSettingsCat::Behavior),
        ] {
            if self.ui.interact(cid, rect, ev) {
                self.commit_editors();
                if self.cat != target {
                    self.cat = target;
                    self.scroll.offset = 0;
                }
                dirty = true;
            }
        }

        if self.ui.interact(id::SET_RESET, l.reset_rect, ev) {
            self.prefs = CapturePrefs::defaults();
            self.num_quality.set_value(self.prefs.jpeg_quality);
            self.num_quality.focused = false;
            self.sync_path_inputs_from_prefs();
            self.save_and_sync();
            dirty = true;
        }

        if self.scroll.interact_scrollbar(l.sb_track, ev) {
            dirty = true;
        }

        if l.viewport.contains(mx, my) && !l.sb_track.contains(mx, my) {
            let sy = self.scroll.offset;
            let x0 = l.viewport.x + 12;
            let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

            match self.cat {
                CaptureSettingsCat::Formats => {
                    let mut y = 10;
                    let img_seg = trailing_rect(row_at(y, ROW_H), 220, 32);
                    if let Some(idx) =
                        interact_segmented(&mut self.ui, id::ID_SET_SEG_IMG_FMT_BASE, img_seg, 3, ev)
                    {
                        self.prefs.image_format = idx as u32;
                        self.save_and_sync();
                        dirty = true;
                    }
                    y += ROW_H + GAP;

                    let vid_seg = trailing_rect(row_at(y, ROW_H), 220, 32);
                    if let Some(idx) =
                        interact_segmented(&mut self.ui, id::ID_SET_SEG_VID_FMT_BASE, vid_seg, 2, ev)
                    {
                        self.prefs.video_format = idx as u32;
                        self.save_and_sync();
                        dirty = true;
                    }
                    y += ROW_H + GAP;

                    // Audio format info row (read-only WAV 16 kHz PCM16)
                    y += ROW_H + GAP;

                    let qual_r = trailing_rect(row_at(y, ROW_H), 148, NUMBER_INPUT_HEIGHT);
                    if self.num_quality.is_over_field(qual_r, mx, my) {
                        over_ibeam = true;
                    }
                    let (d, v) =
                        self.num_quality
                            .interact(&mut self.ui, id::ID_SET_NUM_QUAL_BASE, qual_r, ev);
                    dirty |= d;
                    if let Some(q) = v {
                        self.prefs.jpeg_quality = q.clamp(50, 98);
                        self.save_and_sync();
                    }
                    y += ROW_H + GAP;

                    let fps_seg = trailing_rect(row_at(y, ROW_H), 252, 32);
                    if let Some(idx) =
                        interact_segmented(&mut self.ui, id::ID_SET_SEG_FPS_BASE, fps_seg, 4, ev)
                    {
                        self.prefs.fps_idx = idx.min(FPS_CHOICES.len() - 1);
                        self.save_and_sync();
                        dirty = true;
                    }
                    y += ROW_H + GAP;

                    let w_seg = trailing_rect(row_at(y, ROW_H), 276, 32);
                    if let Some(idx) =
                        interact_segmented(&mut self.ui, id::ID_SET_SEG_VID_W_BASE, w_seg, 4, ev)
                    {
                        self.prefs.video_width_idx = idx.min(VIDEO_WIDTH_CHOICES.len() - 1);
                        self.save_and_sync();
                        dirty = true;
                    }
                }
                CaptureSettingsCat::Paths => {
                    let c0 = path_card_layout(row_at(10, PATH_CARD_H));
                    let c1 = path_card_layout(row_at(10 + PATH_CARD_H + 10, PATH_CARD_H));
                    let c2 = path_card_layout(row_at(10 + (PATH_CARD_H + 10) * 2, PATH_CARD_H));

                    if c0.input.contains(mx, my)
                        || c1.input.contains(mx, my)
                        || c2.input.contains(mx, my)
                    {
                        over_ibeam = true;
                    }

                    let was_down = matches!(ev, PointerEvent::Down { button: 1, .. });
                    let (d0, in0) = self.in_img_dir.interact(c0.input, ev);
                    let (d1, in1) = self.in_vid_dir.interact(c1.input, ev);
                    let (d2, in2) = self.in_aud_dir.interact(c2.input, ev);
                    dirty |= d0 || d1 || d2;
                    if was_down && !in0 && !in1 && !in2 {
                        dirty |= self.commit_editors();
                    }

                    if self.ui.interact(id::SET_BTN_BROWSE_IMG, c0.browse, ev) {
                        let cur = capture_service::resolve_dir(
                            &self.prefs.image_dir,
                            &capture_service::default_image_dir(),
                        );
                        let t = self
                            .loc
                            .tr("capture.settings.pick_img_dir", "Select Screenshots Folder");
                        let _ = win.saveFileDialog(TAG_BROWSE_IMG, &t, &cur, "folder");
                        dirty = true;
                    }
                    if self.ui.interact(id::SET_BTN_OPEN_IMG, c0.open, ev) {
                        let cur = capture_service::resolve_dir(
                            &self.prefs.image_dir,
                            &capture_service::default_image_dir(),
                        );
                        capture_service::open_folder(&cur);
                        dirty = true;
                    }

                    if self.ui.interact(id::SET_BTN_BROWSE_VID, c1.browse, ev) {
                        let cur = capture_service::resolve_dir(
                            &self.prefs.video_dir,
                            &capture_service::default_video_dir(),
                        );
                        let t = self
                            .loc
                            .tr("capture.settings.pick_vid_dir", "Select Recordings Folder");
                        let _ = win.saveFileDialog(TAG_BROWSE_VID, &t, &cur, "folder");
                        dirty = true;
                    }
                    if self.ui.interact(id::SET_BTN_OPEN_VID, c1.open, ev) {
                        let cur = capture_service::resolve_dir(
                            &self.prefs.video_dir,
                            &capture_service::default_video_dir(),
                        );
                        capture_service::open_folder(&cur);
                        dirty = true;
                    }

                    if self.ui.interact(id::SET_BTN_BROWSE_AUD, c2.browse, ev) {
                        let cur = capture_service::resolve_dir(
                            &self.prefs.audio_dir,
                            &capture_service::default_audio_dir(),
                        );
                        let t = self
                            .loc
                            .tr("capture.settings.pick_aud_dir", "Select Voice Folder");
                        let _ = win.saveFileDialog(TAG_BROWSE_AUD, &t, &cur, "folder");
                        dirty = true;
                    }
                    if self.ui.interact(id::SET_BTN_OPEN_AUD, c2.open, ev) {
                        let cur = capture_service::resolve_dir(
                            &self.prefs.audio_dir,
                            &capture_service::default_audio_dir(),
                        );
                        capture_service::open_folder(&cur);
                        dirty = true;
                    }

                    let p_img = self.preset_dirs("Pictures");
                    for (idx, (_lbl, dir)) in p_img.iter().enumerate() {
                        if self.ui.interact(id::ID_SET_PRESET_IMG_BASE + idx as WidgetId, c0.presets[idx], ev) {
                            self.prefs.image_dir = if idx == 0 { String::new() } else { dir.clone() };
                            self.in_img_dir.set_text(dir);
                            self.in_img_dir.focused = false;
                            self.save_and_sync();
                            dirty = true;
                        }
                    }
                    let p_vid = self.preset_dirs("Videos");
                    for (idx, (_lbl, dir)) in p_vid.iter().enumerate() {
                        if self.ui.interact(id::ID_SET_PRESET_VID_BASE + idx as WidgetId, c1.presets[idx], ev) {
                            self.prefs.video_dir = if idx == 0 { String::new() } else { dir.clone() };
                            self.in_vid_dir.set_text(dir);
                            self.in_vid_dir.focused = false;
                            self.save_and_sync();
                            dirty = true;
                        }
                    }
                    let p_aud = self.preset_dirs("Music");
                    for (idx, (_lbl, dir)) in p_aud.iter().enumerate() {
                        if self.ui.interact(id::ID_SET_PRESET_AUD_BASE + idx as WidgetId, c2.presets[idx], ev) {
                            self.prefs.audio_dir = if idx == 0 { String::new() } else { dir.clone() };
                            self.in_aud_dir.set_text(dir);
                            self.in_aud_dir.focused = false;
                            self.save_and_sync();
                            dirty = true;
                        }
                    }
                }
                CaptureSettingsCat::Behavior => {
                    let mut y = 10;
                    if self.ui.interact(id::SET_TOG_MIC, row_at(y, TOG_H), ev) {
                        self.prefs.mic_with_video = !self.prefs.mic_with_video;
                        self.save_and_sync();
                        dirty = true;
                    }
                    y += TOG_H + GAP;

                    if self.ui.interact(id::SET_TOG_HIDE_BAR, row_at(y, TOG_H), ev) {
                        self.prefs.hide_bar_on_screenshot = !self.prefs.hide_bar_on_screenshot;
                        self.save_and_sync();
                        dirty = true;
                    }
                    y += TOG_H + GAP;

                    if self.ui.interact(id::SET_TOG_AUTO_CLOSE, row_at(y, TOG_H), ev) {
                        self.prefs.auto_close_after_capture = !self.prefs.auto_close_after_capture;
                        self.save_and_sync();
                        dirty = true;
                    }
                }
            }
        } else if matches!(ev, PointerEvent::Down { button: 1, .. }) {
            dirty |= self.commit_editors();
        }

        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        self.ui.finish(ev) || dirty
    }
}

impl AppHandler for CaptureSettingsWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        let title = self
            .loc
            .tr("capture.settings.win_title", "Screen Capture Settings");
        win.setTitle(&title);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, w: i32, h: i32) {
        self.width = w.max(600);
        self.height = h.max(420);
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc = LocaleCatalog::for_current_app("artan.capture");
        let title = self
            .loc
            .tr("capture.settings.win_title", "Screen Capture Settings");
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        let l = compute_layout(self.settings_area());
        self.scroll.set_bounds(category_content_h(self.cat), l.viewport.h);
        if l.viewport.contains(x, y) && self.cat == CaptureSettingsCat::Formats {
            let sy = self.scroll.offset;
            let x0 = l.viewport.x + 12;
            let row_y = 10 + (ROW_H + GAP) * 3;
            let row = Rect::new(x0, l.viewport.y + row_y - sy, l.content_w, ROW_H);
            let q_r = trailing_rect(row, 148, NUMBER_INPUT_HEIGHT);
            if let Some(q) = self.num_quality.scroll_wheel(q_r, x, y, delta_y) {
                self.prefs.jpeg_quality = q.clamp(50, 98);
                self.save_and_sync();
                return true;
            }
        }
        self.scroll.scroll_wheel(delta_y, 38)
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.cat == CaptureSettingsCat::Formats && self.num_quality.focused {
            let (c, v) = self.num_quality.handle_key(ch);
            if c {
                if let Some(q) = v {
                    self.prefs.jpeg_quality = q.clamp(50, 98);
                    self.save_and_sync();
                }
                return true;
            }
        }
        if self.cat == CaptureSettingsCat::Paths {
            if self.in_img_dir.focused {
                let (d, sub) = self.in_img_dir.handle_key(ch);
                if sub {
                    self.in_img_dir.focused = false;
                    self.commit_editors();
                    return true;
                }
                if d {
                    return true;
                }
            }
            if self.in_vid_dir.focused {
                let (d, sub) = self.in_vid_dir.handle_key(ch);
                if sub {
                    self.in_vid_dir.focused = false;
                    self.commit_editors();
                    return true;
                }
                if d {
                    return true;
                }
            }
            if self.in_aud_dir.focused {
                let (d, sub) = self.in_aud_dir.handle_key(ch);
                if sub {
                    self.in_aud_dir.focused = false;
                    self.commit_editors();
                    return true;
                }
                if d {
                    return true;
                }
            }
        }
        if ch == keys::ESC {
            self.commit_editors();
            win.requestClose();
            return true;
        }
        false
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if !accepted {
            return false;
        }
        let Some(dir) = parent_dir_from_dialog(value) else {
            return false;
        };
        match tag {
            TAG_BROWSE_IMG => {
                self.prefs.image_dir = dir.clone();
                self.in_img_dir.set_text(&dir);
                self.save_and_sync();
                true
            }
            TAG_BROWSE_VID => {
                self.prefs.video_dir = dir.clone();
                self.in_vid_dir.set_text(&dir);
                self.save_and_sync();
                true
            }
            TAG_BROWSE_AUD => {
                self.prefs.audio_dir = dir.clone();
                self.in_aud_dir.set_text(&dir);
                self.save_and_sync();
                true
            }
            _ => false,
        }
    }

    fn onSaveState(&mut self) {
        self.commit_editors();
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        self.draw_header(canvas, theme);

        let area = self.settings_area();
        let l = compute_layout(area);
        self.scroll.set_bounds(category_content_h(self.cat), l.viewport.h);

        // 1. Left Sidebar Card
        draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
        let close_lbl = self.loc.tr("capture.settings.close", "Close");
        draw_sidebar_close_pill(canvas, theme, &self.ui, id::SET_CLOSE, l.close_rect, &close_lbl);
        draw_divider(
            canvas,
            theme,
            l.sidebar.x + 12,
            l.sidebar.y + 48,
            (l.sidebar.w - 24).max(16),
        );
        let sec_lbl = self.loc.tr("capture.settings.title", "SETTINGS");
        draw_sidebar_section_styled(
            canvas,
            theme,
            Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
            &sec_lbl,
            SidebarStyle::Card,
        );

        let l_fmt = self.loc.tr("capture.settings.cat_formats", "Formats & Quality");
        let l_pth = self.loc.tr("capture.settings.cat_paths", "Save Locations");
        let l_beh = self.loc.tr("capture.settings.cat_behavior", "Behavior");

        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            id::SET_CAT_FORMATS,
            l.cat_formats,
            &l_fmt,
            IconId::Sliders,
            self.cat == CaptureSettingsCat::Formats,
            false,
            SidebarStyle::Card,
        );
        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            id::SET_CAT_PATHS,
            l.cat_paths,
            &l_pth,
            IconId::Folder,
            self.cat == CaptureSettingsCat::Paths,
            false,
            SidebarStyle::Card,
        );
        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            id::SET_CAT_BEHAVIOR,
            l.cat_behavior,
            &l_beh,
            IconId::Keyboard,
            self.cat == CaptureSettingsCat::Behavior,
            false,
            SidebarStyle::Card,
        );

        // 2. Right Content Card
        draw_card(canvas, theme, l.content_card, 14);
        let (hdr_title, hdr_sub) = match self.cat {
            CaptureSettingsCat::Formats => (
                l_fmt,
                self.loc.tr(
                    "capture.settings.formats_sub",
                    "Choose screenshot & video file formats, compression quality, FPS, and width.",
                ),
            ),
            CaptureSettingsCat::Paths => (
                l_pth,
                self.loc.tr(
                    "capture.settings.paths_sub",
                    "Select where screenshots, screen recordings, and voice clips are saved.",
                ),
            ),
            CaptureSettingsCat::Behavior => (
                l_beh,
                self.loc.tr(
                    "capture.settings.behavior_sub",
                    "Configure capture bar automation, microphone audio, and shortcuts.",
                ),
            ),
        };
        draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

        let reset_lbl = self.loc.tr("capture.settings.reset", "Reset Defaults");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::SET_RESET,
            l.reset_rect,
            &reset_lbl,
            ButtonVariant::Standard,
            1,
        );
        draw_divider(
            canvas,
            theme,
            l.content_card.x + 14,
            l.content_card.y + CARD_HDR_H,
            (l.content_card.w - 28).max(16),
        );

        canvas.set_clip(Some(l.viewport));
        let sy = self.scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

        match self.cat {
            CaptureSettingsCat::Formats => {
                let mut y = 10;

                let l_if = self.loc.tr("capture.settings.image_format", "Screenshot Format");
                let r_if = row_at(y, ROW_H);
                draw_option_row(canvas, theme, &self.ui, 0, r_if, &l_if, "", None, 228, false);
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    id::ID_SET_SEG_IMG_FMT_BASE,
                    trailing_rect(r_if, 220, 32),
                    &["PNG", "JPEG", "BMP"],
                    Some((self.prefs.image_format as usize).min(2)),
                );
                y += ROW_H + GAP;

                let l_vf = self.loc.tr("capture.settings.video_format", "Video Format");
                let r_vf = row_at(y, ROW_H);
                draw_option_row(canvas, theme, &self.ui, 0, r_vf, &l_vf, "", None, 228, false);
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    id::ID_SET_SEG_VID_FMT_BASE,
                    trailing_rect(r_vf, 220, 32),
                    &["AVI (MJPEG)", "MJPEG"],
                    Some((self.prefs.video_format as usize).min(1)),
                );
                y += ROW_H + GAP;

                let l_af = self.loc.tr("capture.settings.audio_format", "Voice Recording Format");
                let r_af = row_at(y, ROW_H);
                draw_option_row(canvas, theme, &self.ui, 0, r_af, &l_af, "", None, 170, false);
                let badge = trailing_rect(r_af, 162, 26);
                canvas.fill_rounded_rect(badge, 8, theme.accent.with_alpha(32));
                canvas.draw_text_centered(badge, "WAV (16 kHz PCM)", theme.text_primary, 1);
                y += ROW_H + GAP;

                let l_q = self.loc.tr("capture.settings.jpeg_quality", "JPEG / Video Quality");
                let r_q = row_at(y, ROW_H);
                draw_option_row(canvas, theme, &self.ui, 0, r_q, &l_q, "", None, 156, false);
                self.num_quality.draw(
                    canvas,
                    theme,
                    &self.ui,
                    id::ID_SET_NUM_QUAL_BASE,
                    trailing_rect(r_q, 148, NUMBER_INPUT_HEIGHT),
                );
                y += ROW_H + GAP;

                let l_fps = self.loc.tr("capture.settings.fps", "Recording Frame Rate");
                let r_fps = row_at(y, ROW_H);
                draw_option_row(canvas, theme, &self.ui, 0, r_fps, &l_fps, "", None, 260, false);
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    id::ID_SET_SEG_FPS_BASE,
                    trailing_rect(r_fps, 252, 32),
                    &["5 fps", "8 fps", "10 fps", "12 fps"],
                    Some(self.prefs.fps_idx.min(3)),
                );
                y += ROW_H + GAP;

                let l_w = self.loc.tr("capture.settings.video_width", "Recording Max Width");
                let r_w = row_at(y, ROW_H);
                draw_option_row(canvas, theme, &self.ui, 0, r_w, &l_w, "", None, 284, false);
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    id::ID_SET_SEG_VID_W_BASE,
                    trailing_rect(r_w, 276, 32),
                    &["640px", "800px", "960px", "1280px"],
                    Some(self.prefs.video_width_idx.min(3)),
                );
            }
            CaptureSettingsCat::Paths => {
                let c0 = path_card_layout(row_at(10, PATH_CARD_H));
                let c1 = path_card_layout(row_at(10 + PATH_CARD_H + 10, PATH_CARD_H));
                let c2 = path_card_layout(row_at(10 + (PATH_CARD_H + 10) * 2, PATH_CARD_H));

                let t0 = self.loc.tr("capture.settings.path_img", "Screenshots Folder");
                let t1 = self.loc.tr("capture.settings.path_vid", "Screen Recordings Folder");
                let t2 = self.loc.tr("capture.settings.path_aud", "Voice Recordings Folder");
                let p0 = self.preset_dirs("Pictures");
                let p1 = self.preset_dirs("Videos");
                let p2 = self.preset_dirs("Music");

                self.draw_path_card(
                    canvas,
                    theme,
                    &c0,
                    &t0,
                    &self.in_img_dir,
                    id::SET_BTN_BROWSE_IMG,
                    id::SET_BTN_OPEN_IMG,
                    id::ID_SET_PRESET_IMG_BASE,
                    &p0,
                );
                self.draw_path_card(
                    canvas,
                    theme,
                    &c1,
                    &t1,
                    &self.in_vid_dir,
                    id::SET_BTN_BROWSE_VID,
                    id::SET_BTN_OPEN_VID,
                    id::ID_SET_PRESET_VID_BASE,
                    &p1,
                );
                self.draw_path_card(
                    canvas,
                    theme,
                    &c2,
                    &t2,
                    &self.in_aud_dir,
                    id::SET_BTN_BROWSE_AUD,
                    id::SET_BTN_OPEN_AUD,
                    id::ID_SET_PRESET_AUD_BASE,
                    &p2,
                );
            }
            CaptureSettingsCat::Behavior => {
                let mut y = 10;
                let l_mic = self
                    .loc
                    .tr("capture.settings.mic_video", "Record Microphone Audio with Video");
                draw_toggle(
                    canvas,
                    theme,
                    &self.ui,
                    id::SET_TOG_MIC,
                    row_at(y, TOG_H),
                    &l_mic,
                    self.prefs.mic_with_video,
                );
                y += TOG_H + GAP;

                let l_hide = self.loc.tr(
                    "capture.settings.hide_bar",
                    "Hide Capture Bar During Screenshot",
                );
                draw_toggle(
                    canvas,
                    theme,
                    &self.ui,
                    id::SET_TOG_HIDE_BAR,
                    row_at(y, TOG_H),
                    &l_hide,
                    self.prefs.hide_bar_on_screenshot,
                );
                y += TOG_H + GAP;

                let l_auto = self.loc.tr(
                    "capture.settings.auto_close",
                    "Close Capture Bar After Saving",
                );
                draw_toggle(
                    canvas,
                    theme,
                    &self.ui,
                    id::SET_TOG_AUTO_CLOSE,
                    row_at(y, TOG_H),
                    &l_auto,
                    self.prefs.auto_close_after_capture,
                );
                y += TOG_H + GAP;

                let entries = [
                    ("Enter", self.loc.tr("capture.sc_capture", "Capture / Start-Stop Recording")),
                    ("1 / 2 / 3", self.loc.tr("capture.sc_modes", "Switch Photo, Video, or Voice Mode")),
                    ("PrintScreen", self.loc.tr("capture.sc_prtsc", "Open Screen Capture Bar")),
                    ("Esc", self.loc.tr("capture.sc_esc", "Stop Recording & Close")),
                ];
                let list_h = (entries.len() as i32) * 30 + 14;
                let sc_card = row_at(y, list_h);
                draw_card(canvas, theme, sc_card, 10);
                let mut ry = sc_card.y + 8;
                for (idx, (k, desc)) in entries.iter().enumerate() {
                    if idx > 0 {
                        draw_divider(canvas, theme, sc_card.x + 12, ry - 2, sc_card.w - 24);
                    }
                    let pill_w = (Canvas::measure_text_px(k, 12) + 16).max(74);
                    let pill_r = Rect::new(sc_card.x + 12, ry + 3, pill_w, 21);
                    canvas.fill_rounded_rect(
                        pill_r,
                        6,
                        theme.accent.with_alpha(if theme.is_light { 34 } else { 42 }),
                    );
                    canvas.draw_text_px(
                        pill_r.x + 8,
                        pill_r.y + 4,
                        k,
                        if theme.is_light {
                            theme.accent.darken(14)
                        } else {
                            theme.accent.lighten(24)
                        },
                        12,
                        pill_w - 10,
                    );
                    canvas.draw_text_px(
                        pill_r.right() + 12,
                        ry + 6,
                        desc,
                        theme.text_primary,
                        13,
                        (sc_card.right() - pill_r.right() - 24).max(40),
                    );
                    ry += 30;
                }

                let about_r = row_at(y + list_h + GAP, 36);
                draw_card(canvas, theme, about_r, 10);
                let about_lbl = self.loc.tr(
                    "capture.settings.about",
                    "Artan Screen Capture v1.0.0  -  PNG/JPG/BMP, AVI/MJPEG & WAV",
                );
                canvas.draw_text_px(
                    about_r.x + 12,
                    about_r.y + 11,
                    &about_lbl,
                    if theme.is_light {
                        theme.text_muted
                    } else {
                        Color::rgba(200, 214, 232, 210)
                    },
                    13,
                    about_r.w - 24,
                );
            }
        }

        canvas.set_clip(None);
        self.scroll.draw_scrollbar(canvas, theme, l.sb_track);
    }
}

pub fn run_settings() -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.capture");
    let title = loc.tr("capture.settings.win_title", "Screen Capture Settings");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.capture.settings",
            title: &title,
            width: 720,
            height: 500,
            min_width: 600,
            min_height: 420,
        },
        CaptureSettingsWindow::new(),
    )
}
