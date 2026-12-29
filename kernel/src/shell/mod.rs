//! # Artan OS Interactive Shell (`kernel/src/shell.rs`)
//!
//! Evaluates interactive commands for both the Artan UI Desktop Terminal window
//! and headless/fallback consoles via the [`ShellSink`] output trait.
//! Supports native Artan OS directory navigation (`cd`, `pwd`, `ls`, `cat`,
//! `write`, `mkdir`, `rm`, `disk`), Ring 3 ELF64 execution (`run`, `hello`,
//! `sysinfo`, `listdir`), and scheduler/memory diagnostics.

mod fs_cmds;
mod hw_cmds;
mod net_cmds;
mod sys_cmds;
mod ui_cmds;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicI32, Ordering};

use crate::arch;
use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsNodeKind};
use crate::security;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::task;

/// Abstract terminal surface receiving colored text and clear requests from the shell.
pub trait ShellSink {
    fn set_color(&mut self, fg: RgbColor);
    fn write_text(&mut self, s: &str);
    fn clear(&mut self);
}

/// Adapter implementing `core::fmt::Write` over any [`ShellSink`].
pub(super) struct SinkWriter<'a, S: ShellSink + ?Sized>(&'a mut S);

impl<S: ShellSink + ?Sized> Write for SinkWriter<'_, S> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.write_text(s);
        Ok(())
    }
}

/// Persistent current working directory (`cwd`) of the interactive shell.
pub(super) static SHELL_CWD: IrqSpinLock<String> = IrqSpinLock::new(String::new());

/// Returns the active working directory formatted with a leading slash (`"/"`, `"/System/ui"`).
pub fn current_dir() -> String {
    let cwd = SHELL_CWD.lock();
    if cwd.is_empty() {
        String::from("/")
    } else {
        format!("/{}", cwd.as_str())
    }
}

/// Sets the interactive shell's current working directory (used when switching user sessions).
pub fn set_current_dir(path: &str) {
    let trimmed = path.trim().trim_matches('/');
    let mut cwd = SHELL_CWD.lock();
    cwd.clear();
    if !trimmed.is_empty() {
        let full = format!("/{}", trimmed);
        if fs::dir_exists(&full) {
            cwd.push_str(trimmed);
        }
    }
}

/// Resolves an input `path` (absolute or relative, supporting `.` and `..`) against `SHELL_CWD`.
pub fn resolve_path(input: &str) -> String {
    let trimmed = input.trim();
    let mut parts: Vec<&str> = Vec::new();

    let cwd_guard = SHELL_CWD.lock();
    if !trimmed.starts_with('/') && !cwd_guard.is_empty() {
        for seg in cwd_guard.split('/').filter(|s| !s.is_empty()) {
            parts.push(seg);
        }
    }

    let mut out_segs: Vec<String> = parts.into_iter().map(String::from).collect();
    drop(cwd_guard);

    for seg in trimmed.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                let _ = out_segs.pop();
            }
            normal => out_segs.push(String::from(normal)),
        }
    }

    if out_segs.is_empty() {
        String::from("/")
    } else {
        let mut full = String::new();
        for s in out_segs {
            full.push('/');
            full.push_str(&s);
        }
        full
    }
}

/// Global executable & script search paths (`$PATHS`), semicolon-separated.
/// When empty, dynamically defaults to `/System/Apps;/Artan/Apps;/System/Scripts;/Artan/Users/<user>/Scripts`.
static GLOBAL_PATHS: IrqSpinLock<String> = IrqSpinLock::new(String::new());

/// Returns the default semicolon-separated `$PATHS` string for the active user.
pub fn default_paths() -> String {
    let user = security::active_user().username;
    format!(
        "/System/Apps;/Artan/Apps;/System/Scripts;/Artan/Users/{}/Scripts",
        user
    )
}

/// Returns the active global `$PATHS` string (`"path1;path2;..."`).
pub fn get_paths() -> String {
    let g = GLOBAL_PATHS.lock();
    if g.is_empty() {
        drop(g);
        default_paths()
    } else {
        g.clone()
    }
}

