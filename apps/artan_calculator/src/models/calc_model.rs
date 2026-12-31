//! # Exact 128-Bit Fixed-Point Standard & Scientific Calculator Model (`src/models/calc_model.rs`)
//!
//! Uses scaled decimal integer arithmetic (`SCALE = 10^9`, `i128`) with zero
//! floating-point instructions so both standard arithmetic (`0.1 + 0.2 == 0.3`)
//! and scientific functions (`sin`, `cos`, `tan`, `log`, `ln`, `xʸ`, `10ˣ`, `n!`, `mod`)
//! execute deterministically in `#![no_std]`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::data::history_store::MAX_HISTORY_ITEMS;

const SCALE: i128 = 1_000_000_000;
const MAX_ABS_VAL: i128 = 999_999_999_999_999 * SCALE;
const MAX_INPUT_DIGITS: usize = 15;

const PI_FIXED: i128 = 3_141_592_654;
const TWO_PI_FIXED: i128 = 6_283_185_307;
const HALF_PI_FIXED: i128 = 1_570_796_327;
const E_FIXED: i128 = 2_718_281_828;
const LN2_FIXED: i128 = 693_147_181;
const LN10_FIXED: i128 = 2_302_585_093;
const SQRT2_FIXED: i128 = 1_414_213_562;
const INV_SQRT2_FIXED: i128 = 707_106_781;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Mod,
}

impl BinaryOp {
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "×",
            Self::Div => "÷",
            Self::Pow => "^",
            Self::Mod => "mod",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CalcRecord {
    pub expression: String,
    pub result: String,
}

pub struct CalcModel {
    input: String,
    accumulator: Option<i128>,
    pending_op: Option<BinaryOp>,
    expression: String,
    memory: i128,
    has_memory: bool,
    reset_input_on_digit: bool,
    error: Option<&'static str>,
    pub scientific_mode: bool,
    pub deg_mode: bool,
    pub show_history: bool,
    pub history: Vec<CalcRecord>,
}

impl CalcModel {
    pub fn new(scientific_mode: bool, deg_mode: bool, history: Vec<CalcRecord>) -> Self {
        Self {
            input: String::from("0"),
            accumulator: None,
            pending_op: None,
            expression: String::new(),
            memory: 0,
            has_memory: false,
            reset_input_on_digit: false,
            error: None,
            scientific_mode,
            deg_mode,
            show_history: false,
            history,
        }
    }

    pub fn display_value(&self) -> &str {
        self.error.unwrap_or(&self.input)
    }

    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }

    pub fn expression_text(&self) -> &str {
        &self.expression
    }

    pub fn has_memory(&self) -> bool {
        self.has_memory
    }

