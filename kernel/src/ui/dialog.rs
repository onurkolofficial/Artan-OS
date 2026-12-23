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
use alloc::vec::Vec;

use artan_ui::{
    draw_dialog_scrim, draw_dialog_shell, Button, ButtonVariant, ColorPicker, Easing, IconId,
    Label, Layout, LayoutDirection, ListItem, ListView, MouseInput, PointerEvent, Rect,
    ScalarTween, TextInput, TextTone, UiContext, WidgetEvent, WidgetId, BUTTON_HEIGHT,
    BUTTON_HEIGHT_COMPACT,
};

use crate::drivers::timer;
use crate::fs::{self, VfsDirEntry, VfsNodeKind};
use crate::serial_println;
use crate::ui::bridge::{to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::theme::ArtanTheme;

const ID_BTN_OK: WidgetId = 500;
const ID_BTN_CANCEL: WidgetId = 501;
const ID_BTN_UP: WidgetId = 502;
const ID_INPUT_BOX: WidgetId = 510;
const ID_FILE_LIST: WidgetId = 511;
const ID_COLOR_PICKER: WidgetId = 512;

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
}

/// Result emitted back to [`crate::ui::desktop::ArtanDesktop`] when the user closes a dialog.
#[derive(Debug, Clone)]
pub enum DialogResult {
    Confirmed { tag: String },
    SubmittedText { tag: String, value: String },
    SelectedPath { tag: String, path: String },
    SelectedColor { tag: String, rgb24: u32 },
    AdminAuthenticated { tag: String },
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
        entries: Vec<VfsDirEntry>,
        list: ListView,
        filename: TextInput,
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
        input: TextInput,
        error_msg: Option<String>,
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
                let start_dir = if fs::dir_exists(&initial_dir) {
                    initial_dir
                } else {
                    String::from("/")
                };
                serial_println!("[DIALOG] File({:?}, dir='{}')", mode, start_dir);
                let mut list = ListView::new();
                let entries = Self::load_dir_entries(&start_dir, &mut list);
                let fn_ph = crate::i18n::tr("dialog.file_name", "File name...");
                let filename = TextInput::new(&fn_ph).with_max_len(64).with_value(&initial_name);
                if mode == FileDialogMode::SaveAs {
                    self.ui.set_focus(Some(ID_INPUT_BOX));
                } else {
                    self.ui.set_focus(Some(ID_FILE_LIST));
                }
                self.active = Some(ActiveDialog::File {
                    tag,
                    mode,
                    title,
                    current_dir: start_dir,
                    entries,
                    list,
                    filename,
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
                serial_println!("[DIALOG] AdminAuth('{}', app='{}')", title, app_name);
                let ph = crate::i18n::tr("uac.password_placeholder", "Administrator password");
                let mut input = TextInput::new(&ph).with_max_len(64);
                input.password_mode = true;
                self.ui.set_focus(Some(ID_INPUT_BOX));
                self.active = Some(ActiveDialog::AdminAuth {
                    tag,
                    title,
                    prompt,
                    app_name,
                    input,
                    error_msg: None,
                });
            }
        }
    }

    fn load_dir_entries(dir: &str, list: &mut ListView) -> Vec<VfsDirEntry> {
        let mut entries = fs::list_dir(dir).unwrap_or_default();
        entries.sort_by(|a, b| match (a.kind, b.kind) {
            (VfsNodeKind::Directory, VfsNodeKind::File | VfsNodeKind::Symlink) => {
                core::cmp::Ordering::Less
            }
            (VfsNodeKind::File | VfsNodeKind::Symlink, VfsNodeKind::Directory) => {
                core::cmp::Ordering::Greater
            }
            _ => a.name.cmp(&b.name),
        });
        let items: Vec<ListItem> = entries
            .iter()
            .map(|e| match e.kind {
                VfsNodeKind::Directory => ListItem::new(format!("{}/", e.name), "FOLDER")
                    .with_icon(IconId::Folder)
                    .accented(),
                VfsNodeKind::Symlink => ListItem::new(format!("{}@", e.name), "LINK")
                    .with_icon(IconId::FileText),
                VfsNodeKind::File => ListItem::new(e.name.clone(), format!("{} B", e.size))
                    .with_icon(IconId::FileText),
            })
            .collect();
        list.set_items(items);
        if !entries.is_empty() {
            list.selected = Some(0);
        }
        entries
    }

    fn panel_rect_for(dlg: Option<&ActiveDialog>, screen_w: i32, screen_h: i32) -> Rect {
        let (w, h) = match dlg {
            Some(ActiveDialog::File { .. }) => (504, 396),
            Some(ActiveDialog::ColorPicker { .. }) => (440, 384),
            Some(ActiveDialog::AdminAuth { .. }) => (456, 248),
            Some(ActiveDialog::Input { .. }) => (436, 206),
            Some(ActiveDialog::Message { body, .. }) | Some(ActiveDialog::Confirm { body, .. }) => {
                let line_count = body.lines().count().clamp(1, 5) as i32;
                let width = if line_count > 3 || body.lines().any(|l| l.len() > 38) {
                    476
                } else {
                    420
                };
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
            let tag = self.take_tag();
            self.begin_close(timer::ticks());
            return (true, Some(DialogResult::Cancelled { tag }));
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
                entries,
                list,
                filename,
                ..
            }) => {
                let in_rect = Rect::new(14, client.h - 86, client.w - 28, 30);
                let list_rect = Rect::new(14, 76, client.w - 28, client.h - 170);
                if self.ui.is_focused(ID_INPUT_BOX) {
                    match filename.handle_key_ctx(ID_INPUT_BOX, &mut self.ui, in_rect, ch) {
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
                    match list.handle_key_ctx(ID_FILE_LIST, &self.ui, list_rect, ch) {
                        WidgetEvent::Selected(idx) => {
                            if let Some(ent) = entries.get(idx) {
                                if ent.kind == VfsNodeKind::File {
                                    filename.set_text(&ent.name);
                                }
                            }
                            dirty = true;
                        }
                        WidgetEvent::Submitted => {
                            if let Some(idx) = list.selected {
                                if let Some(ent) = entries.get(idx).cloned() {
                                    if ent.kind == VfsNodeKind::Directory {
                                        *current_dir = Self::join_path(current_dir, &ent.name);
                                        *entries = Self::load_dir_entries(current_dir, list);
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
                        }
                        ev => dirty = ev.is_dirty(),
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
                input,
                error_msg,
                ..
            }) => {
                let in_rect = Rect::new(18, 126, client.w - 36, 34);
                match input.handle_key_ctx(ID_INPUT_BOX, &mut self.ui, in_rect, ch) {
                    WidgetEvent::Submitted => {
                        if crate::security::elevate(&input.text).is_ok() {
                            close_with = Some(DialogResult::AdminAuthenticated { tag: tag.clone() });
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
            | Some(ActiveDialog::AdminAuth { tag, .. }) => tag.clone(),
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
                entries,
                list,
                filename,
                ..
            }) => {
                let up_r = Rect::new(panel.w - 90, 40, 76, BUTTON_HEIGHT_COMPACT);
                if Button::new(ID_BTN_UP, up_r, "< Up", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    if current_dir != "/" {
                        let t = current_dir.trim_end_matches('/');
                        *current_dir = match t.rfind('/') {
                            Some(0) | None => String::from("/"),
                            Some(i) => String::from(&t[..i]),
                        };
                        *entries = Self::load_dir_entries(current_dir, list);
                    }
                }

                let list_r = Rect::new(14, 76, panel.w - 28, panel.h - 170);
                if let WidgetEvent::Selected(idx) =
                    list.handle_mouse_ctx(ID_FILE_LIST, &mut self.ui, list_r, ev)
                {
                    if let Some(ent) = entries.get(idx).cloned() {
                        if ent.kind == VfsNodeKind::Directory {
                            *current_dir = Self::join_path(current_dir, &ent.name);
                            *entries = Self::load_dir_entries(current_dir, list);
                        } else {
                            filename.set_text(&ent.name);
                        }
                    }
                }

                let in_r = Rect::new(14, panel.h - 86, panel.w - 28, 30);
                let _ = filename.handle_mouse_ctx(ID_INPUT_BOX, &mut self.ui, in_r, ev);

                let cancel_r = Rect::new(panel.w - 224, panel.h - 46, 98, BUTTON_HEIGHT);
                let ok_r = Rect::new(panel.w - 118, panel.h - 46, 102, BUTTON_HEIGHT);
                let ok_lbl = if *mode == FileDialogMode::SaveAs {
                    "Save"
                } else {
                    "Open"
                };
                if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Standard)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, ok_r, ok_lbl, ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    let name = filename.text.trim();
                    if !name.is_empty() {
                        result = Some(DialogResult::SelectedPath {
                            tag: tag.clone(),
                            path: Self::join_path(current_dir, name),
                        });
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
                input,
                error_msg,
                ..
            }) => {
                let in_r = Rect::new(18, 126, panel.w - 36, 34);
                let _ = input.handle_mouse_ctx(ID_INPUT_BOX, &mut self.ui, in_r, ev);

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
                    if crate::security::elevate(&input.text).is_ok() {
                        result = Some(DialogResult::AdminAuthenticated { tag: tag.clone() });
                    } else {
                        *error_msg = Some(crate::i18n::tr(
                            "uac.denied",
                            "Incorrect administrator password.",
                        ));
                        input.set_text("");
                    }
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
        };

        draw_dialog_shell(
            &mut painter,
            &ui_theme,
            p,
            icon_id,
            badge_col,
            title,
            matches!(dlg, ActiveDialog::File { .. }),
            op,
        );

        match dlg {
            ActiveDialog::Message { body, .. } => {
                if op >= 72 {
                    let mut vs = Layout::new(
                        LayoutDirection::Vertical,
                        Rect::new(66, 42, p.w - 84, p.h - 92),
                        4,
                    );
                    for line in body.lines().take(5) {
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
                    let mut vs = Layout::vertical(Rect::new(66, 42, p.w - 84, p.h - 96), 4);
                    for line in body.lines().take(5) {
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
                list,
                filename,
                ..
            } => {
                if op >= 72 {
                    let loc_txt =
                        crate::i18n::tr_fmt("dialog.path", "Path: {path}", &[("path", current_dir)]);
                    Label::new(Rect::new(14, 44, p.w - 114, 22), &loc_txt)
                        .tone(TextTone::Accent)
                        .render(&mut painter, &ui_theme, p.x, p.y);
                }
                let up_r = Rect::new(p.w - 90, 40, 76, BUTTON_HEIGHT_COMPACT);
                let up_txt = crate::i18n::tr("dialog.up", "< Up");
                Button::new(ID_BTN_UP, up_r, &up_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);

                if op >= 72 {
                    let list_r = Rect::new(14, 76, p.w - 28, p.h - 170);
                    list.render_ctx(
                        ID_FILE_LIST,
                        &mut painter,
                        &ui_theme,
                        &self.ui,
                        list_r,
                        p.x,
                        p.y,
                    );

                    let in_r = Rect::new(14, p.h - 86, p.w - 28, 30);
                    filename.render_ctx(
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
                let ok_lbl = if *mode == FileDialogMode::SaveAs {
                    crate::i18n::tr("common.save", "Save")
                } else {
                    crate::i18n::tr("common.open", "Open")
                };
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Standard)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, &ok_lbl, ButtonVariant::Primary)
                    .render_animated(&mut painter, &ui_theme, &self.ui, p.x, p.y, op, tick);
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
                input,
                error_msg,
                ..
            } => {
                if op >= 72 {
                    Label::new(Rect::new(66, 42, p.w - 84, 22), prompt)
                        .tone(TextTone::Muted)
                        .render(&mut painter, &ui_theme, p.x, p.y);
                    Label::new(Rect::new(18, 86, p.w - 36, 22), app_name)
                        .tone(TextTone::Accent)
                        .render(&mut painter, &ui_theme, p.x, p.y);
                    let in_r = Rect::new(18, 126, p.w - 36, 34);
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
                        Label::new(Rect::new(18, 166, p.w - 36, 22), err)
                            .tone(TextTone::Danger)
                            .render(&mut painter, &ui_theme, p.x, p.y);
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
        }
    }
}