/// Sets the global `$PATHS` value. Passing an empty string resets to [`default_paths`].
pub fn set_paths(val: &str) {
    let mut g = GLOBAL_PATHS.lock();
    g.clear();
    let trimmed = val.trim();
    if !trimmed.is_empty() {
        g.push_str(trimmed);
    }
}

/// Expands `$PATHS` into an ordered, deduplicated list of normalized VFS directories.
pub fn path_dirs() -> Vec<String> {
    let raw = get_paths();
    let user = security::active_user().username;
    let home = format!("/Artan/Users/{}", user);
    let mut out: Vec<String> = Vec::new();
    for seg in raw.split(';') {
        let mut t = seg.trim().trim_matches('"').trim_matches('\'');
        if t.is_empty() {
            continue;
        }
        let expanded = if t == "~" {
            home.clone()
        } else if let Some(rest) = t.strip_prefix("~/") {
            format!("{}/{}", home, rest)
        } else {
            let mut s = String::from(t);
            if s.contains("$HOME") {
                s = s.replace("$HOME", &home);
            }
            if s.contains("$USER") {
                s = s.replace("$USER", &user);
            }
            s
        };
        t = expanded.trim();
        let norm = if t == "/" {
            String::from("/")
        } else {
            let trimmed_slash = t.trim_end_matches('/');
            if trimmed_slash.starts_with('/') {
                String::from(trimmed_slash)
            } else {
                format!("/{}", trimmed_slash)
            }
        };
        if !out.iter().any(|existing| existing.eq_ignore_ascii_case(&norm)) {
            out.push(norm);
        }
    }
    out
}

/// Resolves a command, app, or `.artsc` script name across explicit paths and `$PATHS` in order.
/// Returns `Some((vfs_path, is_script))` on match.
pub fn resolve_in_paths(name: &str) -> Option<(String, bool)> {
    let raw = name.trim().trim_matches('"').trim_matches('\'');
    if raw.is_empty() {
        return None;
    }
    let low = raw.to_ascii_lowercase();
    if raw.contains('/')
        || low.ends_with(".artapp")
        || low.ends_with(".artsc")
        || low.ends_with(".elf")
    {
        let candidate = resolve_path(raw);
        if fs::read_file(&candidate).is_ok() {
            return Some((candidate, low.ends_with(".artsc")));
        }
        return None;
    }

    let dirs = path_dirs();
    let installed = task::artapp::installed_apps();

    for dir in &dirs {
        let prefix = if dir == "/" {
            String::new()
        } else {
            String::from(dir.trim_end_matches('/'))
        };

        let cand_app = format!("{}/{}.artapp", prefix, raw);
        if fs::read_file(&cand_app).is_ok() {
            return Some((cand_app, false));
        }

        let cand_script = format!("{}/{}.artsc", prefix, raw);
        if fs::read_file(&cand_script).is_ok() {
            return Some((cand_script, true));
        }

        let cand_elf = format!("{}/{}.elf", prefix, raw);
        if fs::read_file(&cand_elf).is_ok() {
            return Some((cand_elf, false));
        }

        // Also match installed `.artapp` packages residing in this `$PATHS` directory by
        // `manifest.entry`, short `manifest.id` suffix (e.g. `artan.calculator` -> `calculator`),
        // full `manifest.id`, or case-insensitive package stem.
        for app in &installed {
            let parent = match app.path.rfind('/') {
                Some(0) => "/",
                Some(idx) => &app.path[..idx],
                None => "/",
            };
            if !parent.eq_ignore_ascii_case(dir) {
                continue;
            }
            let stem = app
                .path
                .rsplit('/')
                .next()
                .unwrap_or("")
                .strip_suffix(".artapp")
                .or_else(|| {
                    app.path
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .strip_suffix(".ARTAPP")
                })
                .unwrap_or("");
            let short_id = app.manifest.id.rsplit('.').next().unwrap_or("");
            if app.manifest.entry.eq_ignore_ascii_case(raw)
                || short_id.eq_ignore_ascii_case(raw)
                || app.manifest.id.eq_ignore_ascii_case(raw)
                || (!stem.is_empty() && stem.eq_ignore_ascii_case(raw))
            {
                return Some((app.path.clone(), false));
            }
        }
    }

    None
}

