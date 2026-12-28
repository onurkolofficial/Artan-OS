//! # Calculator Memory Strip & Tactile Keypad View (`src/views/keypad_view.rs`)

use libartan_ui::{
    draw_button, ButtonVariant, Canvas, PointerEvent, Theme, UiState, ViewTree, WidgetId,
};

use crate::controllers::calc_controller::CalcAction;
use crate::id;
use crate::models::calc_model::BinaryOp;

struct KeySpec {
    id: WidgetId,
    label: &'static str,
    variant: ButtonVariant,
    kind: KeyKind,
}

#[derive(Clone, Copy)]
enum KeyKind {
    Digit(char),
    Decimal,
    Op(BinaryOp),
    Equals,
    ClearAll,
    ClearEntry,
    Backspace,
    ToggleSign,
    Percent,
    Square,
    Sqrt,
    Reciprocal,
    MemClear,
    MemRecall,
    MemAdd,
    MemSub,
}

impl KeyKind {
    fn to_action(self) -> CalcAction {
        match self {
            Self::Digit(c) => CalcAction::Digit(c),
            Self::Decimal => CalcAction::Decimal,
            Self::Op(op) => CalcAction::Op(op),
            Self::Equals => CalcAction::Equals,
            Self::ClearAll => CalcAction::ClearAll,
            Self::ClearEntry => CalcAction::ClearEntry,
            Self::Backspace => CalcAction::Backspace,
            Self::ToggleSign => CalcAction::ToggleSign,
            Self::Percent => CalcAction::Percent,
            Self::Square => CalcAction::Square,
            Self::Sqrt => CalcAction::Sqrt,
            Self::Reciprocal => CalcAction::Reciprocal,
            Self::MemClear => CalcAction::MemClear,
            Self::MemRecall => CalcAction::MemRecall,
            Self::MemAdd => CalcAction::MemAdd,
            Self::MemSub => CalcAction::MemSub,
        }
    }
}

const MEM_KEYS: [KeySpec; 4] = [
    KeySpec { id: id::MEM_MC,  label: "MC", variant: ButtonVariant::Subtle, kind: KeyKind::MemClear },
    KeySpec { id: id::MEM_MR,  label: "MR", variant: ButtonVariant::Subtle, kind: KeyKind::MemRecall },
    KeySpec { id: id::MEM_ADD, label: "M+", variant: ButtonVariant::Subtle, kind: KeyKind::MemAdd },
    KeySpec { id: id::MEM_SUB, label: "M-", variant: ButtonVariant::Subtle, kind: KeyKind::MemSub },
];

const KEYPAD_KEYS: [KeySpec; 24] = [
    KeySpec { id: id::KEY_PERCENT,   label: "%",   variant: ButtonVariant::Subtle,   kind: KeyKind::Percent },
    KeySpec { id: id::KEY_CE,        label: "CE",  variant: ButtonVariant::Subtle,   kind: KeyKind::ClearEntry },
    KeySpec { id: id::KEY_C,         label: "C",   variant: ButtonVariant::Danger,   kind: KeyKind::ClearAll },
    KeySpec { id: id::KEY_BACKSPACE, label: "←",   variant: ButtonVariant::Subtle,   kind: KeyKind::Backspace },
    KeySpec { id: id::KEY_RECIP,     label: "1/x", variant: ButtonVariant::Subtle,   kind: KeyKind::Reciprocal },
    KeySpec { id: id::KEY_SQR,       label: "x²",  variant: ButtonVariant::Subtle,   kind: KeyKind::Square },
    KeySpec { id: id::KEY_SQRT,      label: "√",   variant: ButtonVariant::Subtle,   kind: KeyKind::Sqrt },
    KeySpec { id: id::KEY_DIV,       label: "÷",   variant: ButtonVariant::Operator, kind: KeyKind::Op(BinaryOp::Div) },
    KeySpec { id: id::KEY_7,         label: "7",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('7') },
    KeySpec { id: id::KEY_8,         label: "8",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('8') },
    KeySpec { id: id::KEY_9,         label: "9",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('9') },
    KeySpec { id: id::KEY_MUL,       label: "×",   variant: ButtonVariant::Operator, kind: KeyKind::Op(BinaryOp::Mul) },
    KeySpec { id: id::KEY_4,         label: "4",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('4') },
    KeySpec { id: id::KEY_5,         label: "5",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('5') },
    KeySpec { id: id::KEY_6,         label: "6",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('6') },
    KeySpec { id: id::KEY_SUB,       label: "-",   variant: ButtonVariant::Operator, kind: KeyKind::Op(BinaryOp::Sub) },
    KeySpec { id: id::KEY_1,         label: "1",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('1') },
    KeySpec { id: id::KEY_2,         label: "2",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('2') },
    KeySpec { id: id::KEY_3,         label: "3",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('3') },
    KeySpec { id: id::KEY_ADD,       label: "+",   variant: ButtonVariant::Operator, kind: KeyKind::Op(BinaryOp::Add) },
    KeySpec { id: id::KEY_SIGN,      label: "±",   variant: ButtonVariant::Standard, kind: KeyKind::ToggleSign },
    KeySpec { id: id::KEY_0,         label: "0",   variant: ButtonVariant::Standard, kind: KeyKind::Digit('0') },
    KeySpec { id: id::KEY_DOT,       label: ".",   variant: ButtonVariant::Standard, kind: KeyKind::Decimal },
    KeySpec { id: id::KEY_EQ,        label: "=",   variant: ButtonVariant::Primary,  kind: KeyKind::Equals },
];

pub fn handle_pointer(tree: &ViewTree, ui: &mut UiState, ev: PointerEvent) -> Option<CalcAction> {
    let mut triggered = None;
    for spec in &MEM_KEYS {
        if tree.interact(ui, spec.id, ev) {
            triggered = Some(spec.kind.to_action());
        }
    }
    if !tree.isVisible(id::KEYPAD_GRID) {
        return triggered;
    }
    for spec in &KEYPAD_KEYS {
        if tree.interact(ui, spec.id, ev) {
            triggered = Some(spec.kind.to_action());
        }
    }
    triggered
}

pub fn render(canvas: &mut Canvas<'_>, theme: &Theme, ui: &UiState, tree: &ViewTree) {
    for spec in &MEM_KEYS {
        if let Some(node) = tree.getById(spec.id) {
            if node.visible {
                draw_button(canvas, theme, ui, node.id, node.rect, spec.label, spec.variant, 1);
            }
        }
    }
    if !tree.isVisible(id::KEYPAD_GRID) {
        return;
    }
    for spec in &KEYPAD_KEYS {
        if let Some(node) = tree.getById(spec.id) {
            if node.visible {
                draw_button(canvas, theme, ui, node.id, node.rect, spec.label, spec.variant, 1);
            }
        }
    }
}