    pub fn push_history(&mut self, record: CalcRecord) {
        self.history.insert(0, record);
        if self.history.len() > MAX_HISTORY_ITEMS {
            self.history.truncate(MAX_HISTORY_ITEMS);
        }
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
        if self.error.is_some() || self.input == "0" {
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

    fn commit_unary(&mut self, expr: String, res: i128) -> Option<CalcRecord> {
        let res_str = format_fixed(res);
        self.expression = format!("{} =", expr);
        self.input = res_str.clone();
        self.reset_input_on_digit = true;
        Some(CalcRecord {
            expression: expr,
            result: res_str,
        })
    }

    pub fn apply_square(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let expr = format!("sqr({})", format_fixed(val));
        match mul_fixed(val, val) {
            Some(res) => self.commit_unary(expr, res),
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
        let root = match (val as u128).checked_mul(SCALE as u128) {
            Some(s) => isqrt_u128(s) as i128,
            None => {
                let s1 = isqrt_u128(val as u128);
                let s2 = isqrt_u128(SCALE as u128);
                s1.saturating_mul(s2) as i128
            }
        };
        self.commit_unary(expr, root)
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
            Some(res) => self.commit_unary(expr, res),
            None => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn apply_abs(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let expr = format!("abs({})", format_fixed(val));
        self.commit_unary(expr, val.abs())
    }

    fn angle_to_rad(&self, val: i128) -> i128 {
        if self.deg_mode {
            let deg_rem = val % (360 * SCALE);
            (deg_rem * PI_FIXED) / (180 * SCALE)
        } else {
            val
        }
    }

    pub fn apply_sin(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let tag = if self.deg_mode { "sin_d" } else { "sin" };
        let expr = format!("{}({})", tag, format_fixed(val));
        let rad = self.angle_to_rad(val);
        let mut res = sin_fixed(rad);
        if res.abs() <= 4 {
            res = 0;
        }
        self.commit_unary(expr, res)
    }

    pub fn apply_cos(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let tag = if self.deg_mode { "cos_d" } else { "cos" };
        let expr = format!("{}({})", tag, format_fixed(val));
        let rad = self.angle_to_rad(val);
        let mut res = cos_fixed(rad);
        if res.abs() <= 4 {
            res = 0;
        }
        self.commit_unary(expr, res)
    }

    pub fn apply_tan(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let tag = if self.deg_mode { "tan_d" } else { "tan" };
        let expr = format!("{}({})", tag, format_fixed(val));
        let rad = self.angle_to_rad(val);
        let s = sin_fixed(rad);
        let c = cos_fixed(rad);
        if c.abs() <= 8 {
            self.error = Some("Undefined");
            return None;
        }
        match div_fixed(s, c) {
            Some(mut res) => {
                if res.abs() <= 4 {
                    res = 0;
                }
                self.commit_unary(expr, res)
            }
            None => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn apply_ln(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        if val <= 0 {
            self.error = Some("Invalid input");
            return None;
        }
        let expr = format!("ln({})", format_fixed(val));
        match ln_fixed(val) {
            Some(res) => self.commit_unary(expr, res),
            None => {
                self.error = Some("Invalid input");
                None
            }
        }
    }

    pub fn apply_log10(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        if val <= 0 {
            self.error = Some("Invalid input");
            return None;
        }
        let expr = format!("log({})", format_fixed(val));
        let Some(ln_v) = ln_fixed(val) else {
            self.error = Some("Invalid input");
            return None;
        };
        match div_fixed(ln_v, LN10_FIXED) {
            Some(res) => self.commit_unary(expr, res),
            None => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn apply_pow10(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        let expr = format!("10^({})", format_fixed(val));
        match pow_fixed(10 * SCALE, val) {
            Some(res) => self.commit_unary(expr, res),
            None => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn apply_factorial(&mut self) -> Option<CalcRecord> {
        if self.error.is_some() {
            return None;
        }
        let val = parse_fixed(&self.input)?;
        if val < 0 || val % SCALE != 0 {
            self.error = Some("Invalid input");
            return None;
        }
        let n = val / SCALE;
        if n > 17 {
            self.error = Some("Overflow");
            return None;
        }
        let mut acc: i128 = 1;
        for k in 2..=n {
            acc = acc.saturating_mul(k);
        }
        let expr = format!("{}!", n);
        match acc.checked_mul(SCALE) {
            Some(res) if res <= MAX_ABS_VAL => self.commit_unary(expr, res),
            _ => {
                self.error = Some("Overflow");
                None
            }
        }
    }

    pub fn insert_pi(&mut self) {
        self.error = None;
        self.input = format_fixed(PI_FIXED);
        self.reset_input_on_digit = true;
    }

    pub fn insert_e(&mut self) {
        self.error = None;
        self.input = format_fixed(E_FIXED);
        self.reset_input_on_digit = true;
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

    /// Restores a complete history record (expression + result) onto the calculator display.
    pub fn load_record(&mut self, rec: &CalcRecord) {
        self.error = None;
        self.accumulator = None;
        self.pending_op = None;
        self.expression = if rec.expression.is_empty() {
            String::new()
        } else if rec.expression.ends_with('=') {
            rec.expression.clone()
        } else {
            format!("{} =", rec.expression)
        };
        self.input = String::from(rec.result.trim());
        if self.input.is_empty() {
            self.input.push('0');
        }
        self.reset_input_on_digit = true;
    }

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
        BinaryOp::Pow => pow_fixed(a, b).ok_or("Overflow")?,
        BinaryOp::Mod => {
            if b == 0 {
                return Err("Cannot divide by zero");
            }
            a % b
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

fn sin_fixed(rad: i128) -> i128 {
    let mut r = rad % TWO_PI_FIXED;
    if r > PI_FIXED {
        r -= TWO_PI_FIXED;
    } else if r < -PI_FIXED {
        r += TWO_PI_FIXED;
    }
    if r > HALF_PI_FIXED {
        r = PI_FIXED - r;
    } else if r < -HALF_PI_FIXED {
        r = -PI_FIXED - r;
    }
    let Some(r2) = mul_fixed(r, r) else {
        return 0;
    };
    let mut term = r;
    let mut sum = r;
    for k in 1..=8i128 {
        let denom = (2 * k) * (2 * k + 1);
        let Some(next) = mul_fixed(term, r2) else {
            break;
        };
        term = -next / denom;
        sum += term;
        if term == 0 {
            break;
        }
    }
    sum.clamp(-SCALE, SCALE)
}

fn cos_fixed(rad: i128) -> i128 {
    sin_fixed(rad + HALF_PI_FIXED)
}

fn ln_fixed(x: i128) -> Option<i128> {
    if x <= 0 {
        return None;
    }
    let mut y = x;
    let mut k: i128 = 0;
    while y > SQRT2_FIXED {
        y = (y + 1) / 2;
        k += 1;
    }
    while y < INV_SQRT2_FIXED {
        y = y.checked_mul(2)?;
        k -= 1;
    }
    let u = div_fixed(y - SCALE, y + SCALE)?;
    let u2 = mul_fixed(u, u)?;
    let mut term = u;
    let mut sum = 0i128;
    for n in 0..10i128 {
        sum += term / (2 * n + 1);
        term = mul_fixed(term, u2)?;
        if term == 0 {
            break;
        }
    }
    Some(2 * sum + k * LN2_FIXED)
}

fn exp_fixed(x: i128) -> Option<i128> {
    if x > 34 * SCALE {
        return None;
    }
    if x < -25 * SCALE {
        return Some(0);
    }
    let half = LN2_FIXED / 2;
    let k = (x + if x >= 0 { half } else { -half }) / LN2_FIXED;
    let r = x - k * LN2_FIXED;

    let mut term = SCALE;
    let mut sum = SCALE;
    for n in 1..=14i128 {
        term = mul_fixed(term, r)? / n;
        sum += term;
        if term == 0 {
            break;
        }
    }

    let mut res = sum;
    if k > 0 {
        for _ in 0..k {
            res = res.checked_mul(2)?;
            if res.abs() > MAX_ABS_VAL {
                return None;
            }
        }
    } else if k < 0 {
        for _ in 0..(-k) {
            res = (res + 1) / 2;
        }
    }
    Some(res)
}

fn pow_fixed(base: i128, exp: i128) -> Option<i128> {
    if exp == 0 {
        return Some(SCALE);
    }
    if base == 0 {
        return if exp > 0 { Some(0) } else { None };
    }
    if exp % SCALE == 0 {
        let mut n = exp / SCALE;
        let inv = n < 0;
        if inv {
            n = -n;
        }
        if n > 64 && base.abs() > SCALE {
            return None;
        }
        let mut acc = SCALE;
        let mut cur = base;
        while n > 0 {
            if (n & 1) != 0 {
                acc = mul_fixed(acc, cur)?;
            }
            n >>= 1;
            if n > 0 {
                cur = mul_fixed(cur, cur)?;
            }
        }
        if inv {
            div_fixed(SCALE, acc)
        } else {
            Some(acc)
        }
    } else {
        if base < 0 {
            return None;
        }
        let lnb = ln_fixed(base)?;
        let prod = mul_fixed(exp, lnb)?;
        exp_fixed(prod)
    }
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

fn parse_fixed(s: &str) -> Option<i128> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    let (neg, body) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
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

fn format_fixed(val: i128) -> String {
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