/// Searches for a Ring 3 `.artapp` package or ELF64 executable matching `prog` across explicit paths and `$PATHS`.
pub(super) fn locate_elf_binary(prog: &str) -> Option<String> {
    if let Some((path, false)) = resolve_in_paths(prog) {
        return Some(path);
    }
    let raw = prog.trim().trim_matches('"').trim_matches('\'');
    if raw.is_empty() || raw.contains('/') {
        return None;
    }
    for dir in path_dirs() {
        let prefix = if dir == "/" {
            String::new()
        } else {
            String::from(dir.trim_end_matches('/'))
        };
        for ext in [".artapp", ".elf"] {
            let candidate = format!("{}/{}{}", prefix, raw, ext);
            if fs::read_file(&candidate).is_ok() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Waits in foreground on `PID 0` while `pid` executes in Ring 3 (used only for synchronous/headless runs).
#[allow(dead_code)]
pub fn wait_foreground_process(pid: u64, sink: &mut dyn ShellSink) {
    let async_green = RgbColor::new(86, 211, 100);
    let security_amber = RgbColor::new(240, 136, 62);

    while task::is_pid_running(pid) {
        if let Some(out) = task::take_console_output() {
            sink.set_color(if out.contains("[SECURITY]") {
                security_amber
            } else {
                async_green
            });
            sink.write_text(&out);
            if !out.ends_with('\n') {
                sink.write_text("\n");
            }
        }
        arch::enable_interrupts_and_halt();
    }

    if let Some(out) = task::take_console_output() {
        sink.set_color(if out.contains("[SECURITY]") {
            security_amber
        } else {
            async_green
        });
        sink.write_text(&out);
        if !out.ends_with('\n') {
            sink.write_text("\n");
        }
    }
    task::reap_zombies();
}

/// Launches a Ring 3 ELF64 program non-blockingly for GUI terminals (`Some(pid)` if foreground tracked).
#[allow(dead_code)]
pub fn launch_elf_gui(target: &str, raw_args: &str, sink: &mut dyn ShellSink) -> Option<u64> {
    let (detected, tracked_pid) = launch_elf_internal(target, raw_args, sink, false);
    let _ = detected;
    tracked_pid
}

/// Internal ELF64 / `.artapp` launcher supporting both synchronous and non-blocking GUI execution.
pub(super) fn launch_elf_internal(
    target: &str,
    raw_args: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> (bool, Option<u64>) {
    let elf_path = match locate_elf_binary(target) {
        Some(p) => p,
        None => return (false, None),
    };
    launch_elf_path(&elf_path, raw_args, sink, blocking_fg)
}

/// Spawns a pre-resolved Ring 3 `.artapp` or ELF64 path.
pub(super) fn launch_elf_path(
    elf_path: &str,
    raw_args: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> (bool, Option<u64>) {
    let (clean_args, background) = if let Some(stripped) = raw_args.trim_end().strip_suffix('&') {
        (stripped.trim(), true)
    } else {
        (raw_args.trim(), false)
    };

    let ok_green = RgbColor::new(63, 185, 80);
    let warn_amber = RgbColor::new(210, 153, 34);

    let spawn_res = if task::artapp::is_artapp_path(elf_path) {
        task::artapp::spawn_artapp_from_vfs(elf_path, clean_args)
    } else {
        task::elf_loader::spawn_elf_from_vfs(elf_path, clean_args)
    };
    match spawn_res {
        Ok((pid, entry)) => {
            LAST_EXIT_CODE.store(0, Ordering::Relaxed);
            serial_println!(
                "[EXEC] Spawned '{}' args='{}' -> PID={} entry=0x{:x} bg={}",
                elf_path,
                clean_args,
                pid,
                entry,
                background
            );
            if background {
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Started '{}' in background (PID={})",
                    elf_path,
                    pid
                );
                (true, None)
            } else if blocking_fg {
                wait_foreground_process(pid, sink);
                (true, None)
            } else {
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Launched '{}' (PID={})", elf_path, pid);
                (true, Some(pid))
            }
        }
        Err(err) => {
            LAST_EXIT_CODE.store(1, Ordering::Relaxed);
            sink.set_color(warn_amber);
            let _ = writeln!(SinkWriter(sink), "exec error ({}): {}", elf_path, err);
            (true, None)
        }
    }
}

pub(super) static LAST_EXIT_CODE: AtomicI32 = AtomicI32::new(0);

/// Returns the integer exit status (`0` = success) of the most recent shell command or script.
#[allow(dead_code)]
pub fn last_exit_code() -> i32 {
    LAST_EXIT_CODE.load(Ordering::Relaxed)
}

/// Executes a command line and returns its integer exit code (`0` = success, non-zero = error).
pub fn execute_command_with_status(line: &str, sink: &mut dyn ShellSink) -> i32 {
    LAST_EXIT_CODE.store(0, Ordering::Relaxed);
    let _ = execute_command_internal(line, sink, false);
    LAST_EXIT_CODE.load(Ordering::Relaxed)
}

/// Executes a single command line synchronously (blocking on foreground ELF processes).
#[allow(dead_code)]
pub fn execute_command(line: &str, sink: &mut dyn ShellSink) {
    let _ = execute_command_internal(line, sink, true);
}

/// Executes a single command line non-blockingly for `TerminalApp`, returning `Some(pid)` if a
/// foreground Ring 3 ELF64 binary was spawned so the UI event loop stays 100% responsive.
pub fn execute_command_gui(line: &str, sink: &mut dyn ShellSink) -> Option<u64> {
    execute_command_internal(line, sink, false)
}

pub struct StringShellSink {
    pub buf: String,
}

impl StringShellSink {
    pub fn new() -> Self {
        Self { buf: String::new() }
    }
}

impl ShellSink for StringShellSink {
    fn set_color(&mut self, _fg: RgbColor) {}
    fn write_text(&mut self, s: &str) {
        self.buf.push_str(s);
    }
    fn clear(&mut self) {
        self.buf.clear();
    }
}

/// Splits `s` on top-level `delim` characters (outside `'...'` / `"..."` quotes).
fn split_unquoted<'a>(s: &'a str, delim: char) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<char> = None;
    for (i, ch) in s.char_indices() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == delim => {
                parts.push(s[start..i].trim());
                start = i + ch.len_utf8();
            }
            None => {}
        }
    }
    parts.push(s[start..].trim());
    parts
}

