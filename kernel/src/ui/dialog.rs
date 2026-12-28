//! # Artan UI Modal Dialog System (`kernel/src/ui/dialog.rs`)
//!
//! Implements **Phase 9 — Artan UI Dialog Windows** (`Layer 5` modal frosted-glass overlays)
//! built directly atop the unified `artan_ui` Component Toolkit (`artan_ui::kit::dialog`,
//! `Button`, `TextInput`, `ListView`, `Label`, `Layout`) via [`crate::ui::bridge::KernelPainter`]:
//! - [`DialogRequest::Message`]: Informational / warning / error message box.
//! - [`DialogRequest::Confirm`]: Two-button confirmation modal (`OK` / `Cancel`).
//! - [`DialogRequest::Input`]: Single-line text or password prompt (also used for Admin elevation).
//! - [`DialogRequest::File`]: Native VFS **Open / Save As** file browser dialog.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use artan_ui::animation::modulate_alpha;
use artan_ui::{
    draw_checkbox, draw_dialog_scrim, draw_dialog_shell, draw_icon, draw_outline_icon, Breadcrumb,
    BreadcrumbAction, BreadcrumbItem, Button, ButtonVariant, Color, ColorPicker, Easing, IconId,
    Label, Layout, LayoutDirection, MouseInput, PointerEvent, Rect, ScalarTween, SegmentedControl,
    TextInput, TextTone, UiContext, UiPainter, UiState, WidgetEvent, WidgetId, BUTTON_HEIGHT,
};

use crate::drivers::timer;
use crate::fs::{self, FsKind, VfsDirEntry, VfsNodeKind};
use crate::serial_println;
use crate::ui::bridge::{to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::file_assoc::{self, FileAssocHandler};
use crate::ui::icons::{draw_app_icon, AppIcon};
use crate::ui::theme::ArtanTheme;

const ID_BTN_OK: WidgetId = 500;
const ID_BTN_CANCEL: WidgetId = 501;
const ID_BTN_UP: WidgetId = 502;
const ID_BTN_BACK: WidgetId = 503;
const ID_BTN_NEW_FOLDER: WidgetId = 504;
const ID_BTN_CLOSE: WidgetId = 505;
const ID_INPUT_BOX: WidgetId = 510;
const ID_COLOR_PICKER: WidgetId = 512;
const ID_PROPS_TAB_BASE: WidgetId = 520;
const ID_BTN_COPY_PATH: WidgetId = 524;
const ID_PERM_PRESET_BASE: WidgetId = 526;
const ID_OPEN_WITH_CMD: WidgetId = 532;
const ID_OPEN_WITH_ALWAYS: WidgetId = 533;

const FILE_ROW_H: i32 = 34;
const PLACE_ROW_H: i32 = 30;
const OPEN_WITH_ROW_H: i32 = 44;
const DOUBLE_CLICK_TICKS: u64 = 45;

#[derive(Clone, Copy)]
struct OpenWithLayout {
    header_close: Rect,
    file_card: Rect,
    apps_label: Rect,
    list_box: Rect,
    cmd_label: Rect,
    cmd_input: Rect,
    always_cb: Rect,
    btn_cancel: Rect,
    btn_open: Rect,
}

impl OpenWithLayout {
    fn compute(w: i32, h: i32) -> Self {
        let file_card = Rect::new(16, 48, (w - 32).max(240), 54);
        let apps_label = Rect::new(18, 110, (w - 36).max(200), 18);
        let list_h = (h - 332).max(96);
        let list_box = Rect::new(16, 132, (w - 32).max(240), list_h);
        let cmd_label = Rect::new(18, list_box.bottom() + 10, (w - 36).max(200), 18);
        let cmd_input = Rect::new(16, cmd_label.bottom() + 4, (w - 32).max(240), 34);
        let always_cb = Rect::new(16, cmd_input.bottom() + 10, (w - 32).max(240), 44);
        Self {
            header_close: Rect::new(w - 38, 6, 28, 24),
            file_card,
            apps_label,
            list_box,
            cmd_label,
            cmd_input,
            always_cb,
            btn_cancel: Rect::new(w - 224, h - 48, 98, 36),
            btn_open: Rect::new(w - 118, h - 48, 102, 36),
        }
    }
}

#[derive(Clone)]
struct OpenWithAppRow {
    name: String,
    subtitle: String,
    app_path: String,
    icon: AppIcon,
    is_default: bool,
}

#[derive(Clone)]
struct DeletePreviewItem {
    name: String,
    size_label: String,
    icon: IconId,
    chip_w: i32,
}

const DELETE_CHIP_H: i32 = 36;
const DELETE_CHIP_GAP: i32 = 8;

#[derive(Clone, Copy)]
struct DeleteDialogLayout {
    strip_box: Rect,
    strip_inner: Rect,
    scroll_track: Rect,
    btn_cancel: Rect,
    btn_delete: Rect,
}

impl DeleteDialogLayout {
    fn compute(w: i32, h: i32, body_lines: usize, ok_w: i32) -> Self {
        let text_bottom = 42 + (body_lines.clamp(1, 3) as i32) * 19;
        let strip_y = (text_bottom + 12).max(76);
        let strip_box = Rect::new(18, strip_y, (w - 36).max(240), 66);
        let strip_inner = Rect::new(strip_box.x + 10, strip_box.y + 9, (strip_box.w - 20).max(100), DELETE_CHIP_H);
        let scroll_track = Rect::new(strip_box.x + 10, strip_box.bottom() - 11, (strip_box.w - 20).max(100), 5);
        let del_w = ok_w.clamp(108, 160);
        let btn_delete = Rect::new(w - 18 - del_w, h - 48, del_w, 36);
        let btn_cancel = Rect::new(btn_delete.x - 10 - 98, h - 48, 98, 36);
        Self {
            strip_box,
            strip_inner,
            scroll_track,
            btn_cancel,
            btn_delete,
        }
    }
}

#[derive(Clone, Copy)]
struct FileDialogLayout {
    header_close: Rect,
    sidebar: Rect,
    btn_back: Rect,
    btn_up: Rect,
    path_bar: Rect,
    btn_new_folder: Rect,
    list_box: Rect,
    fn_label: Rect,
    fn_input: Rect,
    filter_box: Rect,
    btn_cancel: Rect,
    btn_ok: Rect,
}

impl FileDialogLayout {
    fn compute(w: i32, h: i32) -> Self {
        let sidebar_w = 176i32.min((w / 4).max(140));
        let main_x = 14 + sidebar_w + 14;
        let main_w = (w - main_x - 14).max(240);
        Self {
            header_close: Rect::new(w - 38, 6, 28, 24),
            sidebar: Rect::new(14, 48, sidebar_w, (h - 62).max(120)),
            btn_back: Rect::new(main_x, 48, 34, 34),
            btn_up: Rect::new(main_x + 40, 48, 34, 34),
            path_bar: Rect::new(main_x + 80, 48, (main_w - 120).max(80), 34),
            btn_new_folder: Rect::new(main_x + main_w - 34, 48, 34, 34),
            list_box: Rect::new(main_x, 90, main_w, (h - 200).max(110)),
            fn_label: Rect::new(main_x, h - 98, 86, 34),
            fn_input: Rect::new(main_x + 90, h - 98, (main_w - 90).max(100), 34),
            filter_box: Rect::new(main_x, h - 52, (main_w - 224).max(130), 38),
            btn_cancel: Rect::new(main_x + main_w - 214, h - 52, 98, 38),
            btn_ok: Rect::new(main_x + main_w - 108, h - 52, 108, 38),
        }
    }
}

#[derive(Clone)]
struct FilePlace {
    icon: IconId,
    label: String,
    path: String,
    is_storage: bool,
}

fn file_filter_label(idx: usize) -> String {
    match idx {
        1 => crate::i18n::tr("dialog.filter.images", "Images (*.png *.jpg *.bmp *.gif)"),
        2 => crate::i18n::tr("dialog.filter.docs", "Documents (*.txt *.md *.cfg *.rs *.json)"),
        3 => crate::i18n::tr("dialog.filter.archives", "Archives (*.zip *.tar *.artapp *.artdrv)"),
        4 => crate::i18n::tr("dialog.filter.media", "Audio & Video (*.mp3 *.wav *.ogg *.mp4 *.avi)"),
        _ => crate::i18n::tr("dialog.filter.all", "All Files (*)"),
    }
}

fn file_matches_filter(name: &str, filter_idx: usize) -> bool {
    let low = name.to_ascii_lowercase();
    match filter_idx {
        1 => {
            low.ends_with(".png")
                || low.ends_with(".jpg")
                || low.ends_with(".jpeg")
                || low.ends_with(".bmp")
                || low.ends_with(".gif")
                || low.ends_with(".webp")
        }
        2 => {
            low.ends_with(".txt")
                || low.ends_with(".md")
                || low.ends_with(".cfg")
                || low.ends_with(".rs")
                || low.ends_with(".json")
                || low.ends_with(".log")
                || low.ends_with(".artloc")
                || low.ends_with(".artsc")
        }
        3 => {
            low.ends_with(".zip")
                || low.ends_with(".tar")
                || low.ends_with(".gz")
                || low.ends_with(".artapp")
                || low.ends_with(".artdrv")
        }
        4 => {
            low.ends_with(".mp3")
                || low.ends_with(".wav")
                || low.ends_with(".ogg")
                || low.ends_with(".mp4")
                || low.ends_with(".avi")
                || low.ends_with(".artvid")
        }
        _ => true,
    }
}

fn icon_for_vfs_entry(ent: &VfsDirEntry) -> IconId {
    if ent.kind == VfsNodeKind::Directory {
        return IconId::Folder;
    }
    let low = ent.name.to_ascii_lowercase();
    if low.ends_with(".png")
        || low.ends_with(".jpg")
        || low.ends_with(".jpeg")
        || low.ends_with(".bmp")
        || low.ends_with(".gif")
        || low.ends_with(".webp")
    {
        IconId::FileImage
    } else if low.ends_with(".mp4") || low.ends_with(".avi") || low.ends_with(".artvid") {
        IconId::FileVideo
    } else if low.ends_with(".mp3") || low.ends_with(".wav") || low.ends_with(".ogg") {
        IconId::Audio
    } else if low.ends_with(".zip")
        || low.ends_with(".tar")
        || low.ends_with(".gz")
        || low.ends_with(".artapp")
        || low.ends_with(".artdrv")
    {
        IconId::Package
    } else if low.ends_with(".artsc") {
        IconId::FileScript
    } else if low.ends_with(".pdf") {
        IconId::FilePdf
    } else if low.ends_with(".rs") || low.ends_with(".json") || low.ends_with(".cfg") {
        IconId::FileCode
    } else if low.ends_with(".txt") || low.ends_with(".md") || low.ends_with(".log") {
        IconId::FileText
    } else {
        IconId::FileBinary
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        let tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else if bytes >= 1024 {
        let tenths = (bytes * 10) / 1024;
        format!("{}.{} KiB", tenths / 10, tenths % 10)
    } else {
        format!("{} B", bytes)
    }
}

fn format_mode_symbolic(mode: u16) -> String {
    let bits: [(u16, char); 9] = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    let mut s = String::with_capacity(9);
    for (b, ch) in bits {
        s.push(if (mode & b) != 0 { ch } else { '-' });
    }
    s
}

fn props_bit_for(row: usize, col: usize) -> u16 {
    const TABLE: [[u16; 3]; 3] = [
        [0o400, 0o200, 0o100],
        [0o040, 0o020, 0o010],
        [0o004, 0o002, 0o001],
    ];
    TABLE[row.min(2)][col.min(2)]
}

fn props_chip_rect(panel_w: i32, perm_y: i32, row: usize, col: usize) -> Rect {
    let card_x = 16;
    let card_w = (panel_w - 32).max(320);
    let label_w = 104;
    let chip_area_x = card_x + 12 + label_w;
    let chip_area_w = (card_w - 24 - label_w).max(180);
    let gap = 8;
    let chip_w = ((chip_area_w - gap * 2) / 3).max(54);
    let y = perm_y + 38 + (row as i32) * 34;
    let x = chip_area_x + (col as i32) * (chip_w + gap);
    Rect::new(x, y, chip_w, 28)
}

fn props_preset_rect(panel_w: i32, perm_y: i32, idx: usize) -> Rect {
    let card_x = 16;
    let card_w = (panel_w - 32).max(320);
    let inner_x = card_x + 12;
    let inner_w = card_w - 24;
    let gap = 8;
    let btn_w = ((inner_w - gap * 2) / 3).max(70);
    let x = inner_x + (idx as i32) * (btn_w + gap);
    Rect::new(x, perm_y + 150, btn_w, 28)
}

fn props_presets_for(kind: VfsNodeKind) -> [(u16, &'static str, &'static str); 3] {
    if kind == VfsNodeKind::Directory {
        [
            (0o555, "dialog.props.preset_ro", "Read-Only"),
            (0o755, "dialog.props.preset_std", "Standard"),
            (0o700, "dialog.props.preset_private", "Owner Only"),
        ]
    } else {
        [
            (0o444, "dialog.props.preset_ro", "Read-Only"),
            (0o644, "dialog.props.preset_std", "Standard"),
            (0o755, "dialog.props.preset_exec", "Executable"),
        ]
    }
}

fn props_parse_artcut(path: &str) -> (Option<String>, Option<String>) {
    if !path.to_ascii_lowercase().ends_with(".artcut") {
        return (None, None);
    }
    let Ok(bytes) = fs::read_file(path) else {
        return (None, None);
    };
    let Ok(txt) = core::str::from_utf8(&bytes) else {
        return (None, None);
    };
    let mut target = None;
    let mut app_id = None;
    for line in txt.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let kt = k.trim();
            let vt = v.trim();
            if kt.eq_ignore_ascii_case("target") && !vt.is_empty() {
                target = Some(String::from(vt));
            } else if kt.eq_ignore_ascii_case("id") && !vt.is_empty() {
                app_id = Some(String::from(vt));
            }
        }
    }
    (target, app_id)
}

/// Semantic icon & tone for a modal dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum DialogTone {
    Info,
    Warning,
    Error,
    Question,
    Security,
}

impl DialogTone {
    pub const fn icon(&self) -> IconId {
        match self {
            Self::Info => IconId::Info,
            Self::Warning => IconId::Warning,
            Self::Error => IconId::Error,
            Self::Question => IconId::Question,
            Self::Security => IconId::ShieldAdmin,
        }
    }
}

/// File picker operation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDialogMode {
    Open,
    SaveAs,
}

/// Declarative request used by apps, shell, or security layer to open a modal dialog.
#[derive(Debug, Clone)]
pub enum DialogRequest {
    Message {
        tag: String,
        tone: DialogTone,
        title: String,
        body: String,
    },
    Confirm {
        tag: String,
        tone: DialogTone,
        title: String,
        body: String,
        ok_label: String,
    },
    Input {
        tag: String,
        tone: DialogTone,
        title: String,
        prompt: String,
        initial: String,
        password: bool,
        ok_label: String,
    },
    File {
        tag: String,
        mode: FileDialogMode,
        title: String,
        initial_dir: String,
        initial_name: String,
    },
    ColorPicker {
        tag: String,
        title: String,
        initial_rgb: u32,
    },
    AdminAuth {
        tag: String,
        title: String,
        prompt: String,
        app_name: String,
    },
    Properties {
        tag: String,
        path: String,
    },
    OpenWith {
        tag: String,
        path: String,
    },
    DeleteConfirm {
        tag: String,
        title: String,
        body: String,
        paths: Vec<String>,
        permanent: bool,
    },
}

/// Result emitted back to [`crate::ui::desktop::ArtanDesktop`] when the user closes a dialog.
#[derive(Debug, Clone)]
pub enum DialogResult {
    Confirmed { tag: String },
    SubmittedText { tag: String, value: String },
    SelectedPath { tag: String, path: String },
    SelectedColor { tag: String, rgb24: u32 },
    AdminAuthenticated { tag: String },
    OpenWithChosen {
        tag: String,
        path: String,
        handler: FileAssocHandler,
        always: bool,
    },
    Cancelled { tag: String },
}

