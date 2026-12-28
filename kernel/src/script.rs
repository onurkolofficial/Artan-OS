//! # Artan OS Scripting Engine (`.artsc` — Phase 26A)
//!
//! Pure `#![no_std]` + `alloc`, zero-float scripting interpreter for both
//! standalone **Artan Script (`.artsc`)** files and the persistent interactive
//! **Terminal** session:
//! - Comments (`# ...`, optional `#!/System/artsc` header)
//! - Variables (`set x = ...`, `let x = ...`, `unset x`, `vars`) and built-ins
//!   (`$?`, `$0..$9`, `$#`, `$@`, `$CWD`, `$USER`, `$HOME`, `$OS_VERSION`,
//!    `$UPTIME_MS`, `$DATE`, `$TIME`, `$THEME`)
//! - Quote-aware interpolation (`'literal'`, `"$var"`, `${var}`)
//! - Pure-integer arithmetic (`$((a + b * 2))` — checked `i64`, zero div-by-zero panics)
//! - Command substitution (`$(cmd args...)`)
//! - Control flow (`if` / `elif` / `else` / `end`, `while ... end`, `for v in ... end`,
//!   `for i in 1..10 end`, `break`, `continue`)
//! - Subroutines (`fn name ... end`, `return [code]`, `exit [code]`)
//! - Interactive sourcing (`source <script.artsc>` / `. <script.artsc>`)
//! - Command chaining (`&&`, `||`, `;`) and seamless dispatch to all Artan shell commands
//!   (including `|` pipes and `>` / `>>` redirection).
//! - Hard safety guards (`MAX_STEPS = 10_000`, `MAX_CALL_DEPTH = 16`) so runaway scripts
//!   can never freeze or overflow the kernel stack.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::drivers::{rtc, timer};
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::security;
use crate::serial_println;
use crate::shell::{self, ShellSink, StringShellSink};
use crate::sync::IrqSpinLock;

const MAX_STEPS: usize = 10_000;
const MAX_CALL_DEPTH: usize = 16;

struct InteractiveEnv {
    vars: BTreeMap<String, String>,
    funcs: BTreeMap<String, Vec<String>>,
    last_exit: i32,
}

impl InteractiveEnv {
    const fn new() -> Self {
        Self {
            vars: BTreeMap::new(),
            funcs: BTreeMap::new(),
            last_exit: 0,
        }
    }
}

static INTERACTIVE_ENV: IrqSpinLock<InteractiveEnv> = IrqSpinLock::new(InteractiveEnv::new());
static IN_SCRIPT_DEPTH: AtomicUsize = AtomicUsize::new(0);

struct ScriptDepthGuard;