/// Finds top-level output redirection (`>>` append or `>` truncate) outside quotes.
fn split_redirect<'a>(s: &'a str) -> (&'a str, Option<(bool, &'a str)>) {
    let bytes = s.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => {
                let append = i + 1 < bytes.len() && bytes[i + 1] == b'>';
                let lhs = s[..i].trim();
                let rhs = s[i + if append { 2 } else { 1 }..].trim();
                if !rhs.is_empty() {
                    return (lhs, Some((append, rhs)));
                }
            }
            None => {}
        }
        i += 1;
    }
    (s, None)
}

/// Executes a downstream stream filter stage (`grep`, `head`, `tail`, `wc`, `sort`, `uniq`, `cat`).
fn run_pipe_filter(stage: &str, input: &str) -> Result<String, String> {
    let (cmd, rest) = match stage.find(' ') {
        Some(idx) => (&stage[..idx], stage[idx + 1..].trim()),
        None => (stage, ""),
    };
    let mut lines: Vec<&str> = input.lines().collect();
    match cmd {
        "cat" => Ok(String::from(input)),
        "grep" => {
            let mut case_ins = false;
            let mut invert = false;
            let mut pattern = "";
            for tok in rest.split_whitespace() {
                if tok == "-i" {
                    case_ins = true;
                } else if tok == "-v" {
                    invert = true;
                } else if tok == "-iv" || tok == "-vi" {
                    case_ins = true;
                    invert = true;
                } else {
                    pattern = tok.trim_matches('"').trim_matches('\'');
                }
            }
            if pattern.is_empty() {
                return Err(String::from("grep: missing pattern"));
            }
            let pat_low = pattern.to_ascii_lowercase();
            let mut out = String::new();
            for l in lines {
                let matched = if case_ins {
                    l.to_ascii_lowercase().contains(&pat_low)
                } else {
                    l.contains(pattern)
                };
                if matched ^ invert {
                    out.push_str(l);
                    out.push('\n');
                }
            }
            Ok(out)
        }
        "head" => {
            let n = rest
                .trim_start_matches("-n")
                .trim()
                .parse::<usize>()
                .unwrap_or(10);
            let mut out = String::new();
            for l in lines.into_iter().take(n) {
                out.push_str(l);
                out.push('\n');
            }
            Ok(out)
        }
        "tail" => {
            let n = rest
                .trim_start_matches("-n")
                .trim()
                .parse::<usize>()
                .unwrap_or(10);
            let skip = lines.len().saturating_sub(n);
            let mut out = String::new();
            for l in lines.into_iter().skip(skip) {
                out.push_str(l);
                out.push('\n');
            }
            Ok(out)
        }
        "wc" => {
            let lc = lines.len();
            let wc_n: usize = input.split_whitespace().count();
            let bc = input.len();
            let out = match rest {
                "-l" => alloc::format!("{}\n", lc),
                "-w" => alloc::format!("{}\n", wc_n),
                "-c" => alloc::format!("{}\n", bc),
                _ => alloc::format!("{} lines  {} words  {} bytes\n", lc, wc_n, bc),
            };
            Ok(out)
        }
        "sort" => {
            let rev = rest.split_whitespace().any(|t| t == "-r");
            lines.sort();
            if rev {
                lines.reverse();
            }
            let mut out = String::new();
            for l in lines {
                out.push_str(l);
                out.push('\n');
            }
            Ok(out)
        }
        "uniq" => {
            let mut prev: Option<&str> = None;
            let mut out = String::new();
            for l in lines {
                if prev != Some(l) {
                    out.push_str(l);
                    out.push('\n');
                    prev = Some(l);
                }
            }
            Ok(out)
        }
        other => Err(alloc::format!("pipe: unsupported filter '{}' (use grep|head|tail|wc|sort|uniq|cat)", other)),
    }
}

