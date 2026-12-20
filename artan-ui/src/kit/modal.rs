//! # Artan UI Unified Modal Dialog Component (`artan-ui/src/kit/modal.rs`)

use alloc::string::String;

use crate::color::{Color, Rect, Theme};
use crate::keys;
use crate::kit::button::{draw_button, ButtonVariant, BUTTON_HEIGHT};
use crate::kit::textinput::TextInput;
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

const ID_MODAL_OK: WidgetId = 900_901;
const ID_MODAL_CANCEL: WidgetId = 900_902;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    Alert,
    Confirm,
    Prompt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalResult {
    None,
    Cancelled,
    Confirmed(u32, String),
}

/// In-app dimmed backdrop modal dialog (`Alert`, `Confirm`, or `Prompt` with `TextInput`).
#[derive(Debug, Clone)]
pub struct ModalDialog {
    pub open: bool,
    pub tag: u32,
    pub kind: ModalKind,
    pub title: String,
    pub body: String,
    pub ok_label: String,
    pub cancel_label: String,
    pub input: TextInput,
}

impl Default for ModalDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl ModalDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            tag: 0,
            kind: ModalKind::Alert,
            title: String::new(),
            body: String::new(),
            ok_label: String::from("OK"),
            cancel_label: String::from("Cancel"),
            input: TextInput::new(""),
        }
    }

    pub fn open_prompt(
        &mut self,
        tag: u32,
        title: &str,
        body: &str,
        initial: &str,
        placeholder: &str,
        ok_label: &str,
    ) {
        self.open = true;
        self.tag = tag;
        self.kind = ModalKind::Prompt;
        self.title = String::from(title);
        self.body = String::from(body);
        self.ok_label = String::from(ok_label);
        self.cancel_label = String::from("Cancel");
        self.input = TextInput::new(placeholder);
        self.input.set_text(initial);
        self.input.focused = true;
        if !initial.is_empty() {
            self.input.select_all_text();
        }
    }

    pub fn open_confirm(&mut self, tag: u32, title: &str, body: &str, ok_label: &str) {
        self.open = true;
        self.tag = tag;
        self.kind = ModalKind::Confirm;
        self.title = String::from(title);
        self.body = String::from(body);
        self.ok_label = String::from(ok_label);
        self.cancel_label = String::from("Cancel");
    }

    pub fn open_alert(&mut self, tag: u32, title: &str, body: &str) {
        self.open = true;
        self.tag = tag;
        self.kind = ModalKind::Alert;
        self.title = String::from(title);
        self.body = String::from(body);
        self.ok_label = String::from("OK");
    }

    fn card_rect(win_w: i32, win_h: i32, kind: ModalKind) -> Rect {
        let cw = (win_w - 64).clamp(280, 440);
        let ch = match kind {
            ModalKind::Prompt => 190,
            ModalKind::Confirm | ModalKind::Alert => 152,
        };
        Rect::new((win_w - cw) / 2, (win_h - ch) / 2, cw, ch)
    }

    pub fn interact(
        &mut self,
        win_w: i32,
        win_h: i32,
        ui: &mut UiState,
        ev: PointerEvent,
    ) -> ModalResult {
        if !self.open {
            return ModalResult::None;
        }
        let card = Self::card_rect(win_w, win_h, self.kind);
        if self.kind == ModalKind::Prompt {
            let inp_r = Rect::new(card.x + 18, card.y + 84, card.w - 36, 34);
            let _ = self.input.interact(inp_r, ev);
        }
        let ok_r = Rect::new(card.right() - 108, card.bottom() - 46, 90, BUTTON_HEIGHT);
        let cancel_r = Rect::new(ok_r.x - 98, card.bottom() - 46, 90, BUTTON_HEIGHT);

        if ui.interact(ID_MODAL_OK, ok_r, ev) {
            self.open = false;
            return ModalResult::Confirmed(self.tag, self.input.text.clone());
        }
        if self.kind != ModalKind::Alert && ui.interact(ID_MODAL_CANCEL, cancel_r, ev) {
            self.open = false;
            return ModalResult::Cancelled;
        }
        ModalResult::None
    }

    pub fn handle_key(&mut self, ch: char) -> (bool, ModalResult) {
        if !self.open {
            return (false, ModalResult::None);
        }
        if ch == keys::ESC {
            self.open = false;
            return (true, ModalResult::Cancelled);
        }
        if self.kind == ModalKind::Prompt {
            let (dirty, enter) = self.input.handle_key(ch);
            if enter {
                self.open = false;
                return (true, ModalResult::Confirmed(self.tag, self.input.text.clone()));
            }
            return (dirty, ModalResult::None);
        }
        if ch == keys::ENTER {
            self.open = false;
            return (true, ModalResult::Confirmed(self.tag, String::new()));
        }
        (false, ModalResult::None)
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        if !self.open {
            return;
        }
        let w = painter.width();
        let h = painter.height();
        painter.fill_rect(Rect::new(0, 0, w, h), Color::rgba(0, 0, 0, 128));

        let card = Self::card_rect(w, h, self.kind);
        painter.fill_rounded_rect(
            Rect::new(card.x + 3, card.y + 6, card.w, card.h),
            14,
            Color::rgba(0, 0, 0, 95),
        );
        painter.fill_rounded_rect(card, 12, theme.surface.with_alpha(252));
        painter.stroke_rounded_rect(card, 12, theme.border.with_alpha(165));

        painter.draw_text(card.x + 18, card.y + 18, &self.title, theme.text_primary, card.w - 36);
        let mut by = card.y + 46;
        for line in self.body.lines().take(2) {
            painter.draw_text(card.x + 18, by, line, theme.text_muted, card.w - 36);
            by += 18;
        }

        if self.kind == ModalKind::Prompt {
            let inp_r = Rect::new(card.x + 18, card.y + 84, card.w - 36, 34);
            self.input.draw(painter, theme, inp_r);
        }

        let ok_r = Rect::new(card.right() - 108, card.bottom() - 46, 90, BUTTON_HEIGHT);
        let cancel_r = Rect::new(ok_r.x - 98, card.bottom() - 46, 90, BUTTON_HEIGHT);
        if self.kind != ModalKind::Alert {
            draw_button(
                painter,
                theme,
                ui,
                ID_MODAL_CANCEL,
                cancel_r,
                &self.cancel_label,
                ButtonVariant::Standard,
                1,
            );
        }
        draw_button(
            painter,
            theme,
            ui,
            ID_MODAL_OK,
            ok_r,
            &self.ok_label,
            ButtonVariant::Primary,
            1,
        );
    }
}