impl ScriptDepthGuard {
    fn enter() -> Self {
        IN_SCRIPT_DEPTH.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for ScriptDepthGuard {
    fn drop(&mut self) {
        IN_SCRIPT_DEPTH.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Returns `true` when the kernel shell is currently executing inside the `.artsc` evaluator.
#[inline]
pub fn is_in_script() -> bool {
    IN_SCRIPT_DEPTH.load(Ordering::Acquire) > 0
}

/// Returns `true` if `name` matches an interactively defined `fn` in the active Terminal session.
pub fn has_interactive_func(name: &str) -> bool {
    INTERACTIVE_ENV.lock().funcs.contains_key(name)
}

/// Returns `true` if top-level interactive input should be evaluated by the `.artsc` engine
/// (script keywords, `$var`/`$((...))`/`$(...)` expansion, `&&`/`||`/`;` chaining, or interactive `fn`).
pub fn needs_script_eval(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return false;
    }
    let (kw, _) = first_word(t);
    if matches!(
        kw,
        "set"
            | "let"
            | "unset"
            | "vars"
            | "echo"
            | "print"
            | "if"
            | "for"
            | "while"
            | "fn"
            | "source"
            | "."
            | "read_file"
            | "write_file"
            | "sleep"
            | "exit"
            | "return"
    ) {
        return true;
    }
    if has_interactive_func(kw) {
        return true;
    }

    // Detect unquoted `$` expansion or unquoted `&&` / `||` / `;` chaining.
    // Note: `paths set /a;/b` uses `;` as a path separator, so skip unquoted `;` for `paths`.
    let allow_semi_chain = !kw.eq_ignore_ascii_case("paths");
    let bytes = t.as_bytes();
    let mut in_s = false;
    let mut in_d = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_d {
            in_s = !in_s;
            i += 1;
            continue;
        }
        if b == b'"' && !in_s {
            in_d = !in_d;
            i += 1;
            continue;
        }
        if b == b'$' && !in_s {
            if let Some(&next) = bytes.get(i + 1) {
                if next == b'('
                    || next == b'{'
                    || next.is_ascii_alphabetic()
                    || next == b'_'
                    || matches!(next, b'?' | b'#' | b'@' | b'*' | b'0'..=b'9')
                {
                    return true;
                }
            }
        }
        if !in_s && !in_d {
            if (allow_semi_chain && b == b';')
                || (b == b'&' && bytes.get(i + 1) == Some(&b'&'))
                || (b == b'|' && bytes.get(i + 1) == Some(&b'|'))
            {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Executes single-line or multi-line `.artsc` statements inside the persistent interactive session.
///
/// Never holds `INTERACTIVE_ENV` across shell/command execution to avoid lock re-entry.
pub fn run_interactive_source(source: &str, sink: &mut dyn ShellSink) -> i32 {
    let _guard = ScriptDepthGuard::enter();
    let (vars, funcs, last_exit) = {
        let env = INTERACTIVE_ENV.lock();
        (env.vars.clone(), env.funcs.clone(), env.last_exit)
    };

    let lines: Vec<String> = source
        .lines()
        .map(strip_comment)
        .map(|s| String::from(s.trim()))
        .collect();

    let mut ctx = ScriptCtx {
        vars,
        funcs,
        script_name: String::from("<terminal>"),
        args: Vec::new(),
        last_exit,
        steps: 0,
        depth: 0,
    };

    let code = match exec_block(&lines, 0, lines.len(), &mut ctx, sink) {
        Flow::Normal => ctx.last_exit,
        Flow::Exit(c) | Flow::Return(c) => {
            ctx.last_exit = c;
            c
        }
        Flow::Break | Flow::Continue => ctx.last_exit,
        Flow::Error(msg) => {
            sink.set_color(RgbColor::new(240, 136, 62));
            sink.write_text(&format!("artsc error: {}\n", msg));
            ctx.last_exit = 1;
            1
        }
    };

    {
        let mut env = INTERACTIVE_ENV.lock();
        env.vars = ctx.vars;
        env.funcs = ctx.funcs;
        env.last_exit = code;
    }
    code
}

/// Resolves a `.artsc` script name or VFS path:
/// 1. Explicit path (if containing `/` or ending with `.artsc`)
/// 2. Directories listed in global `$PATHS` (in order) for `<dir>/<name>.artsc`
pub fn resolve_script_path(name_or_path: &str) -> Option<String> {
    let raw = name_or_path.trim().trim_matches('"').trim_matches('\'');
    if raw.is_empty() {
        return None;
    }
    let low = raw.to_ascii_lowercase();
    if raw.contains('/') || low.ends_with(".artsc") {
        let p = shell::resolve_path(raw);
        if fs::read_file(&p).is_ok() {
            return Some(p);
        }
        if !low.ends_with(".artsc") {
            let p2 = format!("{}.artsc", p);
            if fs::read_file(&p2).is_ok() {
                return Some(p2);
            }
        }
        return None;
    }

    for dir in shell::path_dirs() {
        let cand = if dir == "/" {
            format!("/{}.artsc", raw)
        } else {
            format!("{}/{}.artsc", dir.trim_end_matches('/'), raw)
        };
        if fs::read_file(&cand).is_ok() {
            return Some(cand);
        }
    }
    None
}

/// Loads and executes a `.artsc` script file from VFS, returning its integer exit code (`0` = OK).
pub fn run_script_file(path: &str, args: &[String], sink: &mut dyn ShellSink) -> i32 {
    let resolved = match resolve_script_path(path) {
        Some(p) => p,
        None => {
            sink.set_color(RgbColor::new(240, 136, 62));
            sink.write_text(&format!("artsc: script not found: '{}'\n", path));
            return 127;
        }
    };
    let bytes = match fs::read_file(&resolved) {
        Ok(b) => b,
        Err(e) => {
            sink.set_color(RgbColor::new(240, 136, 62));
            sink.write_text(&format!("artsc: failed to read '{}': {}\n", resolved, e));
            return 1;
        }
    };
    let Ok(src) = core::str::from_utf8(&bytes) else {
        sink.set_color(RgbColor::new(240, 136, 62));
        sink.write_text(&format!("artsc: '{}' is not valid UTF-8\n", resolved));
        return 1;
    };
    run_script_source(src, &resolved, args, sink)
}

/// Executes `.artsc` source text directly in an isolated script scope, returning its exit code.
pub fn run_script_source(
    source: &str,
    script_name: &str,
    args: &[String],
    sink: &mut dyn ShellSink,
) -> i32 {
    let _guard = ScriptDepthGuard::enter();
    let lines: Vec<String> = source
        .lines()
        .map(strip_comment)
        .map(|s| String::from(s.trim()))
        .collect();

    let mut ctx = ScriptCtx {
        vars: BTreeMap::new(),
        funcs: BTreeMap::new(),
        script_name: String::from(script_name),
        args: args.to_vec(),
        last_exit: 0,
        steps: 0,
        depth: 0,
    };

    match exec_block(&lines, 0, lines.len(), &mut ctx, sink) {
        Flow::Normal => ctx.last_exit,
        Flow::Exit(code) | Flow::Return(code) => {
            ctx.last_exit = code;
            code
        }
        Flow::Break | Flow::Continue => ctx.last_exit,
        Flow::Error(msg) => {
            sink.set_color(RgbColor::new(240, 136, 62));
            sink.write_text(&format!("artsc error ({}): {}\n", script_name, msg));
            1
        }
    }
}

/// Boot-time self-test verifying `.artsc` variables, integer math, conditionals, loops, functions,
/// `$()` substitution, `vars`, and interactive session persistence.
pub fn self_test() -> bool {
    let test_src = r#"#!/System/artsc
# Self-test script
set base = $((2 + 3 * 4))
set sum = 0
for i in 1..4
    set sum = $((sum + i))
end
set w = 0
while $w < 3
    set w = $((w + 1))
end
fn add_two
    set r = $(($1 + $2))
    echo $r
    return 0
end
set fn_res = $(add_two 5 7)
if $base == 14
    if $sum == 6
        if $w == 3
            if $fn_res == 12
                echo "OK:$base:$sum:$w:$fn_res"
                exit 0
            end
        end
    end
end
exit 42
"#;
    let mut sink = StringShellSink::new();
    let code = run_script_source(test_src, "<selftest>", &[], &mut sink);

    // Also test persistent interactive session (`set` -> `echo` -> `vars` -> `unset`) and `$PATHS`
    let mut isink = StringShellSink::new();
    let _ = run_interactive_source("set _st = 7", &mut isink);
    let mut isink2 = StringShellSink::new();
    let c2 = run_interactive_source("echo $((_st * 3))", &mut isink2);
    let mut isink3 = StringShellSink::new();
    let _ = run_interactive_source("vars", &mut isink3);
    let _ = run_interactive_source("unset _st", &mut isink);

    let mut psink = StringShellSink::new();
    let cp = run_interactive_source("echo $PATHS", &mut psink);
    let paths_ok = cp == 0
        && psink.buf.contains("/System/Apps")
        && psink.buf.contains("/System/Scripts")
        && shell::resolve_in_paths("hello").map(|(_, is_sc)| is_sc).unwrap_or(false);

    let ok = code == 0
        && sink.buf.trim() == "OK:14:6:3:12"
        && c2 == 0
        && isink2.buf.trim() == "21"
        && isink3.buf.contains("_st = 7")
        && paths_ok;
    serial_println!(
        "[ARTSC] Artan Scripting Engine (.artsc) self-test -> ok={} (exit={}, out='{}', repl='{}', paths_ok={})",
        ok,
        code,
        sink.buf.trim(),
        isink2.buf.trim(),
        paths_ok
    );
    ok
}

struct ScriptCtx {
    vars: BTreeMap<String, String>,
    funcs: BTreeMap<String, Vec<String>>,
    script_name: String,
    args: Vec<String>,
    last_exit: i32,
    steps: usize,
    depth: usize,
}

enum Flow {
    Normal,
    Break,
    Continue,
    Return(i32),
    Exit(i32),
    Error(String),
}

fn strip_comment(line: &str) -> &str {
    let mut in_s = false;
    let mut in_d = false;
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'\'' if !in_d => in_s = !in_s,
            b'"' if !in_s => in_d = !in_d,
            b'#' if !in_s && !in_d => {
                if i == 0 || bytes[i - 1].is_ascii_whitespace() {
                    return &line[..i];
                }
            }
            _ => {}
        }
    }
    line
}

fn first_word(s: &str) -> (&str, &str) {
    let t = s.trim();
    match t.find(|c: char| c.is_ascii_whitespace()) {
        Some(i) => (&t[..i], t[i + 1..].trim()),
        None => (t, ""),
    }
}

fn is_block_opener(kw: &str) -> bool {
    matches!(kw, "if" | "while" | "for" | "fn")
}

/// Finds the matching `end` line index for a block opening at `open_idx`.
fn find_matching_end(lines: &[String], open_idx: usize, end_limit: usize) -> Option<usize> {
    let mut depth = 0usize;
    for i in open_idx..end_limit {
        let (kw, _) = first_word(&lines[i]);
        if is_block_opener(kw) {
            depth += 1;
        } else if kw == "end" {
            if depth == 0 {
                return None;
            }
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// Splits an `if ... elif ... else ... end` block into `(Option<cond_str>, start_line, end_line)` branches.
fn split_if_branches(
    lines: &[String],
    open_idx: usize,
    close_idx: usize,
) -> Vec<(Option<String>, usize, usize)> {
    let mut branches: Vec<(Option<String>, usize, usize)> = Vec::new();
    let (_, init_cond) = first_word(&lines[open_idx]);
    let mut cur_cond: Option<String> = Some(String::from(init_cond));
    let mut cur_start = open_idx + 1;
    let mut depth = 0usize;

    for i in (open_idx + 1)..close_idx {
        let (kw, rest) = first_word(&lines[i]);
        if is_block_opener(kw) {
            depth += 1;
        } else if kw == "end" {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && (kw == "elif" || kw == "else") {
            branches.push((cur_cond.take(), cur_start, i));
            cur_cond = if kw == "elif" {
                Some(String::from(rest))
            } else {
                None
            };
            cur_start = i + 1;
        }
    }
    branches.push((cur_cond, cur_start, close_idx));
    branches
}

fn exec_block(
    lines: &[String],
    start: usize,
    end: usize,
    ctx: &mut ScriptCtx,
    sink: &mut dyn ShellSink,
) -> Flow {
    let mut i = start;
    while i < end {
        ctx.steps += 1;
        if ctx.steps > MAX_STEPS {
            return Flow::Error(String::from("execution step limit exceeded (10,000 steps)"));
        }

        let line = lines[i].trim();
        if line.is_empty() {
            i += 1;
            continue;
        }

        let (kw, rest) = first_word(line);
        match kw {
            "fn" => {
                let Some(close_idx) = find_matching_end(lines, i, end) else {
                    return Flow::Error(format!("missing 'end' for fn at line {}", i + 1));
                };
                let (fname, _) = first_word(rest);
                if fname.is_empty() {
                    return Flow::Error(format!("missing function name at line {}", i + 1));
                }
                let body: Vec<String> = lines[i + 1..close_idx].to_vec();
                ctx.funcs.insert(String::from(fname), body);
                i = close_idx + 1;
            }
            "if" => {
                let Some(close_idx) = find_matching_end(lines, i, end) else {
                    return Flow::Error(format!("missing 'end' for if at line {}", i + 1));
                };
                let branches = split_if_branches(lines, i, close_idx);
                for (cond_opt, b_start, b_end) in branches {
                    let take = match cond_opt {
                        Some(cond_raw) => eval_condition(&cond_raw, ctx, sink),
                        None => true,
                    };
                    if take {
                        match exec_block(lines, b_start, b_end, ctx, sink) {
                            Flow::Normal => {}
                            other => return other,
                        }
                        break;
                    }
                }
                i = close_idx + 1;
            }
            "while" => {
                let Some(close_idx) = find_matching_end(lines, i, end) else {
                    return Flow::Error(format!("missing 'end' for while at line {}", i + 1));
                };
                let cond_raw = String::from(rest);
                loop {
                    ctx.steps += 1;
                    if ctx.steps > MAX_STEPS {
                        return Flow::Error(String::from("while loop step limit exceeded"));
                    }
                    if !eval_condition(&cond_raw, ctx, sink) {
                        break;
                    }
                    match exec_block(lines, i + 1, close_idx, ctx, sink) {
                        Flow::Normal | Flow::Continue => {}
                        Flow::Break => break,
                        other => return other,
                    }
                }
                i = close_idx + 1;
            }
            "for" => {
                let Some(close_idx) = find_matching_end(lines, i, end) else {
                    return Flow::Error(format!("missing 'end' for for at line {}", i + 1));
                };
                let (var_name, after_var) = first_word(rest);
                let (in_kw, items_raw) = first_word(after_var);
                if var_name.is_empty() || in_kw != "in" {
                    return Flow::Error(format!(
                        "invalid for syntax at line {} (expected: for <var> in <items>)",
                        i + 1
                    ));
                }
                let items = expand_for_items(items_raw, ctx, sink);
                for item in items {
                    ctx.steps += 1;
                    if ctx.steps > MAX_STEPS {
                        return Flow::Error(String::from("for loop step limit exceeded"));
                    }
                    ctx.vars.insert(String::from(var_name), item);
                    match exec_block(lines, i + 1, close_idx, ctx, sink) {
                        Flow::Normal | Flow::Continue => {}
                        Flow::Break => break,
                        other => return other,
                    }
                }
                i = close_idx + 1;
            }
            "break" => return Flow::Break,
            "continue" => return Flow::Continue,
            "return" => {
                let code = if rest.is_empty() {
                    ctx.last_exit
                } else {
                    expand_text(rest, ctx, sink).trim().parse::<i32>().unwrap_or(0)
                };
                return Flow::Return(code);
            }
            "exit" => {
                let code = if rest.is_empty() {
                    ctx.last_exit
                } else {
                    expand_text(rest, ctx, sink).trim().parse::<i32>().unwrap_or(0)
                };
                return Flow::Exit(code);
            }
            "elif" | "else" | "end" => {
                return Flow::Error(format!("unexpected '{}' at line {}", kw, i + 1));
            }
            _ => {
                match exec_chain_line(line, ctx, sink) {
                    Flow::Normal => {}
                    other => return other,
                }
                i += 1;
            }
        }
    }
    Flow::Normal
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChainOp {
    Always,
    And,
    Or,
}

fn split_chain(line: &str) -> Vec<(ChainOp, String)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut cur = String::new();
    let mut next_op = ChainOp::Always;
    let mut in_s = false;
    let mut in_d = false;
    let mut paren_depth: usize = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_d {
            in_s = !in_s;
            cur.push(b as char);
            i += 1;
            continue;
        }
        if b == b'"' && !in_s {
            in_d = !in_d;
            cur.push(b as char);
            i += 1;
            continue;
        }
        if !in_s && !in_d {
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth = paren_depth.saturating_sub(1);
            }
            if paren_depth == 0 {
                if b == b';' {
                    let t = cur.trim();
                    if !t.is_empty() {
                        out.push((next_op, String::from(t)));
                    }
                    cur.clear();
                    next_op = ChainOp::Always;
                    i += 1;
                    continue;
                }
                if b == b'&' && bytes.get(i + 1) == Some(&b'&') {
                    let t = cur.trim();
                    if !t.is_empty() {
                        out.push((next_op, String::from(t)));
                    }
                    cur.clear();
                    next_op = ChainOp::And;
                    i += 2;
                    continue;
                }
                if b == b'|' && bytes.get(i + 1) == Some(&b'|') {
                    let t = cur.trim();
                    if !t.is_empty() {
                        out.push((next_op, String::from(t)));
                    }
                    cur.clear();
                    next_op = ChainOp::Or;
                    i += 2;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        cur.push(ch);
        i += ch.len_utf8();
    }
    let t = cur.trim();
    if !t.is_empty() {
        out.push((next_op, String::from(t)));
    }
    out
}

fn exec_chain_line(line: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> Flow {
    for (op, seg) in split_chain(line) {
        let should_run = match op {
            ChainOp::Always => true,
            ChainOp::And => ctx.last_exit == 0,
            ChainOp::Or => ctx.last_exit != 0,
        };
        if !should_run {
            continue;
        }
        match exec_simple_stmt(&seg, ctx, sink) {
            Flow::Normal => {}
            other => return other,
        }
    }
    Flow::Normal
}

fn exec_simple_stmt(stmt: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> Flow {
    let (kw, rest) = first_word(stmt);
    match kw {
        "set" | "let" => {
            if rest.is_empty() {
                print_vars(ctx, sink);
                ctx.last_exit = 0;
                return Flow::Normal;
            }
            let (name, val_raw) = if let Some(eq) = rest.find('=') {
                (rest[..eq].trim(), rest[eq + 1..].trim())
            } else {
                first_word(rest)
            };
            if name.is_empty() {
                ctx.last_exit = 1;
                return Flow::Normal;
            }
            let val = unquote_and_expand(val_raw, ctx, sink);
            if name == "PATHS" {
                shell::set_paths(&val);
            } else {
                ctx.vars.insert(String::from(name), val);
            }
            ctx.last_exit = 0;
            Flow::Normal
        }
        "unset" => {
            let name = rest.trim().trim_start_matches('$');
            if name.is_empty() {
                sink.set_color(RgbColor::new(240, 136, 62));
                sink.write_text("Usage: unset <var_name>\n");
                ctx.last_exit = 2;
            } else if name == "PATHS" {
                shell::set_paths("");
                ctx.last_exit = 0;
            } else {
                ctx.vars.remove(name);
                ctx.last_exit = 0;
            }
            Flow::Normal
        }
        "vars" => {
            print_vars(ctx, sink);
            ctx.last_exit = 0;
            Flow::Normal
        }
        "source" | "." => {
            let toks = tokenize_expanded(rest, ctx, sink);
            if toks.is_empty() {
                sink.set_color(RgbColor::new(240, 136, 62));
                sink.write_text("Usage: source <script.artsc> [args...]\n");
                ctx.last_exit = 2;
                return Flow::Normal;
            }
            let Some(resolved) = resolve_script_path(&toks[0]) else {
                sink.set_color(RgbColor::new(240, 136, 62));
                sink.write_text(&format!("source: script not found: '{}'\n", toks[0]));
                ctx.last_exit = 127;
                return Flow::Normal;
            };
            let Ok(bytes) = fs::read_file(&resolved) else {
                ctx.last_exit = 1;
                return Flow::Normal;
            };
            let Ok(src) = core::str::from_utf8(&bytes) else {
                ctx.last_exit = 1;
                return Flow::Normal;
            };
            if ctx.depth >= MAX_CALL_DEPTH {
                return Flow::Error(String::from("maximum source/call depth exceeded"));
            }
            let sub_lines: Vec<String> = src
                .lines()
                .map(strip_comment)
                .map(|s| String::from(s.trim()))
                .collect();
            let prev_args = core::mem::replace(&mut ctx.args, toks[1..].to_vec());
            ctx.depth += 1;
            let res = exec_block(&sub_lines, 0, sub_lines.len(), ctx, sink);
            ctx.depth -= 1;
            ctx.args = prev_args;
            match res {
                Flow::Return(c) => {
                    ctx.last_exit = c;
                    Flow::Normal
                }
                Flow::Normal => Flow::Normal,
                other => other,
            }
        }
        "echo" | "print" => {
            let expanded = expand_args_joined(rest, ctx, sink);
            sink.set_color(RgbColor::new(230, 237, 243));
            sink.write_text(&expanded);
            if kw == "echo" {
                sink.write_text("\n");
            }
            ctx.last_exit = 0;
            Flow::Normal
        }
        "sleep" => {
            let ms = expand_text(rest, ctx, sink)
                .trim()
                .parse::<u64>()
                .unwrap_or(0)
                .min(5_000);
            let until = timer::uptime_ms().saturating_add(ms);
            while timer::uptime_ms() < until {
                core::hint::spin_loop();
            }
            ctx.last_exit = 0;
            Flow::Normal
        }
        "read_file" => {
            let toks = tokenize_expanded(rest, ctx, sink);
            if toks.len() >= 3 && toks[1].eq_ignore_ascii_case("into") {
                let p = shell::resolve_path(&toks[0]);
                match fs::read_file(&p) {
                    Ok(bytes) => {
                        let s = String::from_utf8_lossy(&bytes).into_owned();
                        ctx.vars.insert(toks[2].clone(), s);
                        ctx.last_exit = 0;
                    }
                    Err(_) => {
                        ctx.last_exit = 1;
                    }
                }
            } else {
                sink.set_color(RgbColor::new(240, 136, 62));
                sink.write_text("Usage: read_file <path> into <var>\n");
                ctx.last_exit = 2;
            }
            Flow::Normal
        }
        "write_file" => {
            let toks = tokenize_expanded(rest, ctx, sink);
            if toks.len() >= 2 {
                let p = shell::resolve_path(&toks[0]);
                let content = toks[1..].join(" ");
                match fs::write_file(&p, content.as_bytes()) {
                    Ok(()) => {
                        let _ = fs::sync();
                        ctx.last_exit = 0;
                    }
                    Err(_) => {
                        ctx.last_exit = 1;
                    }
                }
            } else {
                sink.set_color(RgbColor::new(240, 136, 62));
                sink.write_text("Usage: write_file <path> <text...>\n");
                ctx.last_exit = 2;
            }
            Flow::Normal
        }
        "notify" => {
            let expanded = expand_args_joined(rest, ctx, sink);
            let (title, body) = match expanded.split_once('|') {
                Some((t, b)) => (t.trim(), b.trim()),
                None => ("Artan Script", expanded.trim()),
            };
            crate::ui::notifications::push(
                "artan.script",
                title,
                body,
                crate::ui::notifications::NotifyTone::Info,
            );
            ctx.last_exit = 0;
            Flow::Normal
        }
        _ => {
            // Check user-defined script/session function first
            if let Some(body) = ctx.funcs.get(kw).cloned() {
                if ctx.depth >= MAX_CALL_DEPTH {
                    return Flow::Error(String::from("maximum function call depth exceeded"));
                }
                let call_args = tokenize_expanded(rest, ctx, sink);
                let prev_args = core::mem::replace(&mut ctx.args, call_args);
                ctx.depth += 1;
                let res = exec_block(&body, 0, body.len(), ctx, sink);
                ctx.depth -= 1;
                ctx.args = prev_args;
                return match res {
                    Flow::Return(code) => {
                        ctx.last_exit = code;
                        Flow::Normal
                    }
                    Flow::Normal => Flow::Normal,
                    other => other,
                };
            }

            // Dispatch to Artan OS kernel shell (supports pipes, redirection, apps, scripts)
            let expanded = expand_text(stmt, ctx, sink);
            let code = shell::execute_command_with_status(&expanded, sink);
            ctx.last_exit = code;
            Flow::Normal
        }
    }
}

fn print_vars(ctx: &ScriptCtx, sink: &mut dyn ShellSink) {
    sink.set_color(RgbColor::new(88, 166, 255));
    sink.write_text(&format!("[Session Variables ({})]\n", ctx.vars.len()));
    sink.set_color(RgbColor::new(230, 237, 243));
    if ctx.vars.is_empty() {
        sink.write_text("  (none — define with: set name = value)\n");
    } else {
        for (k, v) in &ctx.vars {
            sink.write_text(&format!("  {} = {}\n", k, v));
        }
    }
    if !ctx.funcs.is_empty() {
        sink.set_color(RgbColor::new(88, 166, 255));
        sink.write_text(&format!("[Session Functions ({})]\n", ctx.funcs.len()));
        sink.set_color(RgbColor::new(230, 237, 243));
        let names: Vec<&str> = ctx.funcs.keys().map(String::as_str).collect();
        sink.write_text(&format!("  {}\n", names.join(", ")));
    }
    sink.set_color(RgbColor::new(88, 166, 255));
    sink.write_text("[Built-in Variables]\n");
    sink.set_color(RgbColor::new(230, 237, 243));
    sink.write_text(&format!(
        "  $? = {}\t$USER = {}\n",
        ctx.last_exit,
        lookup_var("USER", ctx)
    ));
    sink.write_text(&format!(
        "  $CWD = {}\t$HOME = {}\n",
        lookup_var("CWD", ctx),
        lookup_var("HOME", ctx)
    ));
    sink.write_text(&format!(
        "  $OS_VERSION = {}\t$THEME = {}\n",
        lookup_var("OS_VERSION", ctx),
        lookup_var("THEME", ctx)
    ));
    sink.write_text(&format!(
        "  $DATE = {}\t$TIME = {}\n",
        lookup_var("DATE", ctx),
        lookup_var("TIME", ctx)
    ));
    sink.write_text(&format!(
        "  $UPTIME_MS = {}\t$0 = {}\n",
        lookup_var("UPTIME_MS", ctx),
        ctx.script_name
    ));
    sink.write_text(&format!("  $PATHS = {}\n", lookup_var("PATHS", ctx)));
}

fn eval_condition(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    let (kw, rest) = first_word(t);
    if kw == "not" || kw == "!" {
        return !eval_condition(rest, ctx, sink);
    }
    if kw == "ok" {
        let exp = expand_text(rest, ctx, sink);
        let mut cap = StringShellSink::new();
        let code = shell::execute_command_with_status(&exp, &mut cap);
        ctx.last_exit = code;
        return code == 0;
    }
    if kw == "exists" {
        let p = shell::resolve_path(&unquote_and_expand(rest, ctx, sink));
        return fs::read_file(&p).is_ok() || fs::dir_exists(&p);
    }
    if kw == "isdir" {
        let p = shell::resolve_path(&unquote_and_expand(rest, ctx, sink));
        return fs::dir_exists(&p);
    }
    if kw == "isfile" {
        let p = shell::resolve_path(&unquote_and_expand(rest, ctx, sink));
        return fs::read_file(&p).is_ok();
    }
    if kw == "empty" {
        let v = unquote_and_expand(rest, ctx, sink);
        return v.trim().is_empty();
    }
    if kw == "nonempty" {
        let v = unquote_and_expand(rest, ctx, sink);
        return !v.trim().is_empty();
    }

    let toks = tokenize_expanded(t, ctx, sink);
    if toks.len() >= 3 {
        let lhs = toks[0].as_str();
        let op = toks[1].as_str();
        let rhs = toks[2..].join(" ");
        match op {
            "==" => {
                if let (Ok(a), Ok(b)) = (lhs.parse::<i64>(), rhs.parse::<i64>()) {
                    return a == b;
                }
                return lhs == rhs;
            }
            "!=" => {
                if let (Ok(a), Ok(b)) = (lhs.parse::<i64>(), rhs.parse::<i64>()) {
                    return a != b;
                }
                return lhs != rhs;
            }
            "eq" => return lhs == rhs,
            "ne" => return lhs != rhs,
            "contains" => return lhs.contains(rhs.as_str()),
            "<" => return lhs.parse::<i64>().unwrap_or(0) < rhs.parse::<i64>().unwrap_or(0),
            "<=" => return lhs.parse::<i64>().unwrap_or(0) <= rhs.parse::<i64>().unwrap_or(0),
            ">" => return lhs.parse::<i64>().unwrap_or(0) > rhs.parse::<i64>().unwrap_or(0),
            ">=" => return lhs.parse::<i64>().unwrap_or(0) >= rhs.parse::<i64>().unwrap_or(0),
            _ => {}
        }
    }

    let val = unquote_and_expand(t, ctx, sink);
    let tr = val.trim();
    !tr.is_empty() && tr != "0" && !tr.eq_ignore_ascii_case("false")
}

fn expand_for_items(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> Vec<String> {
    let toks = tokenize_expanded(raw, ctx, sink);
    if toks.len() == 1 {
        let s = toks[0].as_str();
        if let Some((a_s, b_s)) = s.split_once("..=") {
            if let (Ok(a), Ok(b)) = (a_s.parse::<i64>(), b_s.parse::<i64>()) {
                let mut v = Vec::new();
                let mut cur = a;
                while cur <= b && v.len() < 1000 {
                    v.push(format!("{}", cur));
                    cur += 1;
                }
                return v;
            }
        } else if let Some((a_s, b_s)) = s.split_once("..") {
            if let (Ok(a), Ok(b)) = (a_s.parse::<i64>(), b_s.parse::<i64>()) {
                let mut v = Vec::new();
                let mut cur = a;
                while cur < b && v.len() < 1000 {
                    v.push(format!("{}", cur));
                    cur += 1;
                }
                return v;
            }
        }
    }
    toks
}

fn lookup_var(name: &str, ctx: &ScriptCtx) -> String {
    match name {
        "?" => format!("{}", ctx.last_exit),
        "0" => ctx.script_name.clone(),
        "#" => format!("{}", ctx.args.len()),
        "@" | "*" => ctx.args.join(" "),
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
            let idx = (name.as_bytes()[0] - b'1') as usize;
            ctx.args.get(idx).cloned().unwrap_or_default()
        }
        "CWD" => shell::current_dir(),
        "USER" => security::active_user().username,
        "HOME" => format!("/Artan/Users/{}", security::active_user().username),
        "PATHS" => shell::get_paths(),
        "OS_VERSION" => String::from(artan_shared::ARTAN_OS_VERSION),
        "UPTIME_MS" => format!("{}", timer::uptime_ms()),
        "DATE" => {
            let dt = rtc::now_local();
            format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day)
        }
        "TIME" => {
            let dt = rtc::now_local();
            format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)
        }
        "THEME" => {
            if let Ok(b) = fs::read_file("/System/ui/Themes/artan-ui.cfg") {
                if let Ok(t) = core::str::from_utf8(&b) {
                    if let Some(v) = t.lines().find_map(|l| l.strip_prefix("theme=")) {
                        return String::from(v.trim());
                    }
                }
            }
            String::from("dark")
        }
        other => ctx.vars.get(other).cloned().unwrap_or_default(),
    }
}

fn unquote_and_expand(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> String {
    let t = raw.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        return String::from(&t[1..t.len() - 1]);
    }
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        return expand_inner(&t[1..t.len() - 1], ctx, sink);
    }
    expand_text(t, ctx, sink)
}

fn expand_args_joined(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> String {
    let t = raw.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') && !t[1..t.len() - 1].contains('\'')
    {
        return String::from(&t[1..t.len() - 1]);
    }
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') && !t[1..t.len() - 1].contains('"') {
        return expand_inner(&t[1..t.len() - 1], ctx, sink);
    }
    tokenize_expanded(t, ctx, sink).join(" ")
}

fn tokenize_expanded(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut in_s = false;
    let mut in_d = false;
    let mut has_tok = false;
    let bytes = raw.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_d {
            in_s = !in_s;
            has_tok = true;
            i += 1;
            continue;
        }
        if b == b'"' && !in_s {
            in_d = !in_d;
            has_tok = true;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() && !in_s && !in_d {
            if has_tok {
                toks.push(core::mem::take(&mut cur));
                has_tok = false;
            }
            i += 1;
            continue;
        }
        if b == b'$' && !in_s {
            let (val, consumed) = expand_dollar(&raw[i..], ctx, sink);
            cur.push_str(&val);
            has_tok = true;
            i += consumed;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap_or(' ');
        cur.push(ch);
        has_tok = true;
        i += ch.len_utf8();
    }
    if has_tok {
        toks.push(cur);
    }
    toks
}

/// Expands `$var`, `${var}`, `$((expr))`, and `$(cmd)` while respecting `'literal'` quotes.
fn expand_text(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> String {
    let mut out = String::new();
    let mut in_s = false;
    let mut in_d = false;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_d {
            in_s = !in_s;
            out.push('\'');
            i += 1;
            continue;
        }
        if b == b'"' && !in_s {
            in_d = !in_d;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'$' && !in_s {
            let (val, consumed) = expand_dollar(&raw[i..], ctx, sink);
            out.push_str(&val);
            i += consumed;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn expand_inner(raw: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> String {
    let mut out = String::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let (val, consumed) = expand_dollar(&raw[i..], ctx, sink);
            out.push_str(&val);
            i += consumed;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn expand_dollar(s: &str, ctx: &mut ScriptCtx, sink: &mut dyn ShellSink) -> (String, usize) {
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return (String::from("$"), 1);
    }
    if s.starts_with("$((") {
        if let Some(end) = find_double_paren_end(&s[3..]) {
            let expr_raw = &s[3..3 + end];
            let val = eval_arith(expr_raw, ctx);
            return (format!("{}", val), 3 + end + 2);
        }
    }
    if s.starts_with("$(") {
        if let Some(end) = find_matching_paren(&s[2..]) {
            let cmd_raw = &s[2..2 + end];
            let mut cap = StringShellSink::new();
            let _ = exec_chain_line(cmd_raw, ctx, &mut cap);
            let _ = sink;
            return (
                String::from(cap.buf.trim_end_matches(&['\r', '\n'][..])),
                2 + end + 1,
            );
        }
    }
    if bytes[1] == b'{' {
        if let Some(end) = s[2..].find('}') {
            let name = &s[2..2 + end];
            return (lookup_var(name, ctx), 2 + end + 1);
        }
    }
    let b1 = bytes[1];
    if matches!(b1, b'?' | b'#' | b'@' | b'*' | b'0'..=b'9') {
        let name = &s[1..2];
        return (lookup_var(name, ctx), 2);
    }
    if b1.is_ascii_alphabetic() || b1 == b'_' {
        let mut j = 2;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
            j += 1;
        }
        return (lookup_var(&s[1..j], ctx), j);
    }
    (String::from("$"), 1)
}

fn find_double_paren_end(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'(' {
            depth += 1;
        } else if b[i] == b')' {
            if depth == 0 && b.get(i + 1) == Some(&b')') {
                return Some(i);
            }
            depth = depth.saturating_sub(1);
        }
        i += 1;
    }
    None
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut in_s = false;
    let mut in_d = false;
    for i in 0..b.len() {
        match b[i] {
            b'\'' if !in_d => in_s = !in_s,
            b'"' if !in_s => in_d = !in_d,
            b'(' if !in_s && !in_d => depth += 1,
            b')' if !in_s && !in_d => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

// ============================================================================
// Pure-Integer Checked Arithmetic Evaluator (`$(( ... ))`)
// ============================================================================

fn eval_arith(expr: &str, ctx: &ScriptCtx) -> i64 {
    let bytes = expr.as_bytes();
    let mut pos = 0usize;
    parse_add(bytes, &mut pos, ctx)
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_add(b: &[u8], pos: &mut usize, ctx: &ScriptCtx) -> i64 {
    let mut lhs = parse_mul(b, pos, ctx);
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs = lhs.saturating_add(parse_mul(b, pos, ctx));
            }
            b'-' => {
                *pos += 1;
                lhs = lhs.saturating_sub(parse_mul(b, pos, ctx));
            }
            _ => break,
        }
    }
    lhs
}

fn parse_mul(b: &[u8], pos: &mut usize, ctx: &ScriptCtx) -> i64 {
    let mut lhs = parse_unary(b, pos, ctx);
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs = lhs.saturating_mul(parse_unary(b, pos, ctx));
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_unary(b, pos, ctx);
                lhs = if rhs == 0 { 0 } else { lhs.saturating_div(rhs) };
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_unary(b, pos, ctx);
                lhs = if rhs == 0 { 0 } else { lhs.wrapping_rem(rhs) };
            }
            _ => break,
        }
    }
    lhs
}

fn parse_unary(b: &[u8], pos: &mut usize, ctx: &ScriptCtx) -> i64 {
    skip_ws(b, pos);
    if *pos < b.len() {
        if b[*pos] == b'-' {
            *pos += 1;
            return parse_unary(b, pos, ctx).saturating_neg();
        }
        if b[*pos] == b'+' {
            *pos += 1;
            return parse_unary(b, pos, ctx);
        }
    }
    parse_atom(b, pos, ctx)
}

fn parse_atom(b: &[u8], pos: &mut usize, ctx: &ScriptCtx) -> i64 {
    skip_ws(b, pos);
    if *pos >= b.len() {
        return 0;
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let v = parse_add(b, pos, ctx);
        skip_ws(b, pos);
        if *pos < b.len() && b[*pos] == b')' {
            *pos += 1;
        }
        return v;
    }
    if b[*pos] == b'$' {
        *pos += 1;
        if *pos < b.len() && matches!(b[*pos], b'0'..=b'9' | b'?' | b'#') {
            let name = core::str::from_utf8(&b[*pos..*pos + 1]).unwrap_or("");
            *pos += 1;
            return lookup_var(name, ctx).trim().parse::<i64>().unwrap_or(0);
        }
    }
    if b[*pos].is_ascii_digit() {
        let mut val: i64 = 0;
        while *pos < b.len() && b[*pos].is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((b[*pos] - b'0') as i64);
            *pos += 1;
        }
        return val;
    }
    if b[*pos].is_ascii_alphabetic() || b[*pos] == b'_' {
        let start = *pos;
        while *pos < b.len() && (b[*pos].is_ascii_alphanumeric() || b[*pos] == b'_') {
            *pos += 1;
        }
        let name = core::str::from_utf8(&b[start..*pos]).unwrap_or("");
        return lookup_var(name, ctx).trim().parse::<i64>().unwrap_or(0);
    }
    0
}