fn has_trailing_bg_amp(s: &str) -> Option<&str> {
    let t = s.trim_end();
    if !t.ends_with('&') || t.ends_with("&&") {
        return None;
    }
    let mut in_s = false;
    let mut in_d = false;
    for b in t.bytes().take(t.len() - 1) {
        if b == b'\'' && !in_d {
            in_s = !in_s;
        } else if b == b'"' && !in_s {
            in_d = !in_d;
        }
    }
    if in_s || in_d {
        return None;
    }
    let inner = t[..t.len() - 1].trim();
    if inner.is_empty() {
        None
    } else {
        Some(inner)
    }
}

fn execute_command_internal(
    line: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<u64> {
    // Multi-line `.artsc` block submitted from interactive Terminal (`if`/`for`/`while`/`fn` ... `end`)
    if let Some(block_src) = line.strip_prefix("__artsc_block\n") {
        let code = crate::script::run_interactive_source(block_src, sink);
        LAST_EXIT_CODE.store(code, Ordering::Relaxed);
        return None;
    }

    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Top-level interactive help triggers (`?`, `? <cmd>`, `help <cmd>`, `<cmd> help|-?|/?|?|--help|-h`)
    // and interactive `.artsc` scripting (`set`, `let`, `unset`, `vars`, `echo`, `$var`, `$((...))`, `&&`/`||`/`;`).
    if !crate::script::is_in_script() {
        if trimmed == "?" {
            let code = crate::help::dispatch_help("", sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
            return None;
        }
        if let Some(q_arg) = trimmed.strip_prefix("? ") {
            let code = crate::help::dispatch_help(q_arg, sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
            return None;
        }
        let (head, tail) = match trimmed.find(|c: char| c.is_ascii_whitespace()) {
            Some(i) => (&trimmed[..i], trimmed[i + 1..].trim()),
            None => (trimmed, ""),
        };
        if head.eq_ignore_ascii_case("help") && !tail.contains('|') && !tail.contains('>') {
            let code = crate::help::dispatch_help(tail, sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
            return None;
        }
        if !head.is_empty() && crate::help::is_help_flag(tail) {
            if crate::help::print_detail(head, sink) {
                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                return None;
            }
        }
    }

    // Background execution via trailing `&` (`sysinfo &`, `artsc /System/Scripts/hello.artsc &`)
    if let Some(bg_cmd) = has_trailing_bg_amp(trimmed) {
        match task::jobs::submit_bg_job(bg_cmd) {
            Ok(jid) => {
                LAST_EXIT_CODE.store(0, Ordering::Relaxed);
                sink.set_color(RgbColor::new(88, 166, 255));
                let _ = writeln!(SinkWriter(sink), "[job #{}] started: {}", jid, bg_cmd);
            }
            Err(e) => {
                LAST_EXIT_CODE.store(1, Ordering::Relaxed);
                sink.set_color(RgbColor::new(210, 153, 34));
                let _ = writeln!(SinkWriter(sink), "bg error: {}", e);
            }
        }
        return None;
    }

    // Interactive `.artsc` script evaluation for top-level Terminal lines (outside pipes/redirection of shell cmds,
    // or whenever script syntax/variables/chaining are present).
    if !crate::script::is_in_script() && crate::script::needs_script_eval(trimmed) {
        let code = crate::script::run_interactive_source(trimmed, sink);
        LAST_EXIT_CODE.store(code, Ordering::Relaxed);
        return None;
    }

    // Handle POSIX output redirection (`>` / `>>`) and multi-stage pipes (`|`).
    let (pipeline_str, redir) = split_redirect(trimmed);
    let stages = split_unquoted(pipeline_str, '|');
    if stages.len() > 1 || redir.is_some() {
        serial_println!("[SHELL] > {}", trimmed);
        let mut cap = StringShellSink::new();
        let _ = execute_single_command(stages[0], &mut cap, blocking_fg);
        let mut data = cap.buf;
        for stage in &stages[1..] {
            match run_pipe_filter(stage, &data) {
                Ok(next) => data = next,
                Err(err) => {
                    sink.set_color(RgbColor::new(210, 153, 34));
                    let _ = writeln!(SinkWriter(sink), "{}", err);
                    return None;
                }
            }
        }
        if let Some((append, target_raw)) = redir {
            let target = resolve_path(target_raw.trim_matches('"').trim_matches('\''));
            let final_bytes = if append {
                let mut prev = fs::read_file(&target).unwrap_or_default();
                prev.extend_from_slice(data.as_bytes());
                prev
            } else {
                data.into_bytes()
            };
            match fs::write_file(&target, &final_bytes) {
                Ok(()) => {
                    let _ = fs::sync();
                    sink.set_color(RgbColor::new(63, 185, 80));
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wrote {} bytes -> {}",
                        final_bytes.len(),
                        target
                    );
                }
                Err(err) => {
                    sink.set_color(RgbColor::new(210, 153, 34));
                    let _ = writeln!(SinkWriter(sink), "redirect error ({}): {}", target, err);
                }
            }
        } else {
            sink.set_color(RgbColor::new(230, 237, 243));
            sink.write_text(&data);
        }
        return None;
    }

    execute_single_command(trimmed, sink, blocking_fg)
}

fn redact_shell_log(trimmed: &str) -> String {
    let mut parts = trimmed.split_whitespace();
    let Some(cmd) = parts.next() else {
        return String::new();
    };
    if cmd.eq_ignore_ascii_case("passwd")
        || cmd.eq_ignore_ascii_case("useradd")
        || cmd.eq_ignore_ascii_case("login")
        || cmd.eq_ignore_ascii_case("sudo")
    {
        return format!("{} [REDACTED]", cmd);
    }
    if cmd.eq_ignore_ascii_case("vault") {
        if let Some(sub) = parts.next() {
            if sub.eq_ignore_ascii_case("init")
                || sub.eq_ignore_ascii_case("unlock")
                || sub.eq_ignore_ascii_case("passwd")
                || sub.eq_ignore_ascii_case("rekey")
            {
                return format!("{} {} [REDACTED]", cmd, sub);
            }
        }
    }
    String::from(trimmed)
}

fn execute_single_command(
    trimmed: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<u64> {
    serial_println!("[SHELL] > {}", redact_shell_log(trimmed));

    let (cmd, rest) = match trimmed.find(' ') {
        Some(idx) => (&trimmed[..idx], trimmed[idx + 1..].trim()),
        None => (trimmed, ""),
    };

    let warn_amber = RgbColor::new(210, 153, 34);

    if let Some(pid_opt) = fs_cmds::try_exec(cmd, rest, sink, blocking_fg)
        .or_else(|| ui_cmds::try_exec(cmd, rest, sink, blocking_fg))
        .or_else(|| net_cmds::try_exec(cmd, rest, sink, blocking_fg))
        .or_else(|| hw_cmds::try_exec(cmd, rest, sink, blocking_fg))
        .or_else(|| sys_cmds::try_exec(cmd, rest, sink, blocking_fg))
    {
        return pid_opt;
    }

    if let Some((resolved, is_script)) = resolve_in_paths(cmd) {
        if is_script {
            let s_args = split_args_quoted(rest);
            let code = crate::script::run_script_file(&resolved, &s_args, sink);
            LAST_EXIT_CODE.store(code, Ordering::Relaxed);
            return None;
        }
        let (_, pid) = launch_elf_path(&resolved, rest, sink, blocking_fg);
        return pid;
    }
    LAST_EXIT_CODE.store(127, Ordering::Relaxed);
    sink.set_color(warn_amber);
    let _ = writeln!(
        SinkWriter(sink),
        "Unknown command, script, or app '{}'. Type 'help'.",
        cmd
    );
    None
}

/// Tokenizes space-separated shell arguments while respecting single/double quotes.
pub(super) fn split_args_quoted(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for ch in s.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => {
                cur.push(ch);
                has = true;
            }
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                has = true;
            }
            None if ch.is_ascii_whitespace() => {
                if has {
                    out.push(core::mem::take(&mut cur));
                    has = false;
                }
            }
            None => {
                cur.push(ch);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Parses timezone strings like `"+3"`, `"-5"`, `"0"`, `"+5:30"`, or `"-03:30"` into minutes.
pub(super) fn parse_tz_spec(spec: &str) -> Option<i16> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    let (sign, rest) = if let Some(r) = s.strip_prefix('+') {
        (1i16, r)
    } else if let Some(r) = s.strip_prefix('-') {
        (-1i16, r)
    } else {
        (1i16, s)
    };

    let (hrs, mins) = if let Some(colon) = rest.find(':') {
        let h = rest[..colon].parse::<i16>().ok()?;
        let m = rest[colon + 1..].parse::<i16>().ok()?;
        if !(0..60).contains(&m) {
            return None;
        }
        (h, m)
    } else {
        (rest.parse::<i16>().ok()?, 0i16)
    };

    if !(0..=14).contains(&hrs) {
        return None;
    }
    let total = sign * (hrs * 60 + mins);
    if (-720..=840).contains(&total) {
        Some(total)
    } else {
        None
    }
}

pub(super) fn clear_dir_tree_recursive(dir: &str, depth: usize) -> usize {
    if depth >= 6 {
        return 0;
    }
    let Ok(entries) = fs::list_dir(dir) else {
        return 0;
    };
    let mut removed = 0usize;
    for ent in entries {
        let p = format!("{}/{}", dir.trim_end_matches('/'), ent.name);
        if ent.kind == VfsNodeKind::Directory {
            removed += clear_dir_tree_recursive(&p, depth + 1);
        }
        if fs::remove(&p).is_ok() {
            removed += 1;
        }
    }
    removed
}
