//! # Calculator Memory Strip & Standard / Advanced Keypad View (`src/views/keypad_view.rs`)

use libartan_ui::{
    draw_button, ButtonVariant, Canvas, PointerEvent, Theme, UiState, ViewTree, WidgetId,
};

use crate::controllers::calc_controller::CalcAction;
use crate::id;
use crate::models::calc_model::{BinaryOp, CalcModel};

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
    Sin,
    Cos,
    Tan,
    Log10,
    Ln,
    Factorial,
    Abs,
    Pow10,
    InsertPi,
    InsertE,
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
            Self::Sin => CalcAction::Sin,
            Self::Cos => CalcAction::Cos,
            Self::Tan => CalcAction::Tan,
            Self::Log10 => CalcAction::Log10,
            Self::Ln => CalcAction::Ln,
            Self::Factorial => CalcAction::Factorial,
            Self::Abs => CalcAction::Abs,
            Self::Pow10 => CalcAction::Pow10,
            Self::InsertPi => CalcAction::InsertPi,
            Self::InsertE => CalcAction::InsertE,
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

const ALL_KEYPAD_SPECS: [KeySpec; 36] = [
    // Standard 24 keys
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
    // Advanced 12 scientific keys
    KeySpec { id: id::KEY_SIN,       label: "sin", variant: ButtonVariant::Subtle,   kind: KeyKind::Sin },
    KeySpec { id: id::KEY_COS,       label: "cos", variant: ButtonVariant::Subtle,   kind: KeyKind::Cos },
    KeySpec { id: id::KEY_TAN,       label: "tan", variant: ButtonVariant::Subtle,   kind: KeyKind::Tan },
    KeySpec { id: id::KEY_PI,        label: "π",   variant: ButtonVariant::Subtle,   kind: KeyKind::InsertPi },
    KeySpec { id: id::KEY_E,         label: "e",   variant: ButtonVariant::Subtle,   kind: KeyKind::InsertE },
    KeySpec { id: id::KEY_POW,       label: "xʸ",  variant: ButtonVariant::Subtle,   kind: KeyKind::Op(BinaryOp::Pow) },
    KeySpec { id: id::KEY_LOG,       label: "log", variant: ButtonVariant::Subtle,   kind: KeyKind::Log10 },
    KeySpec { id: id::KEY_LN,        label: "ln",  variant: ButtonVariant::Subtle,   kind: KeyKind::Ln },
    KeySpec { id: id::KEY_FACT,      label: "n!",  variant: ButtonVariant::Subtle,   kind: KeyKind::Factorial },
    KeySpec { id: id::KEY_ABS,       label: "|x|", variant: ButtonVariant::Subtle,   kind: KeyKind::Abs },
    KeySpec { id: id::KEY_POW10,     label: "10ˣ", variant: ButtonVariant::Subtle,   kind: KeyKind::Pow10 },
    KeySpec { id: id::KEY_MOD,       label: "mod", variant: ButtonVariant::Subtle,   kind: KeyKind::Op(BinaryOp::Mod) },
];

pub fn handle_pointer(tree: &ViewTree, ui: &mut UiState, ev: PointerEvent) -> Option<CalcAction> {
    if !tree.isVisible(id::KEYPAD_GRID) {
        return None;
    }
    let mut triggered = None;
    for spec in &MEM_KEYS {
        if tree.interact(ui, spec.id, ev) {
            triggered = Some(spec.kind.to_action());
        }
    }
    if tree.interact(ui, id::BTN_ANGLE_MODE, ev) {
        triggered = Some(CalcAction::ToggleAngleMode);
    }
    for spec in &ALL_KEYPAD_SPECS {
        if tree.interact(ui, spec.id, ev) {
            triggered = Some(spec.kind.to_action());
        }
    }
    triggered
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    model: &CalcModel,
) {
    if !tree.isVisible(id::KEYPAD_GRID) {
        return;
    }
    for spec in &MEM_KEYS {
        if let Some(node) = tree.getById(spec.id) {
            if node.visible {
                draw_button(canvas, theme, ui, node.id, node.rect, spec.label, spec.variant, 1);
            }
        }
    }
    if let Some(ang) = tree.getById(id::BTN_ANGLE_MODE) {
        if ang.visible {
            let lbl = if model.deg_mode { "DEG" } else { "RAD" };
            draw_button(canvas, theme, ui, ang.id, ang.rect, lbl, ButtonVariant::Operator, 1);
        }
    }
    for spec in &ALL_KEYPAD_SPECS {
        if let Some(node) = tree.getById(spec.id) {
            if node.visible {
                draw_button(canvas, theme, ui, node.id, node.rect, spec.label, spec.variant, 1);
            }
        }
    }
}
