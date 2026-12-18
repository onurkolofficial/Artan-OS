//! # Artan UI Modal Dialog System (`kernel/src/ui/dialog.rs`)
//!
//! Implements **Phase 9 — Artan UI Dialog Windows** (`Layer 5` modal frosted-glass overlays)
//! built directly atop the Artan UI Component Toolkit (`crate::ui::kit`) and Icon Pack:
//! - [`DialogRequest::Message`]: Informational / warning / error message box.
//! - [`DialogRequest::Confirm`]: Two-button confirmation modal (`Evet` / `Iptal`).
//! - [`DialogRequest::Input`]: Single-line text or password prompt (also used for Admin elevation).
//! - [`DialogRequest::File`]: Native VFS **Open / Save As** file browser dialog.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::timer;
use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsDirEntry, VfsNodeKind};
use crate::serial_println;
use crate::ui::animation::{modulate_alpha, Easing, ScalarTween};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons::{self, IconId};
use crate::ui::kit::{
    Button, ButtonVariant, Label, Layout, LayoutDirection, ListItem, ListView, TextBox, TextTone,
    UiContext, WidgetEvent, WidgetId,
};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

const ID_BTN_OK: WidgetId = 500;
const ID_BTN_CANCEL: WidgetId = 501;
const ID_BTN_UP: WidgetId = 502;
const ID_INPUT_BOX: WidgetId = 510;
const ID_FILE_LIST: WidgetId = 511;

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
}

/// Result emitted back to [`crate::ui::desktop::ArtanDesktop`] when the user closes a dialog.
#[derive(Debug, Clone)]
pub enum DialogResult {
    Confirmed { tag: String },
    SubmittedText { tag: String, value: String },
    SelectedPath { tag: String, path: String },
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
        input: TextBox,
    },
    File {
        tag: String,
        mode: FileDialogMode,
        title: String,
        current_dir: String,
        entries: Vec<VfsDirEntry>,
        list: ListView,
        filename: TextBox,
    },
}

/// Modal dialog host managed by [`crate::ui::desktop::ArtanDesktop`] on `Layer 5`.
pub struct DialogManager {
    active: Option<ActiveDialog>,
    closing: Option<ActiveDialog>,
    reveal: ScalarTween,
    ui: UiContext,
}