enum ActiveDialog {
    Message {
        tag: String,
        tone: DialogTone,
        title: String,
        body: String,
    },
    Confirm {
        tag: String,
        tone: DialogTone,
        title: String,
        body: String,
        ok_label: String,
    },
    Input {
        tag: String,
        tone: DialogTone,
        title: String,
        prompt: String,
        ok_label: String,
        input: TextInput,
    },
    File {
        tag: String,
        mode: FileDialogMode,
        title: String,
        current_dir: String,
        history: Vec<String>,
        places: Vec<FilePlace>,
        entries: Vec<VfsDirEntry>,
        visible: Vec<usize>,
        selected: Option<usize>,
        scroll_y: i32,
        hover_row: Option<usize>,
        hover_place: Option<usize>,
        last_click_idx: Option<usize>,
        last_click_tick: u64,
        breadcrumb: Breadcrumb,
        filename: TextInput,
        filter_idx: usize,
        filter_open: bool,
        filter_hover: Option<usize>,
    },
    ColorPicker {
        tag: String,
        title: String,
        picker: ColorPicker,
    },
    AdminAuth {
        tag: String,
        title: String,
        prompt: String,
        app_name: String,
        require_password: bool,
        input: TextInput,
        error_msg: Option<String>,
    },
    Properties {
        tag: String,
        title: String,
        path: String,
        name: String,
        parent_dir: String,
        kind: VfsNodeKind,
        icon: IconId,
        size: u64,
        item_count: usize,
        fs_name: String,
        uid: u32,
        gid: u32,
        owner_name: String,
        group_name: String,
        inode: u64,
        shortcut_target: Option<String>,
        shortcut_app_id: Option<String>,
        symlink_target: Option<String>,
        initial_mode: u16,
        mode: u16,
        can_chmod: bool,
        active_tab: usize,
        copied_tick: Option<u64>,
        applied_changes: bool,
        saved_tick: Option<u64>,
        hover_bit: Option<u16>,
        error_msg: Option<String>,
    },
    OpenWith {
        tag: String,
        title: String,
        path: String,
        filename: String,
        parent_dir: String,
        file_icon: IconId,
        extension: Option<String>,
        apps: Vec<OpenWithAppRow>,
        selected_app: Option<usize>,
        scroll_y: i32,
        hover_row: Option<usize>,
        last_click_idx: Option<usize>,
        last_click_tick: u64,
        cmd_input: TextInput,
        always_open: bool,
    },
    DeleteConfirm {
        tag: String,
        title: String,
        body: String,
        ok_label: String,
        items: Vec<DeletePreviewItem>,
        total_chips_w: i32,
        scroll_x: i32,
        dragging_bar: bool,
        drag_anchor_x: i32,
        drag_start_scroll: i32,
    },
}

/// Modal dialog host managed by [`crate::ui::desktop::ArtanDesktop`] on `Layer 5`.
pub struct DialogManager {
    active: Option<ActiveDialog>,
    closing: Option<ActiveDialog>,
    reveal: ScalarTween,
    ui: UiContext,
    requester: Option<(u64, u32)>,
}

impl DialogManager {
    /// Creates an empty modal dialog manager.
    pub fn new() -> Self {
        Self {
            active: None,
            closing: None,
            reveal: ScalarTween::settled(0),
            ui: UiContext::new(),
            requester: None,
        }
    }

    /// Opens a modal dialog on behalf of a Ring 3 window (`SYS_DIALOG::OPEN`).
    pub fn open_for_remote(&mut self, req: DialogRequest, handle: u64, user_tag: u32) {
        self.requester = Some((handle, user_tag));
        self.open(req);
    }

    /// Consumes the requesting Ring 3 window `(handle, user_tag)` once a dialog closes.
    pub fn take_requester(&mut self) -> Option<(u64, u32)> {
        self.requester.take()
    }

    #[inline]
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    /// Reaps any completed closing dialog animation and reports whether dialog motion is in flight.
    pub fn is_animating(&mut self, now_tick: u64) -> bool {
        if self.active.is_none() && !self.reveal.is_active(now_tick) {
            self.closing = None;
        }
        self.reveal.is_active(now_tick) || (self.active.is_some() && self.ui.is_animating(now_tick))
    }

    fn begin_close(&mut self, now_tick: u64) {
        if let Some(prev) = self.active.take() {
            self.closing = Some(prev);
            self.ui.clear_transient();
            self.reveal.retarget(0, now_tick, 9, Easing::CubicIn);
        }
    }

    /// Opens a modal dialog matching `req` with smooth fade + vertical lift entrance.
    pub fn open(&mut self, req: DialogRequest) {
        let now = timer::ticks();
        self.closing = None;
        self.ui = UiContext::new();
        self.reveal = ScalarTween::animate(0, 255, now, 14, Easing::CubicOut);
        match req {
            DialogRequest::Message { tag, tone, title, body } => {
                serial_println!("[DIALOG] Message('{}'): {}", title, body);
                self.active = Some(ActiveDialog::Message { tag, tone, title, body });
            }
            DialogRequest::Confirm { tag, tone, title, body, ok_label } => {
                serial_println!("[DIALOG] Confirm('{}'): {}", title, body);
                self.active = Some(ActiveDialog::Confirm { tag, tone, title, body, ok_label });
            }
            DialogRequest::Input {
                tag,
                tone,
                title,
                prompt,
                initial,
                password,
                ok_label,
            } => {
                serial_println!("[DIALOG] Input('{}')", title);
                let ph = crate::i18n::tr("dialog.enter_value", "Enter value...");
                let mut input = TextInput::new(&ph).with_max_len(64).with_value(&initial);
                input.password_mode = password;
                self.ui.set_focus(Some(ID_INPUT_BOX));
                self.active = Some(ActiveDialog::Input {
                    tag,
                    tone,
                    title,
                    prompt,
                    ok_label,
                    input,
                });
            }
            DialogRequest::File {
                tag,
                mode,
                title,
                initial_dir,
                initial_name,
            } => {
                let home = crate::security::active_user().home_dir;
                let start_dir = if fs::dir_exists(&initial_dir) {
                    initial_dir
                } else if fs::dir_exists(&home) {
                    home.clone()
                } else {
                    String::from("/")
                };
                serial_println!("[DIALOG] File({:?}, dir='{}')", mode, start_dir);

                let low_t = title.to_ascii_lowercase();
                let filter_idx = if low_t.contains("wallpaper")
                    || low_t.contains("image")
                    || low_t.contains("photo")
                    || low_t.contains("duvar")
                    || low_t.contains("resim")
                {
                    1
                } else if low_t.contains("archive") || low_t.contains("arşiv") {
                    3
                } else if low_t.contains("video")
                    || low_t.contains("audio")
                    || low_t.contains("media")
                    || low_t.contains("ses")
                {
                    4
                } else {
                    0
                };

                let places = Self::build_file_places(&home);
                let entries = Self::load_sorted_dir(&start_dir);
                let visible = Self::filter_visible_entries(&entries, filter_idx);
                let mut breadcrumb = Breadcrumb::new().with_editable(true).with_max_len(220);
                Self::sync_breadcrumb(&mut breadcrumb, &start_dir, &home);

                let fn_ph = crate::i18n::tr("dialog.file_name", "File name...");
                let filename = TextInput::new(&fn_ph).with_max_len(96).with_value(&initial_name);
                if mode == FileDialogMode::SaveAs {
                    self.ui.set_focus(Some(ID_INPUT_BOX));
                }
                self.active = Some(ActiveDialog::File {
                    tag,
                    mode,
                    title,
                    current_dir: start_dir,
                    history: Vec::new(),
                    places,
                    entries,
                    visible,
                    selected: None,
                    scroll_y: 0,
                    hover_row: None,
                    hover_place: None,
                    last_click_idx: None,
                    last_click_tick: 0,
                    breadcrumb,
                    filename,
                    filter_idx,
                    filter_open: false,
                    filter_hover: None,
                });
            }
            DialogRequest::ColorPicker {
                tag,
                title,
                initial_rgb,
            } => {
                serial_println!("[DIALOG] ColorPicker('{}', #{:06X})", title, initial_rgb);
                self.active = Some(ActiveDialog::ColorPicker {
                    tag,
                    title,
                    picker: ColorPicker::from_rgb24(initial_rgb),
                });
            }
            DialogRequest::AdminAuth {
                tag,
                title,
                prompt,
                app_name,
            } => {
                let require_password =
                    crate::security::admin_auth_mode() == crate::security::AdminAuthMode::Password;
                serial_println!(
                    "[DIALOG] AdminAuth('{}', app='{}', require_password={})",
                    title,
                    app_name,
                    require_password
                );
                let ph = crate::i18n::tr("uac.password_placeholder", "Administrator password");
                let mut input = TextInput::new(&ph).with_max_len(64);
                input.password_mode = true;
                if require_password {
                    self.ui.set_focus(Some(ID_INPUT_BOX));
                }
                self.active = Some(ActiveDialog::AdminAuth {
                    tag,
                    title,
                    prompt,
                    app_name,
                    require_password,
                    input,
                    error_msg: None,
                });
            }
            DialogRequest::Properties { tag, path } => {
                let clean = if path.trim().is_empty() {
                    String::from("/")
                } else {
                    String::from(path.trim())
                };
                let trimmed = clean.trim_end_matches('/');
                let (parent_dir, name) = if trimmed.is_empty() {
                    (String::from("/"), String::from("/"))
                } else if let Some(pos) = trimmed.rfind('/') {
                    let par = if pos == 0 {
                        String::from("/")
                    } else {
                        String::from(&trimmed[..pos])
                    };
                    (par, String::from(&trimmed[pos + 1..]))
                } else {
                    (String::from("/"), String::from(trimmed))
                };

                let meta = fs::stat(&clean, false).ok();
                let kind = meta.as_ref().map(|m| m.kind).unwrap_or_else(|| {
                    if fs::dir_exists(&clean) {
                        VfsNodeKind::Directory
                    } else {
                        VfsNodeKind::File
                    }
                });
                let size = meta.as_ref().map(|m| m.size).unwrap_or(0);
                let item_count = if kind == VfsNodeKind::Directory {
                    fs::list_dir(&clean).map(|v| v.len()).unwrap_or(0)
                } else {
                    0
                };
                let fs_kind = meta.as_ref().map(|m| m.fs_kind).unwrap_or(FsKind::Afs);
                let fs_name = String::from(fs_kind.name());
                let uid = meta.as_ref().map(|m| m.uid).unwrap_or(1000);
                let gid = meta.as_ref().map(|m| m.gid).unwrap_or(1000);
                let owner_name = crate::security::uid_to_name(uid);
                let group_name = crate::security::uid_to_name(gid);
                let inode = meta.as_ref().map(|m| m.inode).unwrap_or(0);
                let symlink_target = meta.as_ref().and_then(|m| m.symlink_target.clone());
                let (shortcut_target, shortcut_app_id) = props_parse_artcut(&clean);
                let initial_mode = meta
                    .as_ref()
                    .map(|m| m.mode & 0o777)
                    .unwrap_or(if kind == VfsNodeKind::Directory { 0o755 } else { 0o644 });
                let can_chmod = matches!(fs_kind, FsKind::Afs | FsKind::Ext4)
                    && (crate::security::can_write_system()
                        || uid == crate::security::current_uid_gid().0);
                let dummy_ent = VfsDirEntry {
                    name: name.clone(),
                    kind,
                    size: size as usize,
                };
                let icon = if shortcut_target.is_some() {
                    IconId::ExternalOpen
                } else {
                    icon_for_vfs_entry(&dummy_ent)
                };
                let title = crate::i18n::tr("dialog.props.title", "Properties");
                serial_println!(
                    "[DIALOG] Properties('{}', mode=0o{:03o}, fs={}, can_chmod={})",
                    clean,
                    initial_mode,
                    fs_name,
                    can_chmod
                );
                self.active = Some(ActiveDialog::Properties {
                    tag,
                    title,
                    path: clean,
                    name,
                    parent_dir,
                    kind,
                    icon,
                    size,
                    item_count,
                    fs_name,
                    uid,
                    gid,
                    owner_name,
                    group_name,
                    inode,
                    shortcut_target,
                    shortcut_app_id,
                    symlink_target,
                    initial_mode,
                    mode: initial_mode,
                    can_chmod,
                    active_tab: 0,
                    copied_tick: None,
                    applied_changes: false,
                    saved_tick: None,
                    hover_bit: None,
                    error_msg: None,
                });
            }
            DialogRequest::OpenWith { tag, path } => {
                let clean = if path.trim().is_empty() {
                    String::from("/")
                } else {
                    String::from(path.trim())
                };
                let trimmed = clean.trim_end_matches('/');
                let (parent_dir, filename) = if trimmed.is_empty() {
                    (String::from("/"), String::from("/"))
                } else if let Some(pos) = trimmed.rfind('/') {
                    let par = if pos == 0 {
                        String::from("/")
                    } else {
                        String::from(&trimmed[..pos])
                    };
                    (par, String::from(&trimmed[pos + 1..]))
                } else {
                    (String::from("/"), String::from(trimmed))
                };
                let extension = file_assoc::extract_extension(&clean);
                let dummy_ent = VfsDirEntry {
                    name: filename.clone(),
                    kind: VfsNodeKind::File,
                    size: 0,
                };
                let file_icon = icon_for_vfs_entry(&dummy_ent);
                let current_handler = file_assoc::resolve_file_handler(&clean);

                let mut apps: Vec<OpenWithAppRow> = crate::task::artapp::installed_apps()
                    .into_iter()
                    .filter(|a| {
                        !a.manifest.category.eq_ignore_ascii_case("Shell")
                            && !a.manifest.category.eq_ignore_ascii_case("Diagnostic")
                    })
                    .map(|a| {
                        let is_default = matches!(
                            &current_handler,
                            Some(FileAssocHandler::App(p)) if p.eq_ignore_ascii_case(&a.path)
                        );
                        let sub = if !a.manifest.entry.is_empty() {
                            format!("{} · {}", a.manifest.entry, a.manifest.category)
                        } else {
                            a.manifest.category.clone()
                        };
                        OpenWithAppRow {
                            name: a.localized_name(),
                            subtitle: sub,
                            app_path: a.path.clone(),
                            icon: a.app_icon(),
                            is_default,
                        }
                    })
                    .collect();

                apps.sort_by(|a, b| {
                    b.is_default
                        .cmp(&a.is_default)
                        .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                });

                let ph = crate::i18n::tr(
                    "dialog.open_with.cmd_placeholder",
                    "e.g. cat {file} or command...",
                );
                let mut cmd_input = TextInput::new(&ph).with_max_len(220);
                let selected_app = match &current_handler {
                    Some(FileAssocHandler::Command(c)) => {
                        cmd_input = cmd_input.with_value(c);
                        None
                    }
                    _ => {
                        if !apps.is_empty() {
                            Some(0)
                        } else {
                            None
                        }
                    }
                };

                let title = crate::i18n::tr("dialog.open_with.title", "Open With");
                serial_println!(
                    "[DIALOG] OpenWith('{}', ext={:?}, apps={})",
                    clean,
                    extension,
                    apps.len()
                );
                self.active = Some(ActiveDialog::OpenWith {
                    tag,
                    title,
                    path: clean,
                    filename,
                    parent_dir,
                    file_icon,
                    extension,
                    apps,
                    selected_app,
                    scroll_y: 0,
                    hover_row: None,
                    last_click_idx: None,
                    last_click_tick: 0,
                    cmd_input,
                    always_open: false,
                });
            }
            DialogRequest::DeleteConfirm {
                tag,
                title,
                body,
                paths,
                permanent,
            } => {
                let folder_lbl = crate::i18n::tr("dialog.folder_type", "Folder");
                let mut items = Vec::with_capacity(paths.len());
                let mut total_w = 0i32;
                for raw in &paths {
                    let clean = raw.trim().trim_end_matches('/');
                    if clean.is_empty() {
                        continue;
                    }
                    let name = String::from(clean.rsplit('/').next().unwrap_or(clean));
                    let meta = fs::stat(clean, false).ok();
                    let kind = meta.as_ref().map(|m| m.kind).unwrap_or_else(|| {
                        if fs::dir_exists(clean) {
                            VfsNodeKind::Directory
                        } else {
                            VfsNodeKind::File
                        }
                    });
                    let size = meta.as_ref().map(|m| m.size).unwrap_or(0);
                    let size_label = if kind == VfsNodeKind::Directory {
                        folder_lbl.clone()
                    } else {
                        format_file_size(size)
                    };
                    let ent = VfsDirEntry {
                        name: name.clone(),
                        kind,
                        size: size as usize,
                    };
                    let icon = if name.to_ascii_lowercase().ends_with(".artcut") {
                        IconId::FileText
                    } else {
                        icon_for_vfs_entry(&ent)
                    };
                    let name_w = Compositor::measure_text_px(&name).min(185);
                    let size_w = Compositor::measure_text_px(&size_label);
                    let chip_w = (34 + name_w + 10 + size_w + 12).max(112);
                    if !items.is_empty() {
                        total_w += DELETE_CHIP_GAP;
                    }
                    total_w += chip_w;
                    items.push(DeletePreviewItem {
                        name,
                        size_label,
                        icon,
                        chip_w,
                    });
                }
                let ok_label = if permanent {
                    crate::i18n::tr("common.delete", "Delete")
                } else {
                    crate::i18n::tr("dialog.delete.move_trash", "Move to Trash")
                };
                serial_println!(
                    "[DIALOG] DeleteConfirm(count={}, permanent={})",
                    items.len(),
                    permanent
                );
                self.active = Some(ActiveDialog::DeleteConfirm {
                    tag,
                    title,
                    body,
                    ok_label,
                    items,
                    total_chips_w: total_w,
                    scroll_x: 0,
                    dragging_bar: false,
                    drag_anchor_x: 0,
                    drag_start_scroll: 0,
                });
            }
        }
    }

