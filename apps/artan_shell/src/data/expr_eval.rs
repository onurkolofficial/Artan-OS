//! # Pure-integer Spotlight expression evaluator (`apps/artan_shell/src/data/expr_eval.rs`)

/// Pure-integer Spotlight inline calculator (`+`, `-`, `*`, `/`, `%`, parentheses). Zero floats, zero panics.
pub fn eval_spotlight_math(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() || !s.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%')) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut pos = 0usize;
    let val = parse_add(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() {
        Some(val)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_add(b: &[u8], pos: &mut usize) -> Option<i64> {
    let mut lhs = parse_mul(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs = lhs.checked_add(parse_mul(b, pos)?)?;
            }
            b'-' => {
                *pos += 1;
                lhs = lhs.checked_sub(parse_mul(b, pos)?)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_mul(b: &[u8], pos: &mut usize) -> Option<i64> {
    let mut lhs = parse_unary(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs = lhs.checked_mul(parse_unary(b, pos)?)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_unary(b, pos)?;
                if rhs == 0 {
                    return None;
                }
                lhs = lhs.checked_div(rhs)?;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_unary(b, pos)?;
                if rhs == 0 {
                    return None;
                }
                lhs = lhs.checked_rem(rhs)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_unary(b: &[u8], pos: &mut usize) -> Option<i64> {
    skip_ws(b, pos);
    if *pos < b.len() && b[*pos] == b'-' {
        *pos += 1;
        return parse_unary(b, pos)?.checked_neg();
    }
    if *pos < b.len() && b[*pos] == b'+' {
        *pos += 1;
        return parse_unary(b, pos);
    }
    parse_atom(b, pos)
}

fn parse_atom(b: &[u8], pos: &mut usize) -> Option<i64> {
    skip_ws(b, pos);
    if *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let v = parse_add(b, pos)?;
        skip_ws(b, pos);
        if *pos >= b.len() || b[*pos] != b')' {
            return None;
        }
        *pos += 1;
        return Some(v);
    }
    let start = *pos;
    let mut val: i64 = 0;
    while *pos < b.len() && b[*pos].is_ascii_digit() {
        val = val.checked_mul(10)?.checked_add((b[*pos] - b'0') as i64)?;
        *pos += 1;
    }
    if *pos == start {
        None
    } else {
        Some(val)
    }
}
