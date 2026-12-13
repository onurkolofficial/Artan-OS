//! # Exact 128-Bit Fixed-Point Calculator Engine (`core/engine.rs`)
//!
//! Uses exact scaled decimal arithmetic (`scale = 10^9`, `i128`) so `0.1 + 0.2 == 0.3`
//! cleanly with zero floating-point drift and zero x87/SSE register dependencies.

use alloc::format;
use alloc::string::String;

/// Decimal fixed-point scale (`1_000_000_000` = 9 fractional digits).
const SCALE: i128 = 1_000_000_000;
const MAX_ABS_VAL: i128 = 999_999_999_999_999 * SCALE;
const MAX_INPUT_DIGITS: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl BinaryOp {
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "×",
            Self::Div => "÷",
        }
    }
}

/// Completed calculation entry returned when `=` evaluates cleanly.
#[derive(Debug, Clone)]
pub struct CalcRecord {
    pub expression: String,
    pub result: String,
}

/// Stateful desktop calculator core engine.
pub struct CalculatorEngine {
    input: String,
    accumulator: Option<i128>,
    pending_op: Option<BinaryOp>,
    expression: String,
    memory: i128,
    has_memory: bool,
    reset_input_on_digit: bool,
    error: Option<&'static str>,
}

impl CalculatorEngine {
    pub fn new() -> Self {
        Self {
            input: String::from("0"),
            accumulator: None,
            pending_op: None,
            expression: String::new(),
            memory: 0,
            has_memory: false,
            reset_input_on_digit: false,
            error: None,
        }
    }

    pub fn display_value(&self) -> &str {
        if let Some(err) = self.error {
            err
        } else {
            &self.input
        }
    }

    pub fn expression_text(&self) -> &str {
        &self.expression
    }

    pub fn has_memory(&self) -> bool {
        self.has_memory
    }

    pub fn clear_all(&mut self) {
        self.input.clear();
        self.input.push('0');
        self.accumulator = None;
        self.pending_op = None;
        self.expression.clear();
        self.reset_input_on_digit = false;
        self.error = None;
    }

    pub fn clear_entry(&mut self) {
        self.error = None;
        self.input.clear();
        self.input.push('0');
        self.reset_input_on_digit = false;
    }

    pub fn backspace(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        if self.reset_input_on_digit {
            return;
        }
        self.input.pop();
        if self.input.is_empty() || self.input == "-" {
            self.input.clear();
            self.input.push('0');
        }
    }

    pub fn push_digit(&mut self, d: char) {
        if !d.is_ascii_digit() {
            return;
        }
        if self.error.is_some() {
            self.clear_all();
        }
        if self.reset_input_on_digit {
            self.input.clear();
            self.reset_input_on_digit = false;
        }
        if self.input == "0" {
            self.input.clear();
        }
        let digit_count = self.input.chars().filter(|c| c.is_ascii_digit()).count();
        if digit_count < MAX_INPUT_DIGITS {
            self.input.push(d);
        }
    }

    pub fn push_decimal(&mut self) {
        if self.error.is_some() {
            self.clear_all();
        }
        if self.reset_input_on_digit {
            self.input.clear();
            self.input.push('0');
            self.reset_input_on_digit = false;
        }
        if !self.input.contains('.') {
            if self.input.is_empty() {
                self.input.push('0');
            }
            self.input.push('.');
        }
    }

    pub fn toggle_sign(&mut self) {
        if self.error.is_some() {
            return;
        }
        if self.input == "0" {
            return;
        }
        if self.input.starts_with('-') {
            self.input.remove(0);
        } else {
            self.input.insert(0, '-');
        }
    }

    pub fn apply_percent(&mut self) {
        if self.error.is_some() {
            return;
        }
        let Some(val) = parse_fixed(&self.input) else {
            self.error = Some("Invalid input");
            return;
        };
        let res = if let (Some(acc), Some(BinaryOp::Add | BinaryOp::Sub)) =
            (self.accumulator, self.pending_op)
        {
            match mul_fixed(acc, val / 100) {
                Some(v) => v,
                None => {
                    self.error = Some("Overflow");
                    return;
                }
            }
        } else {
            val / 100
        };
        self.input = format_fixed(res);
    }