    fn build_file_places(home: &str) -> Vec<FilePlace> {
        let mut places = vec![
            FilePlace {
                icon: IconId::Home,
                label: crate::i18n::tr("dialog.place.home", "Home"),
                path: String::from(home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::Display,
                label: crate::i18n::tr("dialog.place.desktop", "Desktop"),
                path: format!("{}/Desktop", home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::FileText,
                label: crate::i18n::tr("dialog.place.documents", "Documents"),
                path: format!("{}/Documents", home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::Download,
                label: crate::i18n::tr("dialog.place.downloads", "Downloads"),
                path: format!("{}/Downloads", home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::FileImage,
                label: crate::i18n::tr("dialog.place.pictures", "Pictures"),
                path: format!("{}/Pictures", home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::Audio,
                label: crate::i18n::tr("dialog.place.music", "Music"),
                path: format!("{}/Music", home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::FileVideo,
                label: crate::i18n::tr("dialog.place.videos", "Videos"),
                path: format!("{}/Videos", home),
                is_storage: false,
            },
            FilePlace {
                icon: IconId::Disk,
                label: crate::i18n::tr("dialog.system_drive", "System Drive"),
                path: String::from("/"),
                is_storage: true,
            },
        ];
        if let Ok(vols) = fs::list_dir("/Volumes") {
            for v in vols {
                if v.kind == VfsNodeKind::Directory && !v.name.eq_ignore_ascii_case("ARTAN_EFI") {
                    places.push(FilePlace {
                        icon: IconId::Usb,
                        label: v.name.clone(),
                        path: format!("/Volumes/{}", v.name),
                        is_storage: true,
                    });
                }
            }
        }
        places
    }

    fn load_sorted_dir(dir: &str) -> Vec<VfsDirEntry> {
        let mut entries = fs::list_dir(dir).unwrap_or_default();
        entries.retain(|e| {
            !(dir == "/Volumes" && e.name.eq_ignore_ascii_case("ARTAN_EFI"))
                && !e.name.starts_with('.')
        });
        entries.sort_by(|a, b| match (a.kind, b.kind) {
            (VfsNodeKind::Directory, VfsNodeKind::File | VfsNodeKind::Symlink) => {
                core::cmp::Ordering::Less
            }
            (VfsNodeKind::File | VfsNodeKind::Symlink, VfsNodeKind::Directory) => {
                core::cmp::Ordering::Greater
            }
            _ => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
        });
        entries
    }

    fn filter_visible_entries(entries: &[VfsDirEntry], filter_idx: usize) -> Vec<usize> {
        entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                if e.kind == VfsNodeKind::Directory || file_matches_filter(&e.name, filter_idx) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect()
    }

    fn sync_breadcrumb(bc: &mut Breadcrumb, current_dir: &str, home: &str) {
        let mut items = Vec::new();
        let clean = current_dir.trim_end_matches('/');
        if clean.is_empty() {
            items.push(BreadcrumbItem::new("/", "/").with_icon(IconId::Disk));
        } else if clean.eq_ignore_ascii_case(home)
            || (clean.len() > home.len()
                && clean[..home.len()].eq_ignore_ascii_case(home)
                && clean.as_bytes()[home.len()] == b'/')
        {
            items.push(
                BreadcrumbItem::new(crate::i18n::tr("dialog.place.home", "Home"), home)
                    .with_icon(IconId::Home),
            );
            let rest = &clean[home.len()..];
            let mut acc = String::from(home);
            for seg in rest.split('/').filter(|s| !s.is_empty()) {
                acc.push('/');
                acc.push_str(seg);
                items.push(BreadcrumbItem::new(seg, acc.clone()));
            }
        } else {
            items.push(BreadcrumbItem::new("/", "/").with_icon(IconId::Disk));
            let mut acc = String::new();
            for seg in clean.split('/').filter(|s| !s.is_empty()) {
                acc.push('/');
                acc.push_str(seg);
                items.push(BreadcrumbItem::new(seg, acc.clone()));
            }
        }
        bc.set_items(items);
    }

    fn file_place_rect(sidebar: Rect, places: &[FilePlace], idx: usize) -> Rect {
        let mut y = sidebar.y + 30;
        let mut storage_started = false;
        for (i, pl) in places.iter().enumerate() {
            if pl.is_storage && !storage_started {
                storage_started = true;
                y += 30;
            }
            let r = Rect::new(sidebar.x + 8, y, (sidebar.w - 16).max(40), PLACE_ROW_H);
            if i == idx {
                return r;
            }
            y += PLACE_ROW_H + 2;
        }
        Rect::default()
    }

    fn filter_menu_rect(filter_box: Rect) -> Rect {
        let h = 5 * 32 + 10;
        Rect::new(filter_box.x, (filter_box.y - h - 6).max(46), filter_box.w, h)
    }

    fn navigate_file_dir(
        current_dir: &mut String,
        history: &mut Vec<String>,
        entries: &mut Vec<VfsDirEntry>,
        visible: &mut Vec<usize>,
        selected: &mut Option<usize>,
        scroll_y: &mut i32,
        breadcrumb: &mut Breadcrumb,
        filter_idx: usize,
        target: &str,
        push_history: bool,
    ) {
        let clean = if target.is_empty() { "/" } else { target };
        if !fs::dir_exists(clean) {
            return;
        }
        if push_history && !current_dir.eq_ignore_ascii_case(clean) {
            history.push(current_dir.clone());
            if history.len() > 24 {
                history.remove(0);
            }
        }
        *current_dir = String::from(clean);
        *entries = Self::load_sorted_dir(current_dir);
        *visible = Self::filter_visible_entries(entries, filter_idx);
        *selected = None;
        *scroll_y = 0;
        let home = crate::security::active_user().home_dir;
        Self::sync_breadcrumb(breadcrumb, current_dir, &home);
    }

    fn wrap_dialog_lines(text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let lim = max_w.max(120);
        for para in text.lines() {
            if out.len() >= max_lines {
                break;
            }
            let trimmed = para.trim();
            if trimmed.is_empty() {
                out.push(String::new());
                continue;
            }
            let mut cur = String::new();
            for word in trimmed.split_whitespace() {
                if cur.is_empty() {
                    cur.push_str(word);
                } else {
                    let cand = format!("{} {}", cur, word);
                    if Compositor::measure_text_px(&cand) <= lim {
                        cur = cand;
                    } else {
                        out.push(cur);
                        if out.len() >= max_lines {
                            cur = String::new();
                            break;
                        }
                        cur = String::from(word);
                    }
                }
            }
            if !cur.is_empty() && out.len() < max_lines {
                out.push(cur);
            }
        }
        if out.is_empty() {
            out.push(String::new());
        }
        out
    }

    fn admin_input_y(prompt: &str, app_name: &str, panel_w: i32) -> i32 {
        let lines = Self::wrap_dialog_lines(prompt, panel_w - 84, 4);
        let text_end = 44 + (lines.len() as i32) * 20;
        let show_app = !app_name.is_empty() && !prompt.contains(app_name);
        if show_app {
            text_end + 32
        } else {
            text_end + 12
        }
    }

    fn panel_rect_for(dlg: Option<&ActiveDialog>, screen_w: i32, screen_h: i32) -> Rect {
        let (w, h) = match dlg {
            Some(ActiveDialog::File { .. }) => (
                740.min((screen_w - 32).max(520)),
                480.min((screen_h - 40).max(360)),
            ),
            Some(ActiveDialog::ColorPicker { .. }) => (440, 384),
            Some(ActiveDialog::Properties { .. }) => (
                520.min((screen_w - 32).max(420)),
                476.min((screen_h - 40).max(400)),
            ),
            Some(ActiveDialog::OpenWith { .. }) => (
                500.min((screen_w - 32).max(420)),
                532.min((screen_h - 40).max(430)),
            ),
            Some(ActiveDialog::DeleteConfirm { body, .. }) => {
                let width = 486.min((screen_w - 32).max(380));
                let lines = Self::wrap_dialog_lines(body, width - 88, 3).len().clamp(1, 3) as i32;
                let height = (196 + lines * 19).clamp(226, 268);
                (width, height)
            }
            Some(ActiveDialog::AdminAuth {
                prompt,
                app_name,
                require_password,
                ..
            }) => {
                let width = 476;
                if *require_password {
                    let in_y = Self::admin_input_y(prompt, app_name, width);
                    (width, (in_y + 116).clamp(248, 336))
                } else {
                    let lines = Self::wrap_dialog_lines(prompt, width - 84, 6);
                    let extra = if !app_name.is_empty() && !prompt.contains(app_name.as_str()) {
                        1
                    } else {
                        0
                    };
                    let total_lines = (lines.len() as i32 + extra).clamp(1, 7);
                    (width, (124 + total_lines * 21).clamp(184, 290))
                }
            }
            Some(ActiveDialog::Input { .. }) => (436, 206),
            Some(ActiveDialog::Message { body, .. }) | Some(ActiveDialog::Confirm { body, .. }) => {
                let width = if body.lines().count() > 3 || body.lines().any(|l| l.len() > 38) {
                    476
                } else {
                    420
                };
                let wrapped = Self::wrap_dialog_lines(body, width - 84, 6);
                let line_count = wrapped.len().clamp(1, 6) as i32;
                let height = (118 + line_count * 22).max(182);
                (width, height)
            }
            None => (420, 182),
        };
        Rect::new(((screen_w - w) / 2).max(16), ((screen_h - h) / 2).max(20), w, h)
    }

    fn panel_rect(&self, screen_w: i32, screen_h: i32) -> Rect {
        Self::panel_rect_for(self.active.as_ref().or(self.closing.as_ref()), screen_w, screen_h)
    }

    fn join_path(dir: &str, name: &str) -> String {
        if dir == "/" {
            format!("/{}", name.trim_start_matches('/'))
        } else {
            format!("{}/{}", dir.trim_end_matches('/'), name.trim_start_matches('/'))
        }
    }

    /// Processes keyboard input while a modal dialog is active.
    pub fn handle_key(&mut self, ch: char, screen_w: i32, screen_h: i32) -> (bool, Option<DialogResult>) {
        if self.active.is_none() {
            return (false, None);
        }
        let panel = self.panel_rect(screen_w, screen_h);
        let client = Rect::new(0, 0, panel.w, panel.h);

        if ch == '\x1b' {
            if let Some(ActiveDialog::File {
                filter_open,
                breadcrumb,
                ..
            }) = self.active.as_mut()
            {
                if *filter_open {
                    *filter_open = false;
                    return (true, None);
                }
                if breadcrumb.editing {
                    breadcrumb.cancel_edit();
                    return (true, None);
                }
            }
            let props_applied = matches!(
                self.active,
                Some(ActiveDialog::Properties {
                    applied_changes: true,
                    ..
                })
            );
            let tag = self.take_tag();
            self.begin_close(timer::ticks());
            return (
                true,
                Some(if props_applied {
                    DialogResult::Confirmed { tag }
                } else {
                    DialogResult::Cancelled { tag }
                }),
            );
        }

        let mut close_with: Option<DialogResult> = None;
        let mut dirty = false;

        match self.active.as_mut() {
            Some(ActiveDialog::Message { tag, .. }) => {
                if ch == '\n' || ch == ' ' {
                    close_with = Some(DialogResult::Confirmed { tag: tag.clone() });
                }
            }
            Some(ActiveDialog::Confirm { tag, .. }) => {
                if ch == '\n' {
                    close_with = Some(DialogResult::Confirmed { tag: tag.clone() });
                }
            }
            Some(ActiveDialog::Input { tag, input, .. }) => {
                let in_rect = Rect::new(16, 98, client.w - 32, 28);
                match input.handle_key_ctx(ID_INPUT_BOX, &mut self.ui, in_rect, ch) {
                    WidgetEvent::Submitted => {
                        close_with = Some(DialogResult::SubmittedText {
                            tag: tag.clone(),
                            value: input.text.clone(),
                        });
                    }
                    ev => dirty = ev.is_dirty(),
                }
            }
            Some(ActiveDialog::File {
                tag,
                current_dir,
                history,
                entries,
                visible,
                selected,
                scroll_y,
                breadcrumb,
                filename,
                filter_idx,
                ..
            }) => {
                let lay = FileDialogLayout::compute(client.w, client.h);
                if breadcrumb.editing {
                    match breadcrumb.handle_key(lay.path_bar, ch) {
                        BreadcrumbAction::CommittedEdit(typed) => {
                            let target = typed.trim();
                            if fs::dir_exists(target) {
                                Self::navigate_file_dir(
                                    current_dir,
                                    history,
                                    entries,
                                    visible,
                                    selected,
                                    scroll_y,
                                    breadcrumb,
                                    *filter_idx,
                                    target,
                                    true,
                                );
                            }
                            dirty = true;
                        }
                        BreadcrumbAction::Redraw | BreadcrumbAction::CancelledEdit => {
                            dirty = true;
                        }
                        _ => {}
                    }
                } else if self.ui.is_focused(ID_INPUT_BOX) {
                    match filename.handle_key_ctx(ID_INPUT_BOX, &mut self.ui, lay.fn_input, ch) {
                        WidgetEvent::Submitted => {
                            let name = filename.text.trim();
                            if !name.is_empty() {
                                let full = Self::join_path(current_dir, name);
                                close_with = Some(DialogResult::SelectedPath {
                                    tag: tag.clone(),
                                    path: full,
                                });
                            }
                        }
                        ev => dirty = ev.is_dirty(),
                    }
                } else {
                    match ch {
                        artan_ui::keys::UP => {
                            if !visible.is_empty() {
                                let cur = selected.unwrap_or(0);
                                let next = cur.saturating_sub(1);
                                *selected = Some(next);
                                let row_top = (next as i32) * FILE_ROW_H;
                                if row_top < *scroll_y {
                                    *scroll_y = row_top;
                                }
                                if let Some(ent) = entries.get(visible[next]) {
                                    if ent.kind != VfsNodeKind::Directory {
                                        filename.set_text(&ent.name);
                                    }
                                }
                                dirty = true;
                            }
                        }
                        artan_ui::keys::DOWN => {
                            if !visible.is_empty() {
                                let next = match *selected {
                                    Some(i) => (i + 1).min(visible.len() - 1),
                                    None => 0,
                                };
                                *selected = Some(next);
                                let row_bot = ((next as i32) + 1) * FILE_ROW_H;
                                let view_h = (lay.list_box.h - 12).max(FILE_ROW_H);
                                if row_bot > *scroll_y + view_h {
                                    *scroll_y = (row_bot - view_h).max(0);
                                }
                                if let Some(ent) = entries.get(visible[next]) {
                                    if ent.kind != VfsNodeKind::Directory {
                                        filename.set_text(&ent.name);
                                    }
                                }
                                dirty = true;
                            }
                        }
                        '\n' | '\r' => {
                            if let Some(vis_i) = *selected {
                                if let Some(&ent_i) = visible.get(vis_i) {
                                    if let Some(ent) = entries.get(ent_i).cloned() {
                                        if ent.kind == VfsNodeKind::Directory {
                                            let next_dir = Self::join_path(current_dir, &ent.name);
                                            Self::navigate_file_dir(
                                                current_dir,
                                                history,
                                                entries,
                                                visible,
                                                selected,
                                                scroll_y,
                                                breadcrumb,
                                                *filter_idx,
                                                &next_dir,
                                                true,
                                            );
                                            dirty = true;
                                        } else {
                                            let full = Self::join_path(current_dir, &ent.name);
                                            close_with = Some(DialogResult::SelectedPath {
                                                tag: tag.clone(),
                                                path: full,
                                            });
                                        }
                                    }
                                }
                            } else if !filename.text.trim().is_empty() {
                                let full = Self::join_path(current_dir, filename.text.trim());
                                close_with = Some(DialogResult::SelectedPath {
                                    tag: tag.clone(),
                                    path: full,
                                });
                            }
                        }
                        '\x08' => {
                            if current_dir != "/" {
                                let t = current_dir.trim_end_matches('/');
                                let parent = match t.rfind('/') {
                                    Some(0) | None => String::from("/"),
                                    Some(i) => String::from(&t[..i]),
                                };
                                Self::navigate_file_dir(
                                    current_dir,
                                    history,
                                    entries,
                                    visible,
                                    selected,
                                    scroll_y,
                                    breadcrumb,
                                    *filter_idx,
                                    &parent,
                                    true,
                                );
                                dirty = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(ActiveDialog::ColorPicker { tag, picker, .. }) => {
                if ch == '\n' {
                    close_with = Some(DialogResult::SelectedColor {
                        tag: tag.clone(),
                        rgb24: picker.rgb24(),
                    });
                }
            }
            Some(ActiveDialog::AdminAuth {
                tag,
                prompt,
                app_name,
                require_password,
                input,
                error_msg,
                ..
            }) => {
                if *require_password {
                    let in_y = Self::admin_input_y(prompt, app_name, client.w);
                    let in_rect = Rect::new(18, in_y, client.w - 36, 34);
                    match input.handle_key_ctx(ID_INPUT_BOX, &mut self.ui, in_rect, ch) {
                        WidgetEvent::Submitted => {
                            if crate::security::elevate(&input.text).is_ok() {
                                close_with =
                                    Some(DialogResult::AdminAuthenticated { tag: tag.clone() });
                            } else {
                                *error_msg = Some(crate::i18n::tr(
                                    "uac.denied",
                                    "Incorrect administrator password.",
                                ));
                                input.set_text("");
                                dirty = true;
                            }
                        }
                        ev => dirty = ev.is_dirty(),
                    }
                } else if ch == '\n' {
                    let _ = crate::security::elevate_confirmed();
                    close_with = Some(DialogResult::AdminAuthenticated { tag: tag.clone() });
                }
            }
            Some(ActiveDialog::Properties {
                tag,
                path,
                initial_mode,
                mode,
                can_chmod,
                active_tab,
                applied_changes,
                saved_tick,
                hover_bit,
                error_msg,
                ..
            }) => {
                if ch == '\t' {
                    *active_tab = 1 - (*active_tab & 1);
                    *hover_bit = None;
                    dirty = true;
                } else if ch == '\n' || ch == '\r' {
                    if *can_chmod && *mode != *initial_mode {
                        match fs::chmod(path, *mode) {
                            Ok(()) => {
                                let _ = fs::sync();
                                *initial_mode = *mode;
                                *applied_changes = true;
                                *saved_tick = Some(timer::ticks());
                                *error_msg = None;
                                dirty = true;
                            }
                            Err(e) => {
                                *error_msg = Some(String::from(e));
                                *saved_tick = None;
                                dirty = true;
                            }
                        }
                    } else {
                        close_with = Some(DialogResult::Confirmed { tag: tag.clone() });
                    }
                }
            }
            Some(ActiveDialog::OpenWith {
                tag,
                path,
                extension,
                apps,
                selected_app,
                scroll_y,
                cmd_input,
                always_open,
                ..
            }) => {
                let lay = OpenWithLayout::compute(client.w, client.h);
                if self.ui.is_focused(ID_OPEN_WITH_CMD) {
                    let prev_empty = cmd_input.text.trim().is_empty();
                    match cmd_input.handle_key_ctx(ID_OPEN_WITH_CMD, &mut self.ui, lay.cmd_input, ch)
                    {
                        WidgetEvent::Submitted => {
                            let cmd = cmd_input.text.trim();
                            if !cmd.is_empty() {
                                close_with = Some(DialogResult::OpenWithChosen {
                                    tag: tag.clone(),
                                    path: path.clone(),
                                    handler: FileAssocHandler::Command(String::from(cmd)),
                                    always: *always_open && extension.is_some(),
                                });
                            } else if let Some(idx) = *selected_app {
                                if let Some(row) = apps.get(idx) {
                                    close_with = Some(DialogResult::OpenWithChosen {
                                        tag: tag.clone(),
                                        path: path.clone(),
                                        handler: FileAssocHandler::App(row.app_path.clone()),
                                        always: *always_open && extension.is_some(),
                                    });
                                }
                            }
                        }
                        ev => {
                            dirty = ev.is_dirty();
                            let now_empty = cmd_input.text.trim().is_empty();
                            if prev_empty && !now_empty {
                                *selected_app = None;
                                dirty = true;
                            }
                        }
                    }
                } else {
                    match ch {
                        '\u{2191}' => {
                            if !apps.is_empty() {
                                let next = match *selected_app {
                                    Some(i) if i > 0 => i - 1,
                                    _ => 0,
                                };
                                *selected_app = Some(next);
                                let row_top = (next as i32) * OPEN_WITH_ROW_H;
                                if row_top < *scroll_y {
                                    *scroll_y = row_top;
                                }
                                dirty = true;
                            }
                        }
                        '\u{2193}' => {
                            if !apps.is_empty() {
                                let last = apps.len() - 1;
                                let next = match *selected_app {
                                    Some(i) if i < last => i + 1,
                                    Some(_) => last,
                                    None => 0,
                                };
                                *selected_app = Some(next);
                                let view_h = (lay.list_box.h - 12).max(OPEN_WITH_ROW_H);
                                let row_bot = ((next + 1) as i32) * OPEN_WITH_ROW_H;
                                if row_bot > *scroll_y + view_h {
                                    *scroll_y = (row_bot - view_h).max(0);
                                }
                                dirty = true;
                            }
                        }
                        '\n' => {
                            let cmd = cmd_input.text.trim();
                            if !cmd.is_empty() {
                                close_with = Some(DialogResult::OpenWithChosen {
                                    tag: tag.clone(),
                                    path: path.clone(),
                                    handler: FileAssocHandler::Command(String::from(cmd)),
                                    always: *always_open && extension.is_some(),
                                });
                            } else if let Some(idx) = *selected_app {
                                if let Some(row) = apps.get(idx) {
                                    close_with = Some(DialogResult::OpenWithChosen {
                                        tag: tag.clone(),
                                        path: path.clone(),
                                        handler: FileAssocHandler::App(row.app_path.clone()),
                                        always: *always_open && extension.is_some(),
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(ActiveDialog::DeleteConfirm {
                tag,
                body,
                ok_label,
                total_chips_w,
                scroll_x,
                ..
            }) => {
                let lines = Self::wrap_dialog_lines(body, client.w - 88, 3).len();
                let ok_w = Compositor::measure_text_px(ok_label) + 36;
                let lay = DeleteDialogLayout::compute(client.w, client.h, lines, ok_w);
                let max_sx = (*total_chips_w - lay.strip_inner.w).max(0);
                match ch {
                    '\n' => {
                        close_with = Some(DialogResult::Confirmed { tag: tag.clone() });
                    }
                    '\u{2190}' => {
                        let next = (*scroll_x - 48).clamp(0, max_sx);
                        if next != *scroll_x {
                            *scroll_x = next;
                            dirty = true;
                        }
                    }
                    '\u{2192}' => {
                        let next = (*scroll_x + 48).clamp(0, max_sx);
                        if next != *scroll_x {
                            *scroll_x = next;
                            dirty = true;
                        }
                    }
                    _ => {}
                }
            }
            None => {}
        }

        if let Some(res) = close_with {
            self.begin_close(timer::ticks());
            return (true, Some(res));
        }
        (dirty, None)
    }

    fn take_tag(&self) -> String {
        match &self.active {
            Some(ActiveDialog::Message { tag, .. })
            | Some(ActiveDialog::Confirm { tag, .. })
            | Some(ActiveDialog::Input { tag, .. })
            | Some(ActiveDialog::File { tag, .. })
            | Some(ActiveDialog::ColorPicker { tag, .. })
            | Some(ActiveDialog::AdminAuth { tag, .. })
            | Some(ActiveDialog::Properties { tag, .. })
            | Some(ActiveDialog::OpenWith { tag, .. })
            | Some(ActiveDialog::DeleteConfirm { tag, .. }) => tag.clone(),
            None => String::new(),
        }
    }

    /// Handles mouse events modal-exclusively while a dialog is open.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_mouse(
        &mut self,
        mx: i32,
        my: i32,
        left_pressed: bool,
        left_held: bool,
        left_released: bool,
        scroll_y: i32,
        screen_w: i32,
        screen_h: i32,
    ) -> (bool, Option<DialogResult>) {
        if self.active.is_none() {
            return (false, None);
        }
        let panel = self.panel_rect(screen_w, screen_h);
        let ev = MouseInput {
            x: mx - panel.x,
            y: my - panel.y,
            left_pressed,
            left_held,
            left_released,
            scroll_y,
        };

        self.ui.begin_mouse();
        let mut result: Option<DialogResult> = None;

        match self.active.as_mut() {
            Some(ActiveDialog::Message { tag, .. }) => {
                let ok_r = Rect::new(panel.w - 118, panel.h - 46, 102, BUTTON_HEIGHT);
                if Button::new(ID_BTN_OK, ok_r, "OK", ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Confirmed { tag: tag.clone() });
                }
            }
            Some(ActiveDialog::Confirm { tag, ok_label, .. }) => {
                let cancel_lbl = if tag.starts_with("crash_") {
                    "Close"
                } else {
                    "Cancel"
                };
                let cancel_r = Rect::new(panel.w - 224, panel.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(panel.w - 118, panel.h - 46, 102, BUTTON_HEIGHT);
                if Button::new(ID_BTN_CANCEL, cancel_r, cancel_lbl, ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, ok_r, ok_label, ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Confirmed { tag: tag.clone() });
                }
            }
            Some(ActiveDialog::Input { tag, ok_label, input, .. }) => {
                let in_r = Rect::new(18, 92, panel.w - 36, 32);
                let _ = input.handle_mouse_ctx(ID_INPUT_BOX, &mut self.ui, in_r, ev);

                let cancel_r = Rect::new(panel.w - 224, panel.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(panel.w - 118, panel.h - 46, 102, BUTTON_HEIGHT);
                if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, ok_r, ok_label, ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::SubmittedText {
                        tag: tag.clone(),
                        value: input.text.clone(),
                    });
                }
            }
            Some(ActiveDialog::File {
                tag,
                mode,
                current_dir,
                history,
                places,
                entries,
                visible,
                selected,
                scroll_y,
                hover_row,
                hover_place,
                last_click_idx,
                last_click_tick,
                breadcrumb,
                filename,
                filter_idx,
                filter_open,
                filter_hover,
                ..
            }) => {
                let lay = FileDialogLayout::compute(panel.w, panel.h);
                let pev = if left_pressed {
                    PointerEvent::Down {
                        x: ev.x,
                        y: ev.y,
                        button: 1,
                    }
                } else if left_released {
                    PointerEvent::Up {
                        x: ev.x,
                        y: ev.y,
                        button: 1,
                    }
                } else {
                    PointerEvent::Move { x: ev.x, y: ev.y }
                };

                // 0. Header `×` Close Button
                if Button::new(ID_BTN_CLOSE, lay.header_close, "x", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                } else if *filter_open {
                    // Upward File Type Filter dropdown captures clicks while open
                    let fm = Self::filter_menu_rect(lay.filter_box);
                    let mut nh = None;
                    for i in 0..5 {
                        let ir = Rect::new(fm.x + 5, fm.y + 5 + (i as i32) * 32, fm.w - 10, 30);
                        if ir.contains(ev.x, ev.y) {
                            nh = Some(i);
                            break;
                        }
                    }
                    if nh != *filter_hover {
                        *filter_hover = nh;
                        self.ui.mark_dirty();
                    }
                    if left_pressed {
                        if let Some(ci) = nh {
                            *filter_idx = ci;
                            *visible = Self::filter_visible_entries(entries, *filter_idx);
                            *selected = None;
                            *scroll_y = 0;
                        }
                        *filter_open = false;
                        self.ui.mark_dirty();
                    }
                } else {
                    // 1. Navigation Buttons: Back, Up, New Folder
                    if Button::new(ID_BTN_BACK, lay.btn_back, "", ButtonVariant::Standard)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        if let Some(prev) = history.pop() {
                            Self::navigate_file_dir(
                                current_dir,
                                history,
                                entries,
                                visible,
                                selected,
                                scroll_y,
                                breadcrumb,
                                *filter_idx,
                                &prev,
                                false,
                            );
                        }
                    }
                    if Button::new(ID_BTN_UP, lay.btn_up, "", ButtonVariant::Standard)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        if current_dir != "/" {
                            let t = current_dir.trim_end_matches('/');
                            let parent = match t.rfind('/') {
                                Some(0) | None => String::from("/"),
                                Some(i) => String::from(&t[..i]),
                            };
                            Self::navigate_file_dir(
                                current_dir,
                                history,
                                entries,
                                visible,
                                selected,
                                scroll_y,
                                breadcrumb,
                                *filter_idx,
                                &parent,
                                true,
                            );
                        }
                    }
                    if Button::new(ID_BTN_NEW_FOLDER, lay.btn_new_folder, "", ButtonVariant::Standard)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        let base = crate::i18n::tr("dialog.new_folder", "New Folder");
                        let mut cand = Self::join_path(current_dir, &base);
                        let mut n = 2u32;
                        while fs::dir_exists(&cand) && n < 64 {
                            cand = Self::join_path(current_dir, &format!("{} {}", base, n));
                            n += 1;
                        }
                        if fs::create_dir(&cand).is_ok() {
                            let _ = fs::sync();
                            *entries = Self::load_sorted_dir(current_dir);
                            *visible = Self::filter_visible_entries(entries, *filter_idx);
                            self.ui.mark_dirty();
                        }
                    }

                    // 2. Interactive Breadcrumb / Editable Path Bar
                    match breadcrumb.interact(lay.path_bar, current_dir, pev) {
                        BreadcrumbAction::Clicked(_, target) => {
                            Self::navigate_file_dir(
                                current_dir,
                                history,
                                entries,
                                visible,
                                selected,
                                scroll_y,
                                breadcrumb,
                                *filter_idx,
                                &target,
                                true,
                            );
                            self.ui.mark_dirty();
                        }
                        BreadcrumbAction::EnteredEdit => {
                            self.ui.set_focus(None);
                            self.ui.mark_dirty();
                        }
                        BreadcrumbAction::Redraw | BreadcrumbAction::CancelledEdit => {
                            self.ui.mark_dirty();
                        }
                        _ => {}
                    }

                    // 3. Left Places & Storage Sidebar
                    let mut next_hp = None;
                    if lay.sidebar.contains(ev.x, ev.y) {
                        for i in 0..places.len() {
                            let pr = Self::file_place_rect(lay.sidebar, places, i);
                            if pr.bottom() <= lay.sidebar.bottom() - 4 && pr.contains(ev.x, ev.y) {
                                next_hp = Some(i);
                                break;
                            }
                        }
                    }
                    if next_hp != *hover_place {
                        *hover_place = next_hp;
                        self.ui.mark_dirty();
                    }
                    if left_pressed {
                        if let Some(pi) = next_hp {
                            let target = places[pi].path.clone();
                            let is_st = places[pi].is_storage;
                            if !is_st && !fs::dir_exists(&target) {
                                let _ = fs::create_dir(&target);
                            }
                            Self::navigate_file_dir(
                                current_dir,
                                history,
                                entries,
                                visible,
                                selected,
                                scroll_y,
                                breadcrumb,
                                *filter_idx,
                                &target,
                                true,
                            );
                            self.ui.mark_dirty();
                        }
                    }

                    // 4. Scrollable File List Box (single-click select, double-click open/enter)
                    let inner_list = lay.list_box.inset(6, 6);
                    let total_h = (visible.len() as i32) * FILE_ROW_H;
                    let max_scroll = (total_h - inner_list.h).max(0);
                    if ev.scroll_y != 0 && lay.list_box.contains(ev.x, ev.y) {
                        let next_s = (*scroll_y + ev.scroll_y * 36).clamp(0, max_scroll);
                        if next_s != *scroll_y {
                            *scroll_y = next_s;
                            self.ui.mark_dirty();
                        }
                    }
                    let mut next_hr = None;
                    if inner_list.contains(ev.x, ev.y) {
                        let rel_y = ev.y - inner_list.y + *scroll_y;
                        if rel_y >= 0 {
                            let row = (rel_y / FILE_ROW_H) as usize;
                            if row < visible.len() {
                                next_hr = Some(row);
                            }
                        }
                    }
                    if next_hr != *hover_row {
                        *hover_row = next_hr;
                        self.ui.mark_dirty();
                    }
                    if left_pressed && inner_list.contains(ev.x, ev.y) {
                        self.ui.set_focus(None);
                        if let Some(row) = next_hr {
                            let now = timer::ticks();
                            let is_double = *last_click_idx == Some(row)
                                && now.saturating_sub(*last_click_tick) <= DOUBLE_CLICK_TICKS;
                            *last_click_idx = Some(row);
                            *last_click_tick = now;
                            *selected = Some(row);
                            if let Some(&ent_i) = visible.get(row) {
                                if let Some(ent) = entries.get(ent_i).cloned() {
                                    if ent.kind == VfsNodeKind::Directory {
                                        if is_double {
                                            let next_dir = Self::join_path(current_dir, &ent.name);
                                            Self::navigate_file_dir(
                                                current_dir,
                                                history,
                                                entries,
                                                visible,
                                                selected,
                                                scroll_y,
                                                breadcrumb,
                                                *filter_idx,
                                                &next_dir,
                                                true,
                                            );
                                            *last_click_idx = None;
                                        }
                                    } else {
                                        filename.set_text(&ent.name);
                                        if is_double {
                                            result = Some(DialogResult::SelectedPath {
                                                tag: tag.clone(),
                                                path: Self::join_path(current_dir, &ent.name),
                                            });
                                        }
                                    }
                                }
                            }
                            self.ui.mark_dirty();
                        }
                    }

                    // 5. File Name Input Box
                    let _ = filename.handle_mouse_ctx(ID_INPUT_BOX, &mut self.ui, lay.fn_input, ev);

                    // 6. File Type Filter Pill Toggle
                    if left_pressed && lay.filter_box.contains(ev.x, ev.y) {
                        *filter_open = true;
                        *filter_hover = Some(*filter_idx);
                        self.ui.mark_dirty();
                    }

                    // 7. Cancel & Open / Save Buttons
                    let ok_lbl = if *mode == FileDialogMode::SaveAs {
                        "Save"
                    } else {
                        "Open"
                    };
                    if Button::new(ID_BTN_CANCEL, lay.btn_cancel, "Cancel", ButtonVariant::Standard)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        result = Some(DialogResult::Cancelled { tag: tag.clone() });
                    }
                    if Button::new(ID_BTN_OK, lay.btn_ok, ok_lbl, ButtonVariant::Primary)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        let name = filename.text.trim();
                        if !name.is_empty() {
                            result = Some(DialogResult::SelectedPath {
                                tag: tag.clone(),
                                path: Self::join_path(current_dir, name),
                            });
                        } else if let Some(vis_i) = *selected {
                            if let Some(&ent_i) = visible.get(vis_i) {
                                if let Some(ent) = entries.get(ent_i).cloned() {
                                    if ent.kind == VfsNodeKind::Directory {
                                        let next_dir = Self::join_path(current_dir, &ent.name);
                                        Self::navigate_file_dir(
                                            current_dir,
                                            history,
                                            entries,
                                            visible,
                                            selected,
                                            scroll_y,
                                            breadcrumb,
                                            *filter_idx,
                                            &next_dir,
                                            true,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Some(ActiveDialog::ColorPicker { tag, picker, .. }) => {
                let picker_r = Rect::new(14, 48, panel.w - 28, panel.h - 104);
                let pev = if left_pressed {
                    PointerEvent::Down {
                        x: ev.x,
                        y: ev.y,
                        button: 1,
                    }
                } else if left_released {
                    PointerEvent::Up {
                        x: ev.x,
                        y: ev.y,
                        button: 1,
                    }
                } else {
                    PointerEvent::Move {
                        x: ev.x,
                        y: ev.y,
                    }
                };
                if picker.interact(picker_r, ID_COLOR_PICKER, pev).is_some() {
                    let _ = left_held;
                }

                let cancel_r = Rect::new(panel.w - 224, panel.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(panel.w - 118, panel.h - 46, 102, BUTTON_HEIGHT);
                if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, ok_r, "Select", ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::SelectedColor {
                        tag: tag.clone(),
                        rgb24: picker.rgb24(),
                    });
                }
            }
            Some(ActiveDialog::AdminAuth {
                tag,
                prompt,
                app_name,
                require_password,
                input,
                error_msg,
                ..
            }) => {
                if *require_password {
                    let in_y = Self::admin_input_y(prompt, app_name, panel.w);
                    let in_r = Rect::new(18, in_y, panel.w - 36, 34);
                    let _ = input.handle_mouse_ctx(ID_INPUT_BOX, &mut self.ui, in_r, ev);
                }

                let cancel_r = Rect::new(panel.w - 224, panel.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(panel.w - 118, panel.h - 46, 102, BUTTON_HEIGHT);
                if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, ok_r, "Allow", ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    if *require_password {
                        if crate::security::elevate(&input.text).is_ok() {
                            result = Some(DialogResult::AdminAuthenticated { tag: tag.clone() });
                        } else {
                            *error_msg = Some(crate::i18n::tr(
                                "uac.denied",
                                "Incorrect administrator password.",
                            ));
                            input.set_text("");
                        }
                    } else {
                        let _ = crate::security::elevate_confirmed();
                        result = Some(DialogResult::AdminAuthenticated { tag: tag.clone() });
                    }
                }
            }
            Some(ActiveDialog::Properties {
                tag,
                path,
                kind,
                initial_mode,
                mode,
                can_chmod,
                active_tab,
                copied_tick,
                applied_changes,
                saved_tick,
                hover_bit,
                error_msg,
                ..
            }) => {
                let close_r = Rect::new(panel.w - 38, 6, 28, 24);
                let tab_r = Rect::new(16, 46, panel.w - 32, 34);

                if Button::new(ID_BTN_CLOSE, close_r, "x", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(if *applied_changes {
                        DialogResult::Confirmed { tag: tag.clone() }
                    } else {
                        DialogResult::Cancelled { tag: tag.clone() }
                    });
                } else {
                    if let Some(next_tab) =
                        SegmentedControl::new(ID_PROPS_TAB_BASE, 2).handle_mouse(&mut self.ui, tab_r, ev)
                    {
                        if next_tab != *active_tab {
                            *active_tab = next_tab;
                            *hover_bit = None;
                            self.ui.mark_dirty();
                        }
                    }

                    if *active_tab == 0 {
                        let copy_r = Rect::new(panel.w - 148, 161, 120, 26);
                        if Button::new(ID_BTN_COPY_PATH, copy_r, "Copy Path", ButtonVariant::Standard)
                            .handle_mouse(&mut self.ui, ev)
                            == WidgetEvent::Clicked
                        {
                            crate::ui::bridge::clipboard_copy(path);
                            *copied_tick = Some(timer::ticks());
                            self.ui.mark_dirty();
                        }
                    } else {
                        let perm_y = 224;
                        let mut next_hb = None;
                        if *can_chmod {
                            for row in 0..3 {
                                for col in 0..3 {
                                    let cr = props_chip_rect(panel.w, perm_y, row, col);
                                    if cr.contains(ev.x, ev.y) {
                                        next_hb = Some(props_bit_for(row, col));
                                        break;
                                    }
                                }
                                if next_hb.is_some() {
                                    break;
                                }
                            }
                        }
                        if next_hb != *hover_bit {
                            *hover_bit = next_hb;
                            self.ui.mark_dirty();
                        }
                        if left_pressed {
                            if let Some(bit) = next_hb {
                                *mode ^= bit;
                                *saved_tick = None;
                                *error_msg = None;
                                self.ui.mark_dirty();
                            }
                        }
                        if *can_chmod {
                            let presets = props_presets_for(*kind);
                            for (idx, (pmode, _, _)) in presets.iter().enumerate() {
                                let pr = props_preset_rect(panel.w, perm_y, idx);
                                if Button::new(
                                    ID_PERM_PRESET_BASE + idx as WidgetId,
                                    pr,
                                    "",
                                    ButtonVariant::Standard,
                                )
                                .handle_mouse(&mut self.ui, ev)
                                    == WidgetEvent::Clicked
                                {
                                    *mode = *pmode;
                                    *saved_tick = None;
                                    *error_msg = None;
                                    self.ui.mark_dirty();
                                }
                            }
                        }
                    }

                    let cancel_r = Rect::new(panel.w - 224, panel.h - 48, 98, 36);
                    let ok_r = Rect::new(panel.w - 118, panel.h - 48, 102, 36);
                    if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Standard)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        result = Some(if *applied_changes {
                            DialogResult::Confirmed { tag: tag.clone() }
                        } else {
                            DialogResult::Cancelled { tag: tag.clone() }
                        });
                    }
                    if Button::new(ID_BTN_OK, ok_r, "Apply", ButtonVariant::Primary)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        if *can_chmod && *mode != *initial_mode {
                            match fs::chmod(path, *mode) {
                                Ok(()) => {
                                    let _ = fs::sync();
                                    *initial_mode = *mode;
                                    *applied_changes = true;
                                    *saved_tick = Some(timer::ticks());
                                    *error_msg = None;
                                    self.ui.mark_dirty();
                                }
                                Err(e) => {
                                    *error_msg = Some(String::from(e));
                                    *saved_tick = None;
                                    self.ui.mark_dirty();
                                }
                            }
                        } else {
                            result = Some(DialogResult::Confirmed { tag: tag.clone() });
                        }
                    }
                }
            }
            Some(ActiveDialog::OpenWith {
                    tag,
                    path,
                    extension,
                    apps,
                    selected_app,
                    scroll_y,
                    hover_row,
                    last_click_idx,
                    last_click_tick,
                    cmd_input,
                    always_open,
                    ..
                }) => {
                    let lay = OpenWithLayout::compute(panel.w, panel.h);
                    if Button::new(ID_BTN_CLOSE, lay.header_close, "", ButtonVariant::Subtle)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        result = Some(DialogResult::Cancelled { tag: tag.clone() });
                    }

                    // Scrollable application list hit-testing & mouse wheel
                    let inner_list = lay.list_box.inset(6, 6);
                    let total_h = (apps.len() as i32) * OPEN_WITH_ROW_H;
                    let max_scroll = (total_h - inner_list.h).max(0);
                    if ev.scroll_y != 0 && lay.list_box.contains(ev.x, ev.y) {
                        let next_s = (*scroll_y + ev.scroll_y * 36).clamp(0, max_scroll);
                        if next_s != *scroll_y {
                            *scroll_y = next_s;
                            self.ui.mark_dirty();
                        }
                    }
                    let mut next_hov = None;
                    if inner_list.contains(ev.x, ev.y) {
                        let rel_y = ev.y - inner_list.y + *scroll_y;
                        if rel_y >= 0 {
                            let idx = (rel_y / OPEN_WITH_ROW_H) as usize;
                            if idx < apps.len() {
                                next_hov = Some(idx);
                                if ev.left_pressed {
                                    let now = timer::ticks();
                                    let is_dbl = *last_click_idx == Some(idx)
                                        && now.saturating_sub(*last_click_tick)
                                            <= DOUBLE_CLICK_TICKS;
                                    *last_click_idx = Some(idx);
                                    *last_click_tick = now;
                                    *selected_app = Some(idx);
                                    if !cmd_input.text.is_empty() {
                                        cmd_input.text.clear();
                                        cmd_input.cursor = 0;
                                    }
                                    self.ui.set_focus(None);
                                    self.ui.mark_dirty();
                                    if is_dbl {
                                        if let Some(row) = apps.get(idx) {
                                            result = Some(DialogResult::OpenWithChosen {
                                                tag: tag.clone(),
                                                path: path.clone(),
                                                handler: FileAssocHandler::App(
                                                    row.app_path.clone(),
                                                ),
                                                always: *always_open && extension.is_some(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if *hover_row != next_hov {
                        *hover_row = next_hov;
                        self.ui.mark_dirty();
                    }

                    // Optional terminal command text input
                    let _ = cmd_input.handle_mouse_ctx(
                        ID_OPEN_WITH_CMD,
                        &mut self.ui,
                        lay.cmd_input,
                        ev,
                    );

                    // "Always open this extension" checkbox (disabled when file has no extension)
                    if extension.is_some() {
                        if lay.always_cb.contains(ev.x, ev.y) {
                            self.ui.note_hover(ID_OPEN_WITH_ALWAYS);
                            if ev.left_pressed {
                                self.ui.pressed = Some(ID_OPEN_WITH_ALWAYS);
                                self.ui.set_focus(None);
                                self.ui.mark_dirty();
                            } else if ev.left_released
                                && self.ui.is_pressed(ID_OPEN_WITH_ALWAYS)
                            {
                                *always_open = !*always_open;
                                self.ui.pressed = None;
                                self.ui.mark_dirty();
                            }
                        }
                    }

                    // Footer Cancel / Open buttons
                    let can_open = !cmd_input.text.trim().is_empty()
                        || selected_app.map(|i| i < apps.len()).unwrap_or(false);
                    if Button::new(ID_BTN_CANCEL, lay.btn_cancel, "Cancel", ButtonVariant::Standard)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        result = Some(DialogResult::Cancelled { tag: tag.clone() });
                    }
                    if Button::new(ID_BTN_OK, lay.btn_open, "Open", ButtonVariant::Primary)
                        .disabled(!can_open)
                        .handle_mouse(&mut self.ui, ev)
                        == WidgetEvent::Clicked
                    {
                        let cmd = cmd_input.text.trim();
                        if !cmd.is_empty() {
                            result = Some(DialogResult::OpenWithChosen {
                                tag: tag.clone(),
                                path: path.clone(),
                                handler: FileAssocHandler::Command(String::from(cmd)),
                                always: *always_open && extension.is_some(),
                            });
                        } else if let Some(idx) = *selected_app {
                            if let Some(row) = apps.get(idx) {
                                result = Some(DialogResult::OpenWithChosen {
                                    tag: tag.clone(),
                                    path: path.clone(),
                                    handler: FileAssocHandler::App(row.app_path.clone()),
                                    always: *always_open && extension.is_some(),
                                });
                            }
                        }
                    }
            }
            Some(ActiveDialog::DeleteConfirm {
                tag,
                body,
                ok_label,
                total_chips_w,
                scroll_x,
                dragging_bar,
                drag_anchor_x,
                drag_start_scroll,
                ..
            }) => {
                let lines = Self::wrap_dialog_lines(body, panel.w - 88, 3).len();
                let ok_w = Compositor::measure_text_px(ok_label) + 36;
                let lay = DeleteDialogLayout::compute(panel.w, panel.h, lines, ok_w);
                let max_sx = (*total_chips_w - lay.strip_inner.w).max(0);

                if ev.scroll_y != 0 && lay.strip_box.contains(ev.x, ev.y) && max_sx > 0 {
                    let next = (*scroll_x + ev.scroll_y * 48).clamp(0, max_sx);
                    if next != *scroll_x {
                        *scroll_x = next;
                        self.ui.mark_dirty();
                    }
                }

                // Horizontal scrollbar track/thumb drag interaction
                if max_sx > 0 {
                    let track_hit = Rect::new(
                        lay.scroll_track.x,
                        lay.scroll_track.y - 6,
                        lay.scroll_track.w,
                        lay.scroll_track.h + 12,
                    );
                    let thumb_w = ((lay.scroll_track.w as i64 * lay.strip_inner.w as i64)
                        / (*total_chips_w).max(1) as i64)
                        .clamp(32, lay.scroll_track.w as i64) as i32;
                    let avail = (lay.scroll_track.w - thumb_w).max(1);
                    if ev.left_pressed && track_hit.contains(ev.x, ev.y) {
                        *dragging_bar = true;
                        *drag_anchor_x = ev.x;
                        let tx = lay.scroll_track.x
                            + ((*scroll_x as i64 * avail as i64) / max_sx as i64) as i32;
                        if ev.x < tx || ev.x > tx + thumb_w {
                            let target_tx = (ev.x - lay.scroll_track.x - thumb_w / 2).clamp(0, avail);
                            *scroll_x = ((target_tx as i64 * max_sx as i64) / avail as i64) as i32;
                        }
                        *drag_start_scroll = *scroll_x;
                        self.ui.mark_dirty();
                    } else if *dragging_bar && ev.left_held {
                        let dx = ev.x - *drag_anchor_x;
                        let ds = ((dx as i64 * max_sx as i64) / avail as i64) as i32;
                        let next = (*drag_start_scroll + ds).clamp(0, max_sx);
                        if next != *scroll_x {
                            *scroll_x = next;
                            self.ui.mark_dirty();
                        }
                    } else if ev.left_released && *dragging_bar {
                        *dragging_bar = false;
                        self.ui.mark_dirty();
                    }
                } else {
                    *dragging_bar = false;
                }

                if Button::new(ID_BTN_CANCEL, lay.btn_cancel, "Cancel", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, lay.btn_delete, ok_label, ButtonVariant::Danger)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Confirmed { tag: tag.clone() });
                }
            }
            None => {}
        }

        let dirty = self.ui.end_mouse(left_released);
        if result.is_some() {
            self.begin_close(timer::ticks());
            return (true, result);
        }
        (dirty, None)
    }

    /// Renders the animated modal scrim + frosted-glass dialog window (`Layer 5`)
    /// directly through the unified `artan_ui` component toolkit.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, tick: u64) {
        let Some(dlg) = self.active.as_ref().or(self.closing.as_ref()) else {
            return;
        };
        let op_i32 = self.reveal.value(tick).clamp(0, 255);
        if op_i32 <= 4 {
            return;
        }
        let op = op_i32 as u8;

        let sw = comp.width();
        let sh = comp.height();
        let ui_theme = to_ui_theme(theme);
        let mut painter = KernelPainter(comp);

        draw_dialog_scrim(&mut painter, &ui_theme, op);

        let base = Self::panel_rect_for(Some(dlg), sw, sh);
        let slide_y = ((255 - op_i32) * 14) / 255;
        let p = Rect::new(base.x, base.y + slide_y, base.w, base.h);

        let (icon_id, badge_col, title) = match dlg {
            ActiveDialog::Message { tone, title, .. }
            | ActiveDialog::Confirm { tone, title, .. }
            | ActiveDialog::Input { tone, title, .. } => {
                let col = match tone {
                    DialogTone::Error => ui_theme.danger_red,
                    DialogTone::Warning => ui_theme.warn_amber,
                    _ => ui_theme.accent,
                };
                (tone.icon(), col, title.as_str())
            }
            ActiveDialog::File { title, .. } => (IconId::Folder, ui_theme.accent, title.as_str()),
            ActiveDialog::ColorPicker { title, .. } => {
                (IconId::Palette, ui_theme.accent, title.as_str())
            }
            ActiveDialog::AdminAuth { title, .. } => {
                (IconId::ShieldAdmin, ui_theme.warn_amber, title.as_str())
            }
            ActiveDialog::Properties { title, icon, .. } => (*icon, ui_theme.accent, title.as_str()),
            ActiveDialog::OpenWith { title, .. } => {
                (IconId::ExternalOpen, ui_theme.accent, title.as_str())
            }
            ActiveDialog::DeleteConfirm { title, .. } => {
                (IconId::Trash, ui_theme.danger_red, title.as_str())
            }
        };

        draw_dialog_shell(
            &mut painter,
            &ui_theme,
            p,
            icon_id,
            badge_col,
            title,
            matches!(
                dlg,
                ActiveDialog::File { .. }
                    | ActiveDialog::Properties { .. }
                    | ActiveDialog::OpenWith { .. }
            ),
            op,
        );

        match dlg {
            ActiveDialog::Message { body, .. } => {
                if op >= 72 {
                    let wrapped = Self::wrap_dialog_lines(body, p.w - 84, 6);
                    let mut vs = Layout::new(
                        LayoutDirection::Vertical,
                        Rect::new(66, 42, p.w - 84, p.h - 92),
                        4,
                    );
                    for line in &wrapped {
                        Label::new(vs.next(20), line)
                            .tone(TextTone::Muted)
                            .render(&mut painter, &ui_theme, p.x, p.y);
                    }
                }
                let ok_r = Rect::new(p.w - 118, p.h - 46, 102, BUTTON_HEIGHT);
                let ok_txt = crate::i18n::tr("common.ok", "OK");
                Button::new(ID_BTN_OK, ok_r, &ok_txt, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::Confirm {
                tag,
                tone,
                body,
                ok_label,
                ..
            } => {
                if op >= 72 {
                    let wrapped = Self::wrap_dialog_lines(body, p.w - 84, 6);
                    let mut vs = Layout::vertical(Rect::new(66, 42, p.w - 84, p.h - 96), 4);
                    for line in &wrapped {
                        Label::new(vs.next(20), line)
                            .tone(TextTone::Muted)
                            .render(&mut painter, &ui_theme, p.x, p.y);
                    }
                }
                let cancel_lbl = if tag.starts_with("crash_") {
                    crate::i18n::tr("common.close", "Close")
                } else {
                    crate::i18n::tr("common.cancel", "Cancel")
                };
                let cancel_r = Rect::new(p.w - 224, p.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(p.w - 118, p.h - 46, 102, BUTTON_HEIGHT);
                let ok_var = if tag.starts_with("crash_") {
                    ButtonVariant::Primary
                } else if matches!(tone, DialogTone::Error | DialogTone::Warning) {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                };
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_lbl, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, ok_label, ok_var)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::Input {
                prompt,
                ok_label,
                input,
                ..
            } => {
                if op >= 72 {
                    Label::new(Rect::new(66, 42, p.w - 84, 24), prompt)
                        .tone(TextTone::Muted)
                        .render(&mut painter, &ui_theme, p.x, p.y);
                    let in_r = Rect::new(18, 92, p.w - 36, 32);
                    input.render_ctx(
                        ID_INPUT_BOX,
                        &mut painter,
                        &ui_theme,
                        &self.ui,
                        in_r,
                        p.x,
                        p.y,
                        true,
                        tick,
                    );
                }
                let cancel_r = Rect::new(p.w - 224, p.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(p.w - 118, p.h - 46, 102, BUTTON_HEIGHT);
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, ok_label, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::File {
                mode,
                current_dir,
                history,
                places,
                entries,
                visible,
                selected,
                scroll_y,
                hover_row,
                hover_place,
                breadcrumb,
                filename,
                filter_idx,
                filter_open,
                filter_hover,
                ..
            } => {
                // Crisp signature cyan/accent rim glow around the File Dialog shell
                painter.stroke_rounded_rect(
                    p,
                    14,
                    ui_theme.accent.with_alpha(modulate_alpha(155, op)),
                );

                let lay = FileDialogLayout::compute(p.w, p.h);

                // Header `×` Close Button
                let close_r = lay.header_close.offset(p.x, p.y);
                let close_hov = self.ui.is_hovered(ID_BTN_CLOSE);
                if close_hov {
                    painter.fill_rounded_rect(
                        close_r,
                        7,
                        ui_theme.danger_red.with_alpha(modulate_alpha(180, op)),
                    );
                }
                draw_outline_icon(
                    &mut painter,
                    IconId::Close,
                    close_r.x + (close_r.w - 14) / 2,
                    close_r.y + (close_r.h - 14) / 2,
                    14,
                    if close_hov {
                        Color::rgb(255, 255, 255)
                    } else {
                        ui_theme.text_muted
                    },
                    op,
                );

                if op >= 72 {
                    let recessed_bg = if ui_theme.is_light {
                        Color::rgb(248, 250, 254).with_alpha(modulate_alpha(205, op))
                    } else {
                        ui_theme.bg.mix(ui_theme.surface, 70).with_alpha(modulate_alpha(170, op))
                    };
                    let recessed_rim = if ui_theme.is_light {
                        ui_theme.border.with_alpha(modulate_alpha(110, op))
                    } else {
                        Color::rgba(255, 255, 255, modulate_alpha(30, op))
                    };

                    // 1. Left Places & Storage Sidebar Card
                    let sb = lay.sidebar.offset(p.x, p.y);
                    painter.fill_rounded_rect(sb, 12, recessed_bg);
                    painter.stroke_rounded_rect(sb, 12, recessed_rim);

                    let places_hdr = crate::i18n::tr("dialog.places", "Places");
                    painter.draw_text_px(
                        sb.x + 12,
                        sb.y + 10,
                        &places_hdr,
                        ui_theme.text_muted,
                        12,
                        sb.w - 24,
                    );

                    let mut drew_storage_hdr = false;
                    for (i, pl) in places.iter().enumerate() {
                        let pr = Self::file_place_rect(lay.sidebar, places, i).offset(p.x, p.y);
                        if pr.bottom() > sb.bottom() - 4 {
                            break;
                        }
                        if pl.is_storage && !drew_storage_hdr {
                            drew_storage_hdr = true;
                            painter.fill_rect(
                                Rect::new(sb.x + 12, pr.y - 24, (sb.w - 24).max(8), 1),
                                recessed_rim,
                            );
                            let st_hdr = crate::i18n::tr("dialog.storage", "Storage");
                            painter.draw_text_px(
                                sb.x + 12,
                                pr.y - 18,
                                &st_hdr,
                                ui_theme.text_muted,
                                12,
                                sb.w - 24,
                            );
                        }
                        let active_pl = current_dir.eq_ignore_ascii_case(&pl.path);
                        let hov_pl = *hover_place == Some(i);
                        if active_pl {
                            painter.fill_rounded_rect(
                                pr,
                                8,
                                ui_theme.accent.with_alpha(if ui_theme.is_light { 36 } else { 48 }),
                            );
                            painter.fill_rounded_rect(
                                Rect::new(pr.x + 2, pr.y + 6, 3, pr.h - 12),
                                2,
                                ui_theme.accent,
                            );
                        } else if hov_pl {
                            painter.fill_rounded_rect(
                                pr,
                                8,
                                if ui_theme.is_light {
                                    Color::rgba(0, 0, 0, 14)
                                } else {
                                    Color::rgba(255, 255, 255, 18)
                                },
                            );
                        }
                        let ic_col = if active_pl {
                            ui_theme.accent
                        } else {
                            ui_theme.text_primary.mix(ui_theme.text_muted, 65)
                        };
                        draw_outline_icon(
                            &mut painter,
                            pl.icon,
                            pr.x + 10,
                            pr.y + (pr.h - 15) / 2,
                            15,
                            ic_col,
                            op,
                        );
                        painter.draw_text_px(
                            pr.x + 32,
                            pr.y + (pr.h - 14) / 2,
                            &pl.label,
                            if active_pl {
                                ui_theme.text_primary
                            } else {
                                ui_theme.text_primary.mix(ui_theme.text_muted, 40)
                            },
                            13,
                            (pr.w - 38).max(20),
                        );
                    }

                    // 2. Navigation Toolbar Buttons (Back, Up, New Folder)
                    let nav_specs = [
                        (lay.btn_back, ID_BTN_BACK, IconId::ChevronLeft, !history.is_empty()),
                        (lay.btn_up, ID_BTN_UP, IconId::ChevronUp, current_dir != "/"),
                        (lay.btn_new_folder, ID_BTN_NEW_FOLDER, IconId::FolderPlus, true),
                    ];
                    for (br_local, wid, ic, enabled) in nav_specs {
                        let br = br_local.offset(p.x, p.y);
                        let hov = enabled && self.ui.is_hovered(wid);
                        let bg = if hov {
                            ui_theme.accent.with_alpha(if ui_theme.is_light { 38 } else { 50 })
                        } else {
                            recessed_bg
                        };
                        painter.fill_rounded_rect(br, 9, bg);
                        painter.stroke_rounded_rect(
                            br,
                            9,
                            if hov {
                                ui_theme.accent.with_alpha(150)
                            } else {
                                recessed_rim
                            },
                        );
                        let col = if !enabled {
                            ui_theme.text_muted.with_alpha(95)
                        } else if hov {
                            ui_theme.accent
                        } else {
                            ui_theme.text_primary
                        };
                        draw_outline_icon(
                            &mut painter,
                            ic,
                            br.x + (br.w - 16) / 2,
                            br.y + (br.h - 16) / 2,
                            16,
                            col,
                            op,
                        );
                    }

                    // 3. Interactive Breadcrumb / Path Bar
                    let pb = lay.path_bar.offset(p.x, p.y);
                    let m = crate::drivers::mouse::state();
                    breadcrumb.draw(&mut painter, &ui_theme, pb, m.x, m.y);

                    // 4. Scrollable File List Container
                    let lb = lay.list_box.offset(p.x, p.y);
                    painter.fill_rounded_rect(lb, 12, recessed_bg);
                    painter.stroke_rounded_rect(lb, 12, recessed_rim);

                    let inner = lb.inset(6, 6);
                    painter.set_clip(Some(inner));
                    if visible.is_empty() {
                        let empty_s = crate::i18n::tr("dialog.empty_folder", "This folder is empty");
                        painter.draw_text_centered(inner, &empty_s, ui_theme.text_muted, 1);
                    } else {
                        for (vis_i, &ent_i) in visible.iter().enumerate() {
                            let ry = inner.y + (vis_i as i32) * FILE_ROW_H - *scroll_y;
                            if ry + FILE_ROW_H < inner.y || ry > inner.bottom() {
                                continue;
                            }
                            let rr = Rect::new(inner.x, ry + 1, (inner.w - 8).max(40), FILE_ROW_H - 2);
                            let is_sel = *selected == Some(vis_i);
                            let is_hov = *hover_row == Some(vis_i);
                            if is_sel {
                                painter.fill_rounded_rect(
                                    rr,
                                    8,
                                    ui_theme.accent.with_alpha(if ui_theme.is_light { 42 } else { 58 }),
                                );
                                painter.stroke_rounded_rect(
                                    rr,
                                    8,
                                    ui_theme.accent.with_alpha(150),
                                );
                            } else if is_hov {
                                painter.fill_rounded_rect(
                                    rr,
                                    8,
                                    if ui_theme.is_light {
                                        Color::rgba(0, 0, 0, 12)
                                    } else {
                                        Color::rgba(255, 255, 255, 16)
                                    },
                                );
                            }
                            if let Some(ent) = entries.get(ent_i) {
                                let ic = icon_for_vfs_entry(ent);
                                if ent.kind == VfsNodeKind::Directory {
                                    draw_icon(
                                        &mut painter,
                                        &ui_theme,
                                        IconId::Folder,
                                        rr.x + 10,
                                        rr.y + (rr.h - 18) / 2,
                                        18,
                                        op,
                                    );
                                } else {
                                    draw_outline_icon(
                                        &mut painter,
                                        ic,
                                        rr.x + 11,
                                        rr.y + (rr.h - 16) / 2,
                                        16,
                                        if is_sel {
                                            ui_theme.accent
                                        } else {
                                            ui_theme.text_primary.mix(ui_theme.text_muted, 60)
                                        },
                                        op,
                                    );
                                }
                                let meta = if ent.kind == VfsNodeKind::Directory {
                                    crate::i18n::tr("dialog.folder_type", "Folder")
                                } else {
                                    format_file_size(ent.size as u64)
                                };
                                let meta_w = Compositor::measure_text_px(&meta) + 16;
                                painter.draw_text(
                                    rr.x + 36,
                                    rr.y + (rr.h - 16) / 2,
                                    &ent.name,
                                    ui_theme.text_primary,
                                    (rr.w - 40 - meta_w).max(40),
                                );
                                painter.draw_text_right(
                                    rr,
                                    &meta,
                                    ui_theme.text_muted,
                                    1,
                                    10,
                                );
                            }
                        }
                    }
                    painter.set_clip(None);

                    // Thin scrollbar indicator when content overflows
                    let total_h = (visible.len() as i32) * FILE_ROW_H;
                    if total_h > inner.h {
                        let track_h = inner.h;
                        let thumb_h = ((track_h as i64 * track_h as i64) / total_h.max(1) as i64)
                            .clamp(24, track_h as i64) as i32;
                        let max_s = (total_h - inner.h).max(1);
                        let ty = inner.y
                            + ((*scroll_y as i64 * (track_h - thumb_h) as i64) / max_s as i64)
                                as i32;
                        painter.fill_rounded_rect(
                            Rect::new(lb.right() - 8, ty, 4, thumb_h),
                            2,
                            ui_theme.text_muted.with_alpha(110),
                        );
                    }

                    // 5. `File Name:` Label & Input Field
                    let fn_lbl = crate::i18n::tr("dialog.file_name_lbl", "File Name:");
                    let fl = lay.fn_label.offset(p.x, p.y);
                    painter.draw_text(
                        fl.x,
                        fl.y + (fl.h - 16) / 2,
                        &fn_lbl,
                        ui_theme.text_muted,
                        fl.w,
                    );
                    filename.render_ctx(
                        ID_INPUT_BOX,
                        &mut painter,
                        &ui_theme,
                        &self.ui,
                        lay.fn_input,
                        p.x,
                        p.y,
                        true,
                        tick,
                    );

                    // 6. File Type Filter Dropdown Pill
                    let fb = lay.filter_box.offset(p.x, p.y);
                    painter.fill_rounded_rect(fb, 10, recessed_bg);
                    painter.stroke_rounded_rect(
                        fb,
                        10,
                        if *filter_open {
                            ui_theme.accent.with_alpha(190)
                        } else {
                            recessed_rim
                        },
                    );
                    let f_lbl = file_filter_label(*filter_idx);
                    painter.draw_text_px(
                        fb.x + 12,
                        fb.y + (fb.h - 14) / 2,
                        &f_lbl,
                        ui_theme.text_primary.mix(ui_theme.text_muted, 30),
                        13,
                        (fb.w - 38).max(40),
                    );
                    draw_outline_icon(
                        &mut painter,
                        IconId::ChevronDown,
                        fb.right() - 24,
                        fb.y + (fb.h - 14) / 2,
                        14,
                        ui_theme.text_muted,
                        op,
                    );
                }

                // 7. Cancel & Open / Save Buttons
                let ok_lbl = if *mode == FileDialogMode::SaveAs {
                    crate::i18n::tr("common.save", "Save")
                } else {
                    crate::i18n::tr("common.open", "Open")
                };
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                Button::new(ID_BTN_CANCEL, lay.btn_cancel, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, lay.btn_ok, &ok_lbl, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);

                // 8. Upward File Type Filter Dropdown Popup (rendered last, on top of list)
                if *filter_open && op >= 72 {
                    let fm = Self::filter_menu_rect(lay.filter_box).offset(p.x, p.y);
                    painter.draw_soft_shadow(fm, 10, 8, modulate_alpha(ui_theme.shadow_focused, op));
                    painter.draw_glass_rect(
                        fm,
                        10,
                        ui_theme.surface,
                        ui_theme.border,
                        op,
                        ui_theme.is_light,
                    );
                    for i in 0..5 {
                        let ir = Rect::new(fm.x + 5, fm.y + 5 + (i as i32) * 32, fm.w - 10, 30);
                        let is_cur = *filter_idx == i;
                        let is_hov = *filter_hover == Some(i);
                        if is_hov || is_cur {
                            painter.fill_rounded_rect(
                                ir,
                                7,
                                ui_theme.accent.with_alpha(if is_hov { 56 } else { 32 }),
                            );
                        }
                        let lbl = file_filter_label(i);
                        painter.draw_text_px(
                            ir.x + 10,
                            ir.y + (ir.h - 14) / 2,
                            &lbl,
                            if is_cur {
                                ui_theme.accent
                            } else {
                                ui_theme.text_primary
                            },
                            13,
                            (ir.w - 20).max(40),
                        );
                    }
                }
            }
            ActiveDialog::ColorPicker { picker, .. } => {
                if op >= 72 {
                    let picker_r = Rect::new(p.x + 14, p.y + 48, p.w - 28, p.h - 104);
                    picker.draw(&mut painter, &ui_theme, picker_r);
                }
                let cancel_r = Rect::new(p.w - 224, p.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(p.w - 118, p.h - 46, 102, BUTTON_HEIGHT);
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                let ok_txt = crate::i18n::tr("common.select", "Select");
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, &ok_txt, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::AdminAuth {
                prompt,
                app_name,
                require_password,
                input,
                error_msg,
                ..
            } => {
                if op >= 72 {
                    let show_app = !app_name.is_empty() && !prompt.contains(app_name.as_str());
                    if *require_password {
                        let wrapped = Self::wrap_dialog_lines(prompt, p.w - 84, 4);
                        let mut cy = 42;
                        for line in &wrapped {
                            Label::new(Rect::new(66, cy, p.w - 84, 20), line)
                                .tone(TextTone::Muted)
                                .render(&mut painter, &ui_theme, p.x, p.y);
                            cy += 20;
                        }
                        if show_app {
                            Label::new(Rect::new(18, cy + 8, p.w - 36, 22), app_name)
                                .tone(TextTone::Accent)
                                .render(&mut painter, &ui_theme, p.x, p.y);
                        }
                        let in_y = Self::admin_input_y(prompt, app_name, p.w);
                        let in_r = Rect::new(18, in_y, p.w - 36, 34);
                        input.render_ctx(
                            ID_INPUT_BOX,
                            &mut painter,
                            &ui_theme,
                            &self.ui,
                            in_r,
                            p.x,
                            p.y,
                            true,
                            tick,
                        );
                        if let Some(err) = error_msg {
                            Label::new(Rect::new(18, in_y + 40, p.w - 36, 22), err)
                                .tone(TextTone::Danger)
                                .render(&mut painter, &ui_theme, p.x, p.y);
                        }
                    } else {
                        let wrapped = Self::wrap_dialog_lines(prompt, p.w - 84, 6);
                        let mut vs = Layout::vertical(Rect::new(66, 42, p.w - 84, p.h - 96), 3);
                        for line in &wrapped {
                            Label::new(vs.next(20), line)
                                .tone(TextTone::Muted)
                                .render(&mut painter, &ui_theme, p.x, p.y);
                        }
                        if show_app {
                            Label::new(vs.next(20), app_name)
                                .tone(TextTone::Accent)
                                .render(&mut painter, &ui_theme, p.x, p.y);
                        }
                    }
                }
                let cancel_r = Rect::new(p.w - 224, p.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(p.w - 118, p.h - 46, 102, BUTTON_HEIGHT);
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                let ok_txt = crate::i18n::tr("uac.allow", "Allow");
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, &ok_txt, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::Properties {
                path,
                name,
                parent_dir,
                kind,
                icon,
                size,
                item_count,
                fs_name,
                uid,
                gid,
                owner_name,
                group_name,
                inode,
                shortcut_target,
                shortcut_app_id,
                symlink_target,
                initial_mode,
                mode,
                can_chmod,
                active_tab,
                copied_tick,
                saved_tick,
                hover_bit,
                error_msg,
                ..
            } => {
                painter.stroke_rounded_rect(
                    p,
                    14,
                    ui_theme.accent.with_alpha(modulate_alpha(150, op)),
                );
                let close_r = Rect::new(p.x + p.w - 38, p.y + 6, 28, 24);
                let close_hov = self.ui.is_hovered(ID_BTN_CLOSE);
                if close_hov {
                    painter.fill_rounded_rect(
                        close_r,
                        7,
                        ui_theme.danger_red.with_alpha(modulate_alpha(180, op)),
                    );
                }
                draw_outline_icon(
                    &mut painter,
                    IconId::Close,
                    close_r.x + (close_r.w - 14) / 2,
                    close_r.y + (close_r.h - 14) / 2,
                    14,
                    if close_hov {
                        Color::rgb(255, 255, 255)
                    } else {
                        ui_theme.text_muted
                    },
                    op,
                );

                // Top Grouped-Button Segmented Control ("General" | "Permissions")
                let tab_gen = crate::i18n::tr("dialog.props.tab_general", "General");
                let tab_perm = crate::i18n::tr("dialog.props.tab_permissions", "Permissions");
                let tab_r = Rect::new(16, 46, p.w - 32, 34);
                SegmentedControl::new(ID_PROPS_TAB_BASE, 2).render_animated(
                    &mut painter,
                    &ui_theme,
                    &self.ui,
                    p.x,
                    p.y,
                    tab_r,
                    &[tab_gen.as_str(), tab_perm.as_str()],
                    Some(*active_tab),
                    op,
                    tick,
                );

                if op >= 72 {
                    let card_bg = if ui_theme.is_light {
                        Color::rgb(248, 250, 254).with_alpha(modulate_alpha(205, op))
                    } else {
                        ui_theme.bg.mix(ui_theme.surface, 70).with_alpha(modulate_alpha(168, op))
                    };
                    let card_rim = if ui_theme.is_light {
                        ui_theme.border.with_alpha(modulate_alpha(110, op))
                    } else {
                        Color::rgba(255, 255, 255, modulate_alpha(30, op))
                    };
                    let row_div = if ui_theme.is_light {
                        ui_theme.border.with_alpha(modulate_alpha(52, op))
                    } else {
                        Color::rgba(255, 255, 255, modulate_alpha(18, op))
                    };

                    let kind_lbl = if shortcut_target.is_some() {
                        crate::i18n::tr("dialog.props.type_shortcut", "Artan Shortcut (.artcut)")
                    } else {
                        match *kind {
                            VfsNodeKind::Directory => {
                                crate::i18n::tr("dialog.props.type_folder", "Folder")
                            }
                            VfsNodeKind::Symlink => {
                                crate::i18n::tr("dialog.props.type_symlink", "Symbolic Link")
                            }
                            VfsNodeKind::File => {
                                crate::i18n::tr("dialog.props.type_file", "File")
                            }
                        }
                    };

                    // 1. Compact Identity Header Card (shared across both tabs)
                    let id_r = Rect::new(p.x + 16, p.y + 88, p.w - 32, 58);
                    painter.fill_rounded_rect(id_r, 11, card_bg);
                    painter.stroke_rounded_rect(id_r, 11, card_rim);

                    let badge = Rect::new(id_r.x + 10, id_r.y + 10, 38, 38);
                    painter.fill_rounded_rect(
                        badge,
                        10,
                        ui_theme.accent.with_alpha(if ui_theme.is_light { 34 } else { 44 }),
                    );
                    if *kind == VfsNodeKind::Directory {
                        draw_icon(&mut painter, &ui_theme, IconId::Folder, badge.x + 8, badge.y + 8, 22, op);
                    } else {
                        draw_outline_icon(
                            &mut painter,
                            *icon,
                            badge.x + 9,
                            badge.y + 9,
                            20,
                            ui_theme.accent,
                            op,
                        );
                    }

                    let mode_pill = Rect::new(id_r.right() - 68, id_r.y + 16, 56, 26);
                    let mode_changed = *mode != *initial_mode;
                    painter.fill_rounded_rect(
                        mode_pill,
                        7,
                        ui_theme.accent.with_alpha(if mode_changed { 54 } else { 26 }),
                    );
                    painter.stroke_rounded_rect(
                        mode_pill,
                        7,
                        ui_theme.accent.with_alpha(if mode_changed { 170 } else { 85 }),
                    );
                    let oct_lbl = format!("0{:03o}", *mode);
                    painter.draw_text_centered(mode_pill, &oct_lbl, ui_theme.accent, 1);

                    let tx = badge.right() + 12;
                    let max_tw = (mode_pill.x - tx - 10).max(60);
                    painter.draw_text(tx, id_r.y + 10, name, ui_theme.text_primary, max_tw);
                    let sub = if let Some(ref aid) = shortcut_app_id {
                        format!("{} · {} · {}", kind_lbl, fs_name, aid)
                    } else {
                        format!("{} · {}", kind_lbl, fs_name)
                    };
                    painter.draw_text_px(tx, id_r.y + 32, &sub, ui_theme.text_muted, 12, max_tw);

                    if *active_tab == 0 {
                        // ── TAB 0: GENERAL ─────────────────────────────────────────────
                        let path_card = Rect::new(p.x + 16, p.y + 154, p.w - 32, 76);
                        painter.fill_rounded_rect(path_card, 11, card_bg);
                        painter.stroke_rounded_rect(path_card, 11, card_rim);

                        let path_hdr = if *kind == VfsNodeKind::Directory {
                            crate::i18n::tr("dialog.props.folder_path", "Folder Path")
                        } else {
                            crate::i18n::tr("dialog.props.vfs_path", "VFS Path")
                        };
                        painter.draw_text_px(
                            path_card.x + 14,
                            path_card.y + 12,
                            &path_hdr,
                            ui_theme.text_muted,
                            13,
                            (path_card.w - 156).max(60),
                        );

                        let recently_copied = copied_tick
                            .map(|t| tick.saturating_sub(t) < 220)
                            .unwrap_or(false);
                        let copy_lbl = if recently_copied {
                            crate::i18n::tr("dialog.props.copied", "Copied")
                        } else {
                            crate::i18n::tr("dialog.props.copy_path", "Copy Path")
                        };
                        let copy_var = if recently_copied {
                            ButtonVariant::Operator
                        } else {
                            ButtonVariant::Standard
                        };
                        let copy_r = Rect::new(p.w - 148, 161, 120, 26);
                        Button::new(ID_BTN_COPY_PATH, copy_r, &copy_lbl, copy_var)
                            .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);

                        let path_pill =
                            Rect::new(path_card.x + 12, path_card.y + 42, path_card.w - 24, 24);
                        painter.fill_rounded_rect(
                            path_pill,
                            7,
                            if ui_theme.is_light {
                                Color::rgba(0, 0, 0, 12)
                            } else {
                                ui_theme.bg.with_alpha(modulate_alpha(175, op))
                            },
                        );
                        painter.stroke_rounded_rect(path_pill, 7, row_div);
                        painter.draw_text_px(
                            path_pill.x + 10,
                            path_pill.y + 5,
                            path,
                            ui_theme.text_primary,
                            12,
                            (path_pill.w - 20).max(40),
                        );

                        // General Details Card
                        let det_r = Rect::new(p.x + 16, p.y + 238, p.w - 32, 178);
                        painter.fill_rounded_rect(det_r, 11, card_bg);
                        painter.stroke_rounded_rect(det_r, 11, card_rim);

                        let size_val = if *kind == VfsNodeKind::Directory {
                            crate::i18n::tr_fmt(
                                "dialog.props.items",
                                "{count} item(s)",
                                &[("count", &format!("{}", item_count))],
                            )
                        } else {
                            format!("{} ({} B)", format_file_size(*size), size)
                        };
                        let owner_val =
                            format!("{} : {}  ({}:{})", owner_name, group_name, uid, gid);
                        let fs_val = format!("{}  ·  inode #{}", fs_name, inode);

                        let mut rows: Vec<(String, String)> = vec![
                            (crate::i18n::tr("dialog.props.type", "Type"), kind_lbl),
                            (
                                crate::i18n::tr("dialog.props.location", "Location"),
                                parent_dir.clone(),
                            ),
                            (crate::i18n::tr("dialog.props.size", "Size"), size_val),
                            (crate::i18n::tr("dialog.props.storage", "Filesystem"), fs_val),
                            (crate::i18n::tr("dialog.props.owner", "Owner"), owner_val),
                        ];
                        if let Some(ref t) = shortcut_target {
                            rows.push((
                                crate::i18n::tr("dialog.props.target", "Target"),
                                t.clone(),
                            ));
                        } else if let Some(ref t) = symlink_target {
                            rows.push((
                                crate::i18n::tr("dialog.props.link_target", "Link Target"),
                                t.clone(),
                            ));
                        } else {
                            rows.push((
                                crate::i18n::tr("dialog.props.permissions", "Permissions"),
                                format!("0{:03o} · {}", *mode, format_mode_symbolic(*mode)),
                            ));
                        }

                        let mut cy = det_r.y + 11;
                        let key_w = 112;
                        let val_x = det_r.x + 14 + key_w;
                        let val_w = (det_r.right() - val_x - 14).max(80);
                        for (idx, (k, v)) in rows.iter().enumerate() {
                            painter.draw_text_px(
                                det_r.x + 14,
                                cy,
                                k,
                                ui_theme.text_muted,
                                13,
                                key_w - 6,
                            );
                            painter.draw_text_px(val_x, cy, v, ui_theme.text_primary, 13, val_w);
                            if idx + 1 < rows.len() {
                                painter.fill_rect(
                                    Rect::new(det_r.x + 12, cy + 21, det_r.w - 24, 1),
                                    row_div,
                                );
                            }
                            cy += 27;
                        }
                    } else {
                        // ── TAB 1: PERMISSIONS ─────────────────────────────────────────
                        let own_r = Rect::new(p.x + 16, p.y + 154, p.w - 32, 62);
                        painter.fill_rounded_rect(own_r, 11, card_bg);
                        painter.stroke_rounded_rect(own_r, 11, card_rim);

                        let own_lbl = crate::i18n::tr("dialog.props.owner", "Owner");
                        let own_val = format!("{} ({}) · {} ({})", owner_name, uid, group_name, gid);
                        painter.draw_text_px(
                            own_r.x + 14,
                            own_r.y + 11,
                            &own_lbl,
                            ui_theme.text_muted,
                            12,
                            180,
                        );
                        painter.draw_text_px(
                            own_r.x + 14,
                            own_r.y + 32,
                            &own_val,
                            ui_theme.text_primary,
                            13,
                            (own_r.w - 170).max(80),
                        );

                        let sym_badge = format!("0{:03o} · {}", *mode, format_mode_symbolic(*mode));
                        painter.draw_text_right(
                            Rect::new(own_r.x, own_r.y + 19, own_r.w, 24),
                            &sym_badge,
                            if mode_changed {
                                ui_theme.accent
                            } else {
                                ui_theme.text_primary
                            },
                            1,
                            14,
                        );

                        let perm_y_local = 224;
                        let perm_r = Rect::new(p.x + 16, p.y + perm_y_local, p.w - 32, 192);
                        painter.fill_rounded_rect(perm_r, 11, card_bg);
                        painter.stroke_rounded_rect(perm_r, 11, card_rim);

                        let perm_hdr =
                            crate::i18n::tr("dialog.props.access_rights", "Access Permissions");
                        painter.draw_text(
                            perm_r.x + 14,
                            perm_r.y + 10,
                            &perm_hdr,
                            ui_theme.text_primary,
                            220,
                        );
                        painter.draw_text_right(
                            Rect::new(perm_r.x, perm_r.y + 8, perm_r.w, 22),
                            &format_mode_symbolic(*mode),
                            ui_theme.accent,
                            1,
                            14,
                        );

                        let row_labels = [
                            crate::i18n::tr("dialog.props.perm_owner", "Owner"),
                            crate::i18n::tr("dialog.props.perm_group", "Group"),
                            crate::i18n::tr("dialog.props.perm_others", "Others"),
                        ];
                        let col_labels = [
                            crate::i18n::tr("dialog.props.perm_read", "Read"),
                            crate::i18n::tr("dialog.props.perm_write", "Write"),
                            crate::i18n::tr("dialog.props.perm_exec", "Execute"),
                        ];
                        for (row, rlbl) in row_labels.iter().enumerate() {
                            let ry = p.y + perm_y_local + 38 + (row as i32) * 34;
                            painter.draw_text_px(
                                perm_r.x + 14,
                                ry + 7,
                                rlbl,
                                ui_theme.text_muted,
                                13,
                                96,
                            );
                            for (col, clbl) in col_labels.iter().enumerate() {
                                let bit = props_bit_for(row, col);
                                let checked = (*mode & bit) != 0;
                                let hovered = *can_chmod && *hover_bit == Some(bit);
                                let cr =
                                    props_chip_rect(p.w, perm_y_local, row, col).offset(p.x, p.y);
                                let chip_bg = if !*can_chmod {
                                    if checked {
                                        ui_theme.accent.with_alpha(26)
                                    } else {
                                        Color::rgba(
                                            255,
                                            255,
                                            255,
                                            if ui_theme.is_light { 12 } else { 10 },
                                        )
                                    }
                                } else if checked {
                                    ui_theme.accent.with_alpha(if hovered { 82 } else { 56 })
                                } else if hovered {
                                    if ui_theme.is_light {
                                        Color::rgba(0, 0, 0, 22)
                                    } else {
                                        Color::rgba(255, 255, 255, 28)
                                    }
                                } else if ui_theme.is_light {
                                    Color::rgba(0, 0, 0, 10)
                                } else {
                                    Color::rgba(255, 255, 255, 14)
                                };
                                let chip_rim = if checked {
                                    ui_theme.accent.with_alpha(if *can_chmod { 185 } else { 90 })
                                } else {
                                    card_rim
                                };
                                painter.fill_rounded_rect(cr, 8, chip_bg);
                                painter.stroke_rounded_rect(cr, 8, chip_rim);
                                let fg = if !*can_chmod {
                                    ui_theme.text_muted
                                } else if checked {
                                    ui_theme.text_primary
                                } else {
                                    ui_theme.text_muted
                                };
                                painter.draw_text_centered(cr, clbl, fg, 1);
                            }
                        }

                        painter.fill_rect(
                            Rect::new(perm_r.x + 12, perm_r.y + 142, perm_r.w - 24, 1),
                            row_div,
                        );

                        if *can_chmod {
                            let presets = props_presets_for(*kind);
                            for (idx, (pmode, key, def)) in presets.iter().enumerate() {
                                let pr = props_preset_rect(p.w, perm_y_local, idx);
                                let plbl = format!("{} ({:03o})", crate::i18n::tr(key, def), pmode);
                                let pvar = if *mode == *pmode {
                                    ButtonVariant::Operator
                                } else {
                                    ButtonVariant::Standard
                                };
                                Button::new(ID_PERM_PRESET_BASE + idx as WidgetId, pr, &plbl, pvar)
                                    .render_animated(
                                        &mut painter,
                                        &ui_theme,
                                        &self.ui,
                                        p.x,
                                        p.y,
                                        op,
                                        tick,
                                    );
                            }
                        } else {
                            let ro_note = crate::i18n::tr(
                                "dialog.props.perm_readonly",
                                "Permissions cannot be modified on this filesystem or without ownership.",
                            );
                            painter.draw_text_px(
                                perm_r.x + 14,
                                perm_r.y + 156,
                                &ro_note,
                                ui_theme.text_muted,
                                12,
                                perm_r.w - 28,
                            );
                        }
                    }

                    if let Some(ref err) = error_msg {
                        painter.draw_text_px(
                            p.x + 18,
                            p.y + p.h - 38,
                            err,
                            ui_theme.danger_red,
                            12,
                            (p.w - 252).max(60),
                        );
                    } else if let Some(st) = saved_tick {
                        if tick.saturating_sub(*st) < 250 {
                            let ok_note =
                                crate::i18n::tr("dialog.props.saved", "Changes applied");
                            painter.draw_text_px(
                                p.x + 18,
                                p.y + p.h - 38,
                                &ok_note,
                                ui_theme.ok_green,
                                12,
                                (p.w - 252).max(60),
                            );
                        }
                    }
                }

                let cancel_r = Rect::new(p.w - 224, p.h - 48, 98, 36);
                let ok_r = Rect::new(p.w - 118, p.h - 48, 102, 36);
                let cancel_txt = crate::i18n::tr("common.close", "Close");
                let ok_txt = if *can_chmod && *mode != *initial_mode {
                    crate::i18n::tr("dialog.props.apply", "Apply")
                } else {
                    crate::i18n::tr("common.ok", "OK")
                };
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, &ok_txt, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::OpenWith {
                filename,
                parent_dir,
                file_icon,
                extension,
                apps,
                selected_app,
                scroll_y,
                hover_row,
                cmd_input,
                always_open,
                ..
            } => {
                let lay = OpenWithLayout::compute(p.w, p.h);
                let card_bg = if ui_theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(modulate_alpha(196, op))
                } else {
                    ui_theme.surface_alt.with_alpha(modulate_alpha(150, op))
                };
                let card_rim = if ui_theme.is_light {
                    ui_theme.border.with_alpha(modulate_alpha(120, op))
                } else {
                    Color::rgba(255, 255, 255, modulate_alpha(26, op))
                };
                let recessed_bg = if ui_theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(modulate_alpha(210, op))
                } else {
                    ui_theme.bg.with_alpha(modulate_alpha(168, op))
                };

                // 1. Target File Info Banner Card
                let fc = lay.file_card.offset(p.x, p.y);
                painter.fill_rounded_rect(fc, 11, card_bg);
                painter.stroke_rounded_rect(fc, 11, card_rim);
                draw_icon(
                    &mut painter,
                    &ui_theme,
                    *file_icon,
                    fc.x + 12,
                    fc.y + (fc.h - 32) / 2,
                    32,
                    op,
                );
                let tx = fc.x + 54;
                let tw = (fc.w - 66).max(80);
                painter.draw_text_px(tx, fc.y + 10, filename, ui_theme.text_primary, 14, tw);
                painter.draw_text_px(tx, fc.y + 30, parent_dir, ui_theme.text_muted, 12, tw);

                // 2. Applications List Label + Scrollable 44px List
                let apps_lbl = crate::i18n::tr("dialog.open_with.apps_label", "Choose an application");
                let al = lay.apps_label.offset(p.x, p.y);
                painter.draw_text_px(al.x, al.y + 1, &apps_lbl, ui_theme.text_muted, 12, al.w);

                let lb = lay.list_box.offset(p.x, p.y);
                painter.fill_rounded_rect(lb, 12, recessed_bg);
                painter.stroke_rounded_rect(lb, 12, card_rim);

                let inner = lb.inset(6, 6);
                let cmd_active = !cmd_input.text.trim().is_empty();
                let def_badge = crate::i18n::tr("dialog.open_with.default_badge", "Default");
                painter.set_clip(Some(inner));
                if apps.is_empty() {
                    let empty_s =
                        crate::i18n::tr("dialog.open_with.no_apps", "No applications installed");
                    painter.draw_text_centered(inner, &empty_s, ui_theme.text_muted, 1);
                } else {
                    for (idx, row) in apps.iter().enumerate() {
                        let ry = inner.y + (idx as i32) * OPEN_WITH_ROW_H - *scroll_y;
                        if ry + OPEN_WITH_ROW_H < inner.y || ry > inner.bottom() {
                            continue;
                        }
                        let rr = Rect::new(
                            inner.x,
                            ry + 2,
                            (inner.w - 10).max(40),
                            OPEN_WITH_ROW_H - 4,
                        );
                        let is_sel = !cmd_active && *selected_app == Some(idx);
                        let is_hov = *hover_row == Some(idx);
                        if is_sel {
                            painter.fill_rounded_rect(
                                rr,
                                9,
                                ui_theme.accent.with_alpha(if ui_theme.is_light { 42 } else { 58 }),
                            );
                            painter.stroke_rounded_rect(rr, 9, ui_theme.accent.with_alpha(165));
                        } else if is_hov {
                            painter.fill_rounded_rect(
                                rr,
                                9,
                                if ui_theme.is_light {
                                    Color::rgba(0, 0, 0, 12)
                                } else {
                                    Color::rgba(255, 255, 255, 16)
                                },
                            );
                        }

                        draw_app_icon(
                            painter.0,
                            theme,
                            row.icon,
                            rr.x + 10,
                            rr.y + (rr.h - 28) / 2,
                            28,
                            if cmd_active {
                                modulate_alpha(150, op)
                            } else {
                                op
                            },
                        );

                        let badge_reserve = if row.is_default {
                            Compositor::measure_text_px(&def_badge) + 28
                        } else {
                            12
                        };
                        let text_x = rr.x + 48;
                        let text_w = (rr.right() - text_x - badge_reserve).max(60);
                        let title_col = if cmd_active {
                            ui_theme.text_muted
                        } else {
                            ui_theme.text_primary
                        };
                        painter.draw_text_px(text_x, rr.y + 5, &row.name, title_col, 13, text_w);
                        painter.draw_text_px(
                            text_x,
                            rr.y + 22,
                            &row.subtitle,
                            ui_theme.text_muted,
                            11,
                            text_w,
                        );

                        if row.is_default {
                            let bw = Compositor::measure_text_px(&def_badge) + 14;
                            let br = Rect::new(rr.right() - bw - 8, rr.y + (rr.h - 20) / 2, bw, 20);
                            painter.fill_rounded_rect(
                                br,
                                6,
                                ui_theme.accent.with_alpha(if ui_theme.is_light { 34 } else { 50 }),
                            );
                            painter.draw_text_px(
                                br.x + 7,
                                br.y + 3,
                                &def_badge,
                                ui_theme.accent,
                                11,
                                bw - 10,
                            );
                        }
                    }
                }
                painter.set_clip(None);

                // Thin scrollbar indicator when app list overflows
                let total_h = (apps.len() as i32) * OPEN_WITH_ROW_H;
                if total_h > inner.h {
                    let track_h = inner.h;
                    let thumb_h = ((track_h as i64 * track_h as i64) / total_h.max(1) as i64)
                        .clamp(24, track_h as i64) as i32;
                    let max_s = (total_h - inner.h).max(1);
                    let ty = inner.y
                        + ((*scroll_y as i64 * (track_h - thumb_h) as i64) / max_s as i64) as i32;
                    painter.fill_rounded_rect(
                        Rect::new(lb.right() - 8, ty, 4, thumb_h),
                        2,
                        ui_theme.text_muted.with_alpha(110),
                    );
                }

                // 3. Optional Terminal Command Input
                let cmd_lbl = crate::i18n::tr(
                    "dialog.open_with.cmd_label",
                    "Optional terminal command",
                );
                let cl = lay.cmd_label.offset(p.x, p.y);
                painter.draw_text_px(cl.x, cl.y + 1, &cmd_lbl, ui_theme.text_muted, 12, cl.w);
                cmd_input.render_ctx(
                    ID_OPEN_WITH_CMD,
                    &mut painter,
                    &ui_theme,
                    &self.ui,
                    lay.cmd_input,
                    p.x,
                    p.y,
                    true,
                    tick,
                );

                // 4. "Always open this extension" Checkbox (disabled when file has no extension)
                let (cb_label, cb_checked, cb_disabled) = match extension {
                    Some(ext) => (
                        crate::i18n::tr_fmt(
                            "dialog.open_with.always_ext",
                            "Always open {ext} files with this application",
                            &[("ext", ext.as_str())],
                        ),
                        *always_open,
                        false,
                    ),
                    None => (
                        crate::i18n::tr(
                            "dialog.open_with.no_ext",
                            "Always open with this app (no extension)",
                        ),
                        false,
                        true,
                    ),
                };
                let mut ui_state = UiState::new();
                ui_state.hovered = self.ui.hovered;
                ui_state.active = self.ui.pressed;
                draw_checkbox(
                    &mut painter,
                    &ui_theme,
                    &ui_state,
                    ID_OPEN_WITH_ALWAYS,
                    lay.always_cb.offset(p.x, p.y),
                    &cb_label,
                    cb_checked,
                    cb_disabled,
                );

                // 5. Footer Cancel / Open Buttons
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                let open_txt = crate::i18n::tr("common.open", "Open");
                let can_open = cmd_active
                    || selected_app.map(|i| i < apps.len()).unwrap_or(false);
                Button::new(ID_BTN_CANCEL, lay.btn_cancel, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, lay.btn_open, &open_txt, ButtonVariant::Primary)
                    .disabled(!can_open)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::DeleteConfirm {
                body,
                ok_label,
                items,
                total_chips_w,
                scroll_x,
                ..
            } => {
                let wrapped = Self::wrap_dialog_lines(body, p.w - 88, 3);
                let ok_w = Compositor::measure_text_px(ok_label) + 36;
                let lay = DeleteDialogLayout::compute(p.w, p.h, wrapped.len(), ok_w);

                if op >= 72 {
                    let mut ly = p.y + 42;
                    for line in &wrapped {
                        painter.draw_text_px(
                            p.x + 66,
                            ly,
                            line,
                            ui_theme.text_muted,
                            13,
                            (p.w - 86).max(80),
                        );
                        ly += 19;
                    }
                }

                // Recessed horizontal chip container
                let sbox = lay.strip_box.offset(p.x, p.y);
                let recessed_bg = if ui_theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(modulate_alpha(196, op))
                } else {
                    ui_theme.bg.with_alpha(modulate_alpha(152, op))
                };
                let rim_col = if ui_theme.is_light {
                    ui_theme.border.with_alpha(modulate_alpha(120, op))
                } else {
                    Color::rgba(255, 255, 255, modulate_alpha(24, op))
                };
                painter.fill_rounded_rect(sbox, 11, recessed_bg);
                painter.stroke_rounded_rect(sbox, 11, rim_col);

                let inner = lay.strip_inner.offset(p.x, p.y);
                let chip_bg = if ui_theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(modulate_alpha(230, op))
                } else {
                    ui_theme.surface_alt.with_alpha(modulate_alpha(132, op))
                };
                let chip_rim = if ui_theme.is_light {
                    ui_theme.border.with_alpha(modulate_alpha(130, op))
                } else {
                    Color::rgba(255, 255, 255, modulate_alpha(30, op))
                };

                painter.set_clip(Some(inner));
                let mut cx = inner.x - *scroll_x;
                for item in items {
                    let cr = Rect::new(cx, inner.y, item.chip_w, DELETE_CHIP_H);
                    if cr.right() >= inner.x && cr.x <= inner.right() {
                        painter.fill_rounded_rect(cr, 8, chip_bg);
                        painter.stroke_rounded_rect(cr, 8, chip_rim);
                        draw_outline_icon(
                            &mut painter,
                            item.icon,
                            cr.x + 10,
                            cr.y + (cr.h - 16) / 2,
                            16,
                            ui_theme.accent,
                            op,
                        );
                        let sz_w = Compositor::measure_text_px(&item.size_label);
                        let name_max_w = (cr.w - 34 - sz_w - 20).max(40);
                        painter.draw_text_px(
                            cr.x + 32,
                            cr.y + (cr.h - 15) / 2,
                            &item.name,
                            ui_theme.text_primary,
                            13,
                            name_max_w,
                        );
                        painter.draw_text_px(
                            cr.right() - sz_w - 10,
                            cr.y + (cr.h - 13) / 2,
                            &item.size_label,
                            ui_theme.text_muted,
                            12,
                            sz_w + 4,
                        );
                    }
                    cx += item.chip_w + DELETE_CHIP_GAP;
                }
                painter.set_clip(None);

                // Horizontal scrollbar track & thumb
                let max_sx = (*total_chips_w - inner.w).max(0);
                if max_sx > 0 {
                    let track = lay.scroll_track.offset(p.x, p.y);
                    painter.fill_rounded_rect(
                        track,
                        3,
                        if ui_theme.is_light {
                            Color::rgba(0, 0, 0, modulate_alpha(20, op))
                        } else {
                            Color::rgba(255, 255, 255, modulate_alpha(20, op))
                        },
                    );
                    let thumb_w = ((track.w as i64 * inner.w as i64)
                        / (*total_chips_w).max(1) as i64)
                        .clamp(32, track.w as i64) as i32;
                    let avail = (track.w - thumb_w).max(1);
                    let tx = track.x + ((*scroll_x as i64 * avail as i64) / max_sx as i64) as i32;
                    painter.fill_rounded_rect(
                        Rect::new(tx, track.y, thumb_w, track.h),
                        3,
                        ui_theme.text_muted.with_alpha(modulate_alpha(150, op)),
                    );
                }

                // Footer Cancel / Delete buttons
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                Button::new(ID_BTN_CANCEL, lay.btn_cancel, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, lay.btn_delete, ok_label, ButtonVariant::Danger)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
            }
        }
    }
}