impl DialogManager {
    /// Creates an empty modal dialog manager.
    pub fn new() -> Self {
        Self {
            active: None,
            closing: None,
            reveal: ScalarTween::settled(0),
            ui: UiContext::new(),
        }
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
                let mut input = TextBox::new(ID_INPUT_BOX, &ph, 64).with_value(&initial);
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
                let mut list = ListView::new(ID_FILE_LIST);
                let entries = Self::load_dir_entries(&start_dir, &mut list);
                let fn_ph = crate::i18n::tr("dialog.file_name", "File name...");
                let filename =
                    TextBox::new(ID_INPUT_BOX, &fn_ph, 64).with_value(&initial_name);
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
        }
    }

    fn load_dir_entries(dir: &str, list: &mut ListView) -> Vec<VfsDirEntry> {
        let mut entries = fs::list_dir(dir).unwrap_or_default();
        entries.sort_by(|a, b| match (a.kind, b.kind) {
            (VfsNodeKind::Directory, VfsNodeKind::File) => core::cmp::Ordering::Less,
            (VfsNodeKind::File, VfsNodeKind::Directory) => core::cmp::Ordering::Greater,
            _ => a.name.cmp(&b.name),
        });
        let items: Vec<ListItem> = entries
            .iter()
            .map(|e| match e.kind {
                VfsNodeKind::Directory => ListItem::new(format!("{}/", e.name), "FOLDER").accented(),
                VfsNodeKind::File => ListItem::new(e.name.clone(), format!("{} B", e.size)),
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
            Some(ActiveDialog::File { .. }) => (500, 380),
            Some(ActiveDialog::Input { .. }) => (430, 198),
            Some(ActiveDialog::Message { body, .. }) | Some(ActiveDialog::Confirm { body, .. }) => {
                let line_count = body.lines().count().clamp(1, 5) as i32;
                let width = if line_count > 3 || body.lines().any(|l| l.len() > 38) {
                    476
                } else {
                    416
                };
                let height = (114 + line_count * 22).max(174);
                (width, height)
            }
            None => (416, 174),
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
                match input.handle_key(&mut self.ui, in_rect, ch) {
                    WidgetEvent::Submitted => {
                        close_with = Some(DialogResult::SubmittedText {
                            tag: tag.clone(),
                            value: input.value.clone(),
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
                let in_rect = Rect::new(14, client.h - 78, client.w - 28, 28);
                let list_rect = Rect::new(14, 72, client.w - 28, client.h - 158);
                if self.ui.is_focused(ID_INPUT_BOX) {
                    match filename.handle_key(&mut self.ui, in_rect, ch) {
                        WidgetEvent::Submitted => {
                            let name = filename.value.trim();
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
                    match list.handle_key(&self.ui, list_rect, ch) {
                        WidgetEvent::Selected(idx) => {
                            if let Some(ent) = entries.get(idx) {
                                if ent.kind == VfsNodeKind::File {
                                    filename.set_value(&ent.name);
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
            | Some(ActiveDialog::File { tag, .. }) => tag.clone(),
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
        screen_w: i32,
        screen_h: i32,
    ) -> (bool, Option<DialogResult>) {
        if self.active.is_none() {
            return (false, None);
        }
        let panel = self.panel_rect(screen_w, screen_h);
        let ev = AppMouseEvent {
            x: mx - panel.x,
            y: my - panel.y,
            client_w: panel.w,
            client_h: panel.h,
            left_pressed,
            left_held,
            left_released,
            right_pressed: false,
            scroll_y: 0,
        };

        self.ui.begin_mouse();
        let mut result: Option<DialogResult> = None;

        match self.active.as_mut() {
            Some(ActiveDialog::Message { tag, .. }) => {
                let ok_r = Rect::new(panel.w - 118, panel.h - 42, 102, 28);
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
                let cancel_r = Rect::new(panel.w - 224, panel.h - 42, 98, 28);
                let ok_r = Rect::new(panel.w - 118, panel.h - 42, 102, 28);
                if Button::new(ID_BTN_CANCEL, cancel_r, cancel_lbl, ButtonVariant::Secondary)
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
                let in_r = Rect::new(18, 92, panel.w - 36, 30);
                let _ = input.handle_mouse(&mut self.ui, in_r, ev);

                let cancel_r = Rect::new(panel.w - 224, panel.h - 42, 98, 28);
                let ok_r = Rect::new(panel.w - 118, panel.h - 42, 102, 28);
                if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Secondary)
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
                        value: input.value.clone(),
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
                let up_r = Rect::new(panel.w - 88, 40, 74, 26);
                if Button::new(ID_BTN_UP, up_r, "< Up", ButtonVariant::Secondary)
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

                let list_r = Rect::new(14, 72, panel.w - 28, panel.h - 158);
                if let WidgetEvent::Selected(idx) = list.handle_mouse(&mut self.ui, list_r, ev) {
                    if let Some(ent) = entries.get(idx).cloned() {
                        if ent.kind == VfsNodeKind::Directory {
                            *current_dir = Self::join_path(current_dir, &ent.name);
                            *entries = Self::load_dir_entries(current_dir, list);
                        } else {
                            filename.set_value(&ent.name);
                        }
                    }
                }

                let in_r = Rect::new(14, panel.h - 78, panel.w - 28, 28);
                let _ = filename.handle_mouse(&mut self.ui, in_r, ev);

                let cancel_r = Rect::new(panel.w - 224, panel.h - 42, 98, 28);
                let ok_r = Rect::new(panel.w - 118, panel.h - 42, 102, 28);
                let ok_lbl = if *mode == FileDialogMode::SaveAs {
                    "Save"
                } else {
                    "Open"
                };
                if Button::new(ID_BTN_CANCEL, cancel_r, "Cancel", ButtonVariant::Secondary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    result = Some(DialogResult::Cancelled { tag: tag.clone() });
                }
                if Button::new(ID_BTN_OK, ok_r, ok_lbl, ButtonVariant::Primary)
                    .handle_mouse(&mut self.ui, ev)
                    == WidgetEvent::Clicked
                {
                    let name = filename.value.trim();
                    if !name.is_empty() {
                        result = Some(DialogResult::SelectedPath {
                            tag: tag.clone(),
                            path: Self::join_path(current_dir, name),
                        });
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

    /// Renders the animated modal scrim + frosted-glass dialog window (`Layer 5`).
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
        let scrim = if theme.is_light() {
            RgbColor::new(16, 26, 44)
        } else {
            RgbColor::new(4, 8, 16)
        };
        comp.fill_rect_alpha(0, 0, sw, sh, scrim, modulate_alpha(96, op));

        let base = Self::panel_rect_for(Some(dlg), sw, sh);
        let slide_y = ((255 - op_i32) * 14) / 255;
        let p = Rect::new(base.x, base.y + slide_y, base.w, base.h);
        let fx = effects::config();
        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 14;
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);
        comp.draw_soft_shadow(
            p.x,
            p.y,
            p.w,
            p.h,
            14,
            (fx.shadow_spread as i32).max(12),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(p.x, p.y, p.w, p.h, glass);

        // Artan 1.0 frameless dialog header (matching `11-delete-dialog.png`):
        // Rounded tinted icon badge + clean title text (no heavy opaque titlebar strip!)
        let (icon_id, badge_col, title) = match dlg {
            ActiveDialog::Message { tone, title, .. }
            | ActiveDialog::Confirm { tone, title, .. }
            | ActiveDialog::Input { tone, title, .. } => {
                let col = match tone {
                    DialogTone::Error => theme.danger_red,
                    DialogTone::Warning => theme.warn_amber,
                    _ => theme.accent,
                };
                (tone.icon(), col, title.as_str())
            }
            ActiveDialog::File { title, .. } => (IconId::Folder, theme.accent, title.as_str()),
        };

        if matches!(dlg, ActiveDialog::File { .. }) {
            // File dialog compact header strip
            icons::draw_icon(comp, theme, icon_id, p.x + 14, p.y + 10, 18, op);
            if op >= 72 {
                comp.draw_text_clipped(p.x + 40, p.y + 11, title, theme.text_primary, p.w - 56);
            }
            comp.fill_rect_alpha(
                p.x + 12,
                p.y + 34,
                p.w - 24,
                1,
                theme.border_inactive,
                modulate_alpha(110, op),
            );
        } else {
            // Sleek Artan 1.0 borderless rounded icon badge (`36x36`, `r=10`) on top-left
            comp.fill_rounded_rect_alpha(
                p.x + 18,
                p.y + 16,
                36,
                36,
                10,
                badge_col,
                modulate_alpha(48, op),
            );
            icons::draw_icon(comp, theme, icon_id, p.x + 26, p.y + 24, 20, op);
            if op >= 72 {
                comp.draw_text_clipped(p.x + 66, p.y + 18, title, theme.text_primary, p.w - 84);
            }
        }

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
                            .render(comp, theme, p.x, p.y);
                    }
                }
                let ok_r = Rect::new(p.w - 118, p.h - 42, 102, 28);
                let ok_txt = crate::i18n::tr("common.ok", "OK");
                Button::new(ID_BTN_OK, ok_r, &ok_txt, ButtonVariant::Primary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
            }
            ActiveDialog::Confirm {
                tag,
                tone,
                body,
                ok_label,
                ..
            } => {
                if op >= 72 {
                    let mut vs = Layout::vertical(Rect::new(66, 42, p.w - 84, p.h - 92), 4);
                    for line in body.lines().take(5) {
                        Label::new(vs.next(20), line)
                            .tone(TextTone::Muted)
                            .render(comp, theme, p.x, p.y);
                    }
                }
                let cancel_lbl = if tag.starts_with("crash_") {
                    crate::i18n::tr("common.close", "Close")
                } else {
                    crate::i18n::tr("common.cancel", "Cancel")
                };
                let cancel_r = Rect::new(p.w - 224, p.h - 42, 98, 28);
                let ok_r = Rect::new(p.w - 118, p.h - 42, 102, 28);
                let ok_var = if tag.starts_with("crash_") {
                    ButtonVariant::Primary
                } else if matches!(tone, DialogTone::Error | DialogTone::Warning) {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Primary
                };
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_lbl, ButtonVariant::Secondary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, ok_label, ok_var)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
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
                        .render(comp, theme, p.x, p.y);
                    let in_r = Rect::new(18, 92, p.w - 36, 30);
                    input.render(comp, theme, &self.ui, in_r, p.x, p.y, true, tick);
                }
                let cancel_r = Rect::new(p.w - 224, p.h - 42, 98, 28);
                let ok_r = Rect::new(p.w - 118, p.h - 42, 102, 28);
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Secondary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, ok_label, ButtonVariant::Primary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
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
                    Label::new(Rect::new(14, 42, p.w - 110, 22), &loc_txt)
                        .tone(TextTone::Accent)
                        .render(comp, theme, p.x, p.y);
                }
                let up_r = Rect::new(p.w - 88, 40, 74, 26);
                let up_txt = crate::i18n::tr("dialog.up", "< Up");
                Button::new(ID_BTN_UP, up_r, &up_txt, ButtonVariant::Secondary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);

                if op >= 72 {
                    let list_r = Rect::new(14, 72, p.w - 28, p.h - 158);
                    list.render(comp, theme, &self.ui, list_r, p.x, p.y);

                    let in_r = Rect::new(14, p.h - 78, p.w - 28, 28);
                    filename.render(comp, theme, &self.ui, in_r, p.x, p.y, true, tick);
                }

                let cancel_r = Rect::new(p.w - 224, p.h - 42, 98, 28);
                let ok_r = Rect::new(p.w - 118, p.h - 42, 102, 28);
                let ok_lbl = if *mode == FileDialogMode::SaveAs {
                    crate::i18n::tr("common.save", "Save")
                } else {
                    crate::i18n::tr("common.open", "Open")
                };
                let cancel_txt = crate::i18n::tr("common.cancel", "Cancel");
                Button::new(ID_BTN_CANCEL, cancel_r, &cancel_txt, ButtonVariant::Secondary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
                Button::new(ID_BTN_OK, ok_r, &ok_lbl, ButtonVariant::Primary)
                    .render_animated(comp, theme, &self.ui, p.x, p.y, op, tick);
            }
        }
    }
}