    pub fn apply_square(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let expr = format!("sqr({})", format_fixed(val));
        match mul_fixed(val, val) {
            Some(res) => {
                let res_str = format_fixed(res);
                self.expression = format!("{} =", expr);
                self.input = res_str.clone();
                self.reset_input_on_digit = true;
                Some(CalcRecord {
                    expression: expr,
                    result: res_str,
                })
            }
            None => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn apply_sqrt(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        if val < 0 {
            self.error = Some("Invalid input");
            return None;
        }
        let expr = format!("√({})", format_fixed(val));
        // sqrt(val / SCALE) * SCALE = sqrt(val * SCALE)
        let scaled = (val as u128).checked_mul(SCALE as u128);
        let root = match scaled {
            Some(s) => isqrt_u128(s) as i128,
            None => {
                // Fallback for very large values: sqrt(val) * sqrt(SCALE)
                let s1 = isqrt_u128(val as u128);
                let s2 = isqrt_u128(SCALE as u128);
                (s1.saturating_mul(s2)) as i128
            }
        };
        let res_str = format_fixed(root);
        self.expression = format!("{} =", expr);
        self.input = res_str.clone();
        self.reset_input_on_digit = true;
        Some(CalcRecord {
            expression: expr,
            result: res_str,
        })
    }

    pub fn apply_reciprocal(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        if val == 0 {
            self.error = Some("Cannot divide by zero");
            return None;
        }
        let expr = format!("1/({})", format_fixed(val));
        match div_fixed(SCALE, val) {
            Some(res) => {
                let res_str = format_fixed(res);
                self.expression = format!("{} =", expr);
                self.input = res_str.clone();
                self.reset_input_on_digit = true;
                Some(CalcRecord {
                    expression: expr,
                    result: res_str,
                })
            }
            None => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn set_operator(&mut self, op: BinaryOp) {
        if self.error.is_some() {
            self.clear_all();
        }
        let Some(current) = parse_fixed(&self.input) else {
            self.error = Some("Invalid input");
            return;
        };

        if let (Some(acc), Some(prev_op)) = (self.accumulator, self.pending_op) {
            if !self.reset_input_on_digit {
                match eval_binary(acc, current, prev_op) {
                    Ok(res) => {
                        self.accumulator = Some(res);
                        self.input = format_fixed(res);
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.accumulator = None;
                        self.pending_op = None;
                        self.expression.clear();
                        return;
                    }
                }
            }
        } else {
            self.accumulator = Some(current);
        }

        self.pending_op = Some(op);
        let left = format_fixed(self.accumulator.unwrap_or(0));
        self.expression = format!("{} {}", left, op.symbol());
        self.reset_input_on_digit = true;
    }

    pub fn evaluate(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            self.clear_all();
            return None;
        }
        let (Some(acc), Some(op)) = (self.accumulator, self.pending_op) else {
            return None;
        };
        let Some(rhs) = parse_fixed(&self.input) else {
            self.error = Some("Invalid input");
            return None;
        };

        let expr = format!("{} {} {}", format_fixed(acc), op.symbol(), format_fixed(rhs));
        match eval_binary(acc, rhs, op) {
            Ok(res) => {
                let res_str = format_fixed(res);
                self.expression = format!("{} =", expr);
                self.input = res_str.clone();
                self.accumulator = None;
                self.pending_op = None;
                self.reset_input_on_digit = true;
                Some(CalcRecord {
                    expression: expr,
                    result: res_str,
                })
            }
            Err(e) => {
                self.error = Some(e);
                self.accumulator = None;
                self.pending_op = None;
                self.expression.clear();
                self.reset_input_on_digit = true;
                None
            }
        }
    }

    /// Loads a previously calculated result string back into the display input.
    pub fn load_value(&mut self, value: &str) {
        self.error = None;
        self.input = String::from(value.trim());
        if self.input.is_empty() {
            self.input.push('0');
        }
        self.reset_input_on_digit = false;
    }

    // Memory register actions (MC, MR, M+, M-)
    pub fn memory_clear(&mut self) {
        self.memory = 0;
        self.has_memory = false;
    }

    pub fn memory_recall(&mut self) {
        if self.has_memory {
            self.error = None;
            self.input = format_fixed(self.memory);
            self.reset_input_on_digit = true;
        }
    }

    pub fn memory_add(&mut self) {
        if let Some(v) = parse_fixed(&self.input) {
            if let Some(sum) = self.memory.checked_add(v) {
                self.memory = sum;
                self.has_memory = true;
                self.reset_input_on_digit = true;
            }
        }
    }

    pub fn memory_sub(&mut self) {
        if let Some(v) = parse_fixed(&self.input) {
            if let Some(diff) = self.memory.checked_sub(v) {
                self.memory = diff;
                self.has_memory = true;
                self.reset_input_on_digit = true;
            }
        }
    }
}

fn eval_binary(a: i128, b: i128, op: BinaryOp) -> Result<i128, &'static str> {
    let val = match op {
        BinaryOp::Add => a.checked_add(b).ok_or("Overflow")?,
        BinaryOp::Sub => a.checked_sub(b).ok_or("Overflow")?,
        BinaryOp::Mul => mul_fixed(a, b).ok_or("Overflow")?,
        BinaryOp::Div => {
            if b == 0 {
                return Err("Cannot divide by zero");
            }
            div_fixed(a, b).ok_or("Overflow")?
        }
    };
    if val.abs() > MAX_ABS_VAL {
        Err("Overflow")
    } else {
        Ok(val)
    }
}

fn mul_fixed(a: i128, b: i128) -> Option<i128> {
    let neg = (a < 0) ^ (b < 0);
    let ua = a.unsigned_abs();
    let ub = b.unsigned_abs();
    let sc = SCALE as u128;

    let a_int = ua / sc;
    let a_frac = ua % sc;
    let b_int = ub / sc;
    let b_frac = ub % sc;

    // Exact fixed-point product without intermediate u128 overflow:
    // (a_int*S + a_frac)*(b_int*S + b_frac)/S
    let t1 = a_int.checked_mul(b_int)?.checked_mul(sc)?;
    let t2 = a_int.checked_mul(b_frac)?;
    let t3 = a_frac.checked_mul(b_int)?;
    let t4 = (a_frac * b_frac + sc / 2) / sc;

    let total = t1.checked_add(t2)?.checked_add(t3)?.checked_add(t4)?;
    if total > MAX_ABS_VAL as u128 {
        return None;
    }
    Some(if neg { -(total as i128) } else { total as i128 })
}

fn div_fixed(a: i128, b: i128) -> Option<i128> {
    if b == 0 {
        return None;
    }
    let neg = (a < 0) ^ (b < 0);
    let ua = a.unsigned_abs();
    let ub = b.unsigned_abs();
    let sc = SCALE as u128;

    let q_int = ua / ub;
    let rem = ua % ub;
    let q_frac = if let Some(num) = rem.checked_mul(sc) {
        (num + ub / 2) / ub
    } else {
        // Reduce numerator/denominator by 1000 if rem is huge
        let r2 = rem / 1000;
        let b2 = (ub / 1000).max(1);
        r2.checked_mul(sc)? / b2
    };

    let total = q_int.checked_mul(sc)?.checked_add(q_frac)?;
    if total > MAX_ABS_VAL as u128 {
        return None;
    }
    Some(if neg { -(total as i128) } else { total as i128 })
}

fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros() + 1) / 2);
    loop {
        let nx = (x + n / x) / 2;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

pub fn parse_fixed(s: &str) -> Option<i128> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    let (neg, body) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else {
        (false, trimmed)
    };

    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };

    let mut int_val: i128 = 0;
    for ch in int_part.chars() {
        let d = ch.to_digit(10)? as i128;
        int_val = int_val.checked_mul(10)?.checked_add(d)?;
    }

    let mut frac_val: i128 = 0;
    let mut mult: i128 = SCALE / 10;
    for ch in frac_part.chars() {
        let d = ch.to_digit(10)? as i128;
        if mult > 0 {
            frac_val += d * mult;
            mult /= 10;
        }
    }

    let total = int_val.checked_mul(SCALE)?.checked_add(frac_val)?;
    Some(if neg { -total } else { total })
}

pub fn format_fixed(val: i128) -> String {
    if val == 0 {
        return String::from("0");
    }
    let neg = val < 0;
    let abs = val.unsigned_abs();
    let sc = SCALE as u128;
    let int_part = abs / sc;
    let frac_part = abs % sc;

    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&format!("{}", int_part));

    if frac_part != 0 {
        let mut frac_str = format!("{:09}", frac_part);
        while frac_str.ends_with('0') {
            frac_str.pop();
        }
        if !frac_str.is_empty() {
            out.push('.');
            out.push_str(&frac_str);
        }
    }
    out
}
